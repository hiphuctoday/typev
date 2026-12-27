//! Low-level keyboard and mouse hooks, and sending text to the active app.
//!
//! Everything here runs on the main thread, which pumps the messages that
//! low-level hooks need.

use std::cell::RefCell;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::Config;
use crate::engine::{Action, Engine};
use crate::log;

/// Marks the events typev sends, so the hook ignores them.
const OUR_EVENTS: usize = 0x7479_7076;

/// Address bars here select an inline suggestion that swallows a backspace.
const BROWSERS: [&str; 8] = [
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "browser.exe",
    "arc.exe",
];

struct State {
    engine: Engine,
    vietnamese: bool,
    browser: bool,
    keyboard: Option<HHOOK>,
    mouse: Option<HHOOK>,
    /// Window told when the hotkey is pressed, and the message it gets.
    notify: Option<(HWND, u32)>,
    /// Ctrl and Shift are both down and nothing else was pressed.
    hotkey_armed: bool,
    other_key_used: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        engine: Engine::new(Default::default(), Default::default()),
        vietnamese: false,
        browser: false,
        keyboard: None,
        mouse: None,
        notify: None,
        hotkey_armed: false,
        other_key_used: false,
    });
}

pub fn set_notify(hwnd: HWND, message: u32) {
    STATE.with_borrow_mut(|s| s.notify = Some((hwnd, message)));
}

/// Applies the config for the app now in front. `exe` is its program name.
/// In apps on the off list both hooks are removed, whatever `vietnamese` says.
pub fn apply(config: &Config, exe: &str, vietnamese: bool) {
    let off = config.is_off(exe);
    STATE.with_borrow_mut(|s| {
        s.engine.method = config.method;
        s.engine.style = config.tone_style;
        s.engine.reset();
        s.vietnamese = vietnamese;
        s.browser = BROWSERS.iter().any(|b| b.eq_ignore_ascii_case(exe));
        s.hotkey_armed = false;
        set_hook(&mut s.keyboard, !off, WH_KEYBOARD_LL, keyboard_proc, "keyboard");
        set_hook(&mut s.mouse, !off && vietnamese, WH_MOUSE_LL, mouse_proc, "mouse");
    });
}

pub fn remove_all() {
    STATE.with_borrow_mut(|s| {
        set_hook(&mut s.keyboard, false, WH_KEYBOARD_LL, keyboard_proc, "keyboard");
        set_hook(&mut s.mouse, false, WH_MOUSE_LL, mouse_proc, "mouse");
    });
}

type HookProc = unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT;

fn set_hook(slot: &mut Option<HHOOK>, on: bool, id: WINDOWS_HOOK_ID, proc: HookProc, name: &str) {
    match (*slot, on) {
        (None, true) => match unsafe { SetWindowsHookExW(id, Some(proc), None, 0) } {
            Ok(hook) => {
                *slot = Some(hook);
                log(&format!("{name} hook installed"));
            }
            Err(e) => log(&format!("{name} hook failed: {e}")),
        },
        (Some(hook), false) => {
            let result = unsafe { UnhookWindowsHookEx(hook) };
            *slot = None;
            log(&format!("{name} hook removed: {result:?}"));
        }
        _ => {}
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let click = matches!(wparam.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN);
    if code == HC_ACTION as i32 && click {
        // A click may move the caret, so the current word is over.
        STATE.with(|s| {
            if let Ok(mut s) = s.try_borrow_mut() {
                s.engine.reset();
                s.other_key_used = true;
                s.hotkey_armed = false;
            }
        });
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, Windows passes a valid KBDLLHOOKSTRUCT.
        let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        // Must come first: our own events can arrive while SendInput runs.
        if event.dwExtraInfo != OUR_EVENTS {
            let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if on_key(VIRTUAL_KEY(event.vkCode as u16), down) {
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}

/// Returns true when the key must not reach the app.
fn on_key(vk: VIRTUAL_KEY, down: bool) -> bool {
    let (action, browser) = STATE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return (Action::Pass, false) };
        s.watch_hotkey(vk, down);
        let action = if down && s.vietnamese { s.type_key(vk) } else { Action::Pass };
        (action, s.browser)
    });
    // STATE is no longer borrowed: SendInput can call back into the hook.
    match action {
        Action::Pass => false,
        Action::Replace { delete, insert } => {
            send(delete, &insert, browser);
            true
        }
    }
}

impl State {
    /// Ctrl+Shift, pressed and released with no other key, toggles typing.
    fn watch_hotkey(&mut self, vk: VIRTUAL_KEY, down: bool) {
        let other = match vk {
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => VK_SHIFT,
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => VK_CONTROL,
            _ => {
                if down {
                    self.other_key_used = true;
                    self.hotkey_armed = false;
                }
                return;
            }
        };
        if !down {
            if std::mem::take(&mut self.hotkey_armed)
                && let Some((hwnd, message)) = self.notify
            {
                // Handled later: hooks must not be removed from inside a hook.
                let _ = unsafe { PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0)) };
            }
        } else if !is_down(other) {
            self.other_key_used = false;
        } else if !self.other_key_used {
            self.hotkey_armed = true;
        }
    }

    fn type_key(&mut self, vk: VIRTUAL_KEY) -> Action {
        match vk {
            VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU
            | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN | VK_CAPITAL => return Action::Pass,
            _ => {}
        }
        let shift = is_down(VK_SHIFT);
        let shortcut = [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(is_down);
        match (vk.0 as u8 as char, vk) {
            _ if shortcut => {}
            (letter @ 'A'..='Z', _) => {
                let caps = unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 != 0;
                let upper = shift != caps;
                return self.engine.key(if upper { letter } else { letter.to_ascii_lowercase() });
            }
            (digit @ '0'..='9', _) if !shift => return self.engine.key(digit),
            (_, VK_BACK) => return self.engine.backspace(),
            _ => {}
        }
        // Space, punctuation, arrows, shortcuts: the word is finished.
        self.engine.reset();
        Action::Pass
    }
}

fn key_event(vk: VIRTUAL_KEY, unit: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OUR_EVENTS,
            },
        },
    }
}

/// Deletes `delete` characters, then types `text`, as one batch.
fn send(delete: usize, text: &str, browser: bool) {
    let mut inputs = Vec::new();
    let mut unit = |u: u16| {
        inputs.push(key_event(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE));
        inputs.push(key_event(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
    };
    let mut delete = delete;
    if browser && delete > 0 {
        // Typing any character drops the selected suggestion; then delete it.
        unit(0x202F);
        delete += 1;
    }
    for _ in 0..delete {
        inputs.push(key_event(VK_BACK, 0x0E, KEYBD_EVENT_FLAGS(0)));
        inputs.push(key_event(VK_BACK, 0x0E, KEYEVENTF_KEYUP));
    }
    for u in text.encode_utf16() {
        inputs.push(key_event(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE));
        inputs.push(key_event(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
    }
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        log(&format!("SendInput sent {sent} of {}", inputs.len()));
    }
}
