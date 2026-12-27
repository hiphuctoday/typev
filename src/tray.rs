//! The always-running part: tray icon, menu and foreground watcher.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use crate::config::{self, Config};
use crate::engine::Method;
use crate::hotkey::Hotkey;
use crate::icon::{self, Look};
use crate::{apps, hook, log, open_settings, settings, update};

const CLASS: PCWSTR = w!("typev_main");
const TRAY_MESSAGE: u32 = WM_APP + 1;
const HOTKEY_MESSAGE: u32 = WM_APP + 2;
const RELOAD_MESSAGE: u32 = WM_APP + 3;

const MENU_TOGGLE: usize = 1;
const MENU_TELEX: usize = 2;
const MENU_VNI: usize = 3;
const MENU_OFF_HERE: usize = 4;
const MENU_SETTINGS: usize = 5;
const MENU_EXIT: usize = 6;

struct App {
    hwnd: HWND,
    path: PathBuf,
    config: Config,
    front: HWND,
    front_exe: String,
    /// Last real app in front. The menu and switching Vietnamese on or off are
    /// about this app, also while the taskbar or typev itself is in front.
    last_app: Option<String>,
    icon: Option<HICON>,
    taskbar_created: u32,
    next_update_check: Instant,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Tells a running typev that the config file changed.
pub fn notify_reload() {
    unsafe {
        if let Ok(hwnd) = FindWindowW(CLASS, None) {
            let _ = PostMessageW(Some(hwnd), RELOAD_MESSAGE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Closes a running typev and its settings window, and waits until they are gone.
pub fn quit_running() {
    unsafe {
        let windows = [settings::find_window(), FindWindowW(CLASS, None).ok()];
        for hwnd in windows.into_iter().flatten() {
            // Another program could have a window with the same title.
            if apps::window_app(hwnd).is_some_and(|exe| exe.eq_ignore_ascii_case("typev.exe")) {
                apps::close_and_wait(hwnd);
            }
        }
    }
}

pub fn run() -> Result<()> {
    let path = config::path();
    let first_run = !path.exists();
    let config = config::load(&path).unwrap_or_else(|e| {
        log(&format!("cannot read config: {e}"));
        Config::default()
    });
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("typev"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        // Lets a normal settings window reach a typev run as administrator.
        let _ = ChangeWindowMessageFilterEx(hwnd, RELOAD_MESSAGE, MSGFLT_ALLOW, None);
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_CLOSE, MSGFLT_ALLOW, None);

        let mut app = App {
            hwnd,
            path,
            config,
            front: HWND::default(),
            front_exe: String::new(),
            last_app: None,
            icon: None,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            next_update_check: Instant::now() + update::FIRST_CHECK,
        };
        hook::set_notify(hwnd, HOTKEY_MESSAGE);
        app.update_icon(true);
        app.check_front(true);
        APP.with(|a| *a.borrow_mut() = Some(app));

        let events = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        // Windows does not report every switch, so also look regularly.
        SetTimer(Some(hwnd), 1, 500, None);
        if first_run {
            // Creates the file, so this happens only once.
            save(|_| {});
            open_settings();
        }

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let _ = UnhookWinEvent(events);
        hook::remove_all();
        with_app(|app| app.remove_icon());
    }
    Ok(())
}

/// Changes and saves the config, then applies it.
fn save(change: impl Fn(&mut Config)) {
    with_app(|app| {
        match config::update(&app.path, &change) {
            Ok(config) => app.config = config,
            Err(e) => {
                // Still do what the user asked for, just not after a restart.
                log(&format!("cannot save config: {e}"));
                change(&mut app.config);
            }
        }
        app.apply();
    });
}

impl App {
    fn vietnamese(&self) -> bool {
        self.config.vietnamese_in(self.last_app.as_deref())
    }

    fn apply(&mut self) {
        hook::apply(&self.config, &self.front_exe, self.vietnamese());
        self.update_icon(false);
    }

    fn check_front(&mut self, force: bool) {
        let front = unsafe { GetForegroundWindow() };
        // A Store app's window can exist before the app inside it does.
        let undecided = self.front_exe.eq_ignore_ascii_case(apps::STORE_HOST);
        if front == self.front && !undecided && !force {
            return;
        }
        let exe = apps::window_app(front).unwrap_or_default();
        if front == self.front && exe == self.front_exe && !force {
            return;
        }
        if !exe.is_empty() && apps::is_user_app(front, &exe) {
            self.last_app = Some(exe.clone());
        }
        log(&format!("in front: {exe}"));
        self.front = front;
        self.front_exe = exe;
        self.apply();
    }

    /// Looks for updates now and then, and installs one once the user is away
    /// from the keyboard and not in an app on the off list.
    fn update(&mut self) {
        if !self.config.auto_update || !update::is_installed() {
            return;
        }
        let now = Instant::now();
        if now >= self.next_update_check {
            self.next_update_check = now + update::CHECK_EVERY;
            update::download_in_background();
        }
        if !self.config.is_off(&self.front_exe) && update::user_is_idle() {
            update::install_downloaded();
        }
    }

    fn look(&self) -> Look {
        let vietnamese = self.vietnamese();
        if self.config.is_off(&self.front_exe) {
            Look::Paused { vietnamese }
        } else if vietnamese {
            Look::Vietnamese
        } else {
            Look::English
        }
    }

    fn update_icon(&mut self, add: bool) {
        let look = self.look();
        let lang = self.config.language;
        let tip: String = match look {
            Look::Vietnamese => lang.tr("typev - Vietnamese", "typev - Tiếng Việt").into(),
            Look::English => lang.tr("typev - English", "typev - Tiếng Anh").into(),
            Look::Paused { .. } => {
                format!("typev - {} {}", lang.tr("Off in", "Tắt trong"), self.front_exe)
            }
        };
        let Ok(new_icon) = make_icon(look) else { return };
        let mut data = self.icon_data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = TRAY_MESSAGE;
        data.hIcon = new_icon;
        let last = data.szTip.len() - 1;
        for (slot, unit) in data.szTip[..last].iter_mut().zip(tip.encode_utf16()) {
            *slot = unit;
        }
        unsafe {
            let done = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_MODIFY }, &data);
            if !done.as_bool() {
                log("tray icon update failed");
            }
            if let Some(old) = self.icon.replace(new_icon) {
                let _ = DestroyIcon(old);
            }
        }
    }

    fn icon_data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            ..Default::default()
        }
    }

    fn remove_icon(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.icon_data());
        }
    }
}

/// Builds an icon from memory in the format used inside `.ico` files.
fn make_icon(look: Look) -> Result<HICON> {
    let size = icon::SIZE;
    let mut bytes = Vec::new();
    // BITMAPINFOHEADER; the height covers the colors and the mask.
    bytes.extend(40u32.to_le_bytes());
    bytes.extend((size as i32).to_le_bytes());
    bytes.extend((size as i32 * 2).to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(32u16.to_le_bytes());
    bytes.extend([0u8; 24]);
    // Rows are stored bottom-up, as BGRA.
    for row in icon::rgba(look).chunks_exact(size * 4).rev() {
        for p in row.as_chunks::<4>().0 {
            bytes.extend([p[2], p[1], p[0], p[3]]);
        }
    }
    // The mask is unused because the pixels carry alpha.
    bytes.extend(vec![0u8; size * size / 8]);
    let size = size as i32;
    unsafe { CreateIconFromResourceEx(&bytes, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR) }
}

unsafe extern "system" fn on_foreground(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    with_app(|app| app.check_front(false));
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        TRAY_MESSAGE => match lparam.0 as u32 {
            WM_LBUTTONUP => toggle(),
            WM_RBUTTONUP => show_menu(hwnd),
            _ => {}
        },
        HOTKEY_MESSAGE => toggle(),
        RELOAD_MESSAGE => {
            with_app(|app| match config::load(&app.path) {
                Ok(config) => {
                    app.config = config;
                    app.apply();
                }
                Err(e) => log(&format!("cannot reload config: {e}")),
            });
        }
        WM_TIMER => {
            with_app(|app| {
                app.check_front(false);
                app.update();
            });
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => {
            // Explorer restarted, so the icon has to be added again.
            if with_app(|app| app.taskbar_created) == Some(message) {
                with_app(|app| app.update_icon(true));
            }
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        }
    }
    LRESULT(0)
}

fn toggle() {
    let Some((on, exe)) = with_app(|app| (app.vietnamese(), app.last_app.clone())) else { return };
    save(|c| c.set_vietnamese_in(exe.as_deref(), !on));
}

fn show_menu(hwnd: HWND) {
    let Some((config, last_app)) = with_app(|app| (app.config.clone(), app.last_app.clone()))
    else {
        return;
    };
    // The app data is not borrowed while the menu is open, because hooks and
    // timers keep running underneath it.
    match unsafe { pick_from_menu(hwnd, &config, last_app.as_deref()) } {
        Ok(MENU_TOGGLE) => toggle(),
        Ok(MENU_TELEX) => save(|c| c.method = Method::Telex),
        Ok(MENU_VNI) => save(|c| c.method = Method::Vni),
        Ok(MENU_OFF_HERE) => {
            if let Some(exe) = last_app {
                let off = config.is_off(&exe);
                save(|c| c.set_off(&exe, !off));
            }
        }
        Ok(MENU_SETTINGS) => open_settings(),
        Ok(MENU_EXIT) => {
            let _ = unsafe { DestroyWindow(hwnd) };
        }
        Ok(_) => {}
        Err(e) => log(&format!("menu failed: {e}")),
    }
}

unsafe fn pick_from_menu(hwnd: HWND, config: &Config, last_app: Option<&str>) -> Result<usize> {
    unsafe {
        let menu = CreatePopupMenu()?;
        let check = |on: bool| if on { MF_STRING | MF_CHECKED } else { MF_STRING };
        let line = || AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let vni = config.method == Method::Vni;
        let lang = config.language;
        let toggle = lang.tr("Vietnamese typing", "Gõ tiếng Việt");
        let toggle = match config.hotkey {
            Hotkey::Off => HSTRING::from(toggle),
            hotkey => HSTRING::from(format!("{toggle}\t{}", hotkey.label())),
        };
        AppendMenuW(menu, check(config.vietnamese_in(last_app)), MENU_TOGGLE, &toggle)?;
        line()?;
        AppendMenuW(menu, check(!vni), MENU_TELEX, w!("Telex"))?;
        AppendMenuW(menu, check(vni), MENU_VNI, w!("VNI"))?;
        line()?;
        match last_app {
            Some(exe) => {
                // A single & would underline the next letter.
                let text = HSTRING::from(format!(
                    "{} {}",
                    lang.tr("Turn off in", "Tắt trong"),
                    exe.replace('&', "&&")
                ));
                AppendMenuW(menu, check(config.is_off(exe)), MENU_OFF_HERE, &text)?;
            }
            None => {
                let text = lang.tr(w!("Turn off in this app"), w!("Tắt trong ứng dụng này"));
                AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, text)?;
            }
        }
        line()?;
        AppendMenuW(menu, MF_STRING, MENU_SETTINGS, lang.tr(w!("Settings"), w!("Cài đặt")))?;
        AppendMenuW(menu, MF_STRING, MENU_EXIT, lang.tr(w!("Exit"), w!("Thoát")))?;

        let mut at = POINT::default();
        GetCursorPos(&mut at)?;
        // Needed for the menu to close when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let picked = TrackPopupMenu(menu, flags, at.x, at.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        Ok(picked.0 as usize)
    }
}
