//! The hotkey that turns Vietnamese on and off.

use serde::{Deserialize, Serialize};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hotkey {
    #[default]
    CtrlShift,
    AltZ,
    CtrlSpace,
    CtrlAltV,
    Off,
}

impl Hotkey {
    pub const ALL: [Self; 5] =
        [Self::CtrlShift, Self::AltZ, Self::CtrlSpace, Self::CtrlAltV, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlShift => "Ctrl+Shift",
            Self::AltZ => "Alt+Z",
            Self::CtrlSpace => "Ctrl+Space",
            Self::CtrlAltV => "Ctrl+Alt+V",
            Self::Off => "Off",
        }
    }

    /// The modifiers and key, for hotkeys that have a key of their own.
    fn combination(self) -> Option<(Held, VIRTUAL_KEY)> {
        let none = Held::default();
        match self {
            Self::CtrlShift | Self::Off => None,
            Self::AltZ => Some((Held { alt: true, ..none }, VK_Z)),
            Self::CtrlSpace => Some((Held { ctrl: true, ..none }, VK_SPACE)),
            Self::CtrlAltV => Some((Held { ctrl: true, alt: true, ..none }, VK_V)),
        }
    }
}

/// Modifier keys that were down before the current event.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The hotkey was pressed.
    pub toggle: bool,
    /// The key must not reach the app.
    pub swallow: bool,
}

/// Follows the keys to notice when the hotkey is pressed.
#[derive(Default)]
pub struct Watcher {
    hotkey: Hotkey,
    /// Ctrl and Shift are both down and nothing else was pressed.
    armed: bool,
    other_key_used: bool,
    /// The hotkey's own key has not been released yet.
    key_down: bool,
}

impl Watcher {
    pub fn set(&mut self, hotkey: Hotkey) {
        if self.hotkey != hotkey {
            *self = Self { hotkey, ..Self::default() };
        }
        self.armed = false;
    }

    /// The hook is gone, so the release of a key may never be seen.
    pub fn forget_keys(&mut self) {
        self.key_down = false;
    }

    /// A mouse click makes Ctrl and Shift part of something else.
    pub fn clicked(&mut self) {
        self.other_key_used = true;
        self.armed = false;
    }

    pub fn key(&mut self, vk: VIRTUAL_KEY, down: bool, held: Held) -> Outcome {
        if self.hotkey == Hotkey::CtrlShift {
            return Outcome { toggle: self.ctrl_shift(vk, down, held), swallow: false };
        }
        match self.hotkey.combination() {
            Some((modifiers, key)) if key == vk => {
                // Holding the key repeats it, which must not toggle again.
                let repeat = self.key_down;
                let toggle = down && !repeat && held == modifiers;
                self.key_down = down && (repeat || toggle);
                Outcome { toggle, swallow: repeat || toggle }
            }
            _ => Outcome::default(),
        }
    }

    /// Ctrl+Shift counts once released, if no other key was pressed meanwhile.
    fn ctrl_shift(&mut self, vk: VIRTUAL_KEY, down: bool, held: Held) -> bool {
        let other = match vk {
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => held.shift,
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => held.ctrl,
            _ => {
                if down {
                    self.clicked();
                }
                return false;
            }
        };
        if !down {
            return std::mem::take(&mut self.armed);
        }
        if !other {
            self.other_key_used = false;
        } else if !self.other_key_used {
            self.armed = true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Held = Held { ctrl: true, shift: false, alt: false, win: false };
    const ALT: Held = Held { ctrl: false, shift: false, alt: true, win: false };
    const NONE: Held = Held { ctrl: false, shift: false, alt: false, win: false };
    const CTRL_SHIFT: Held = Held { ctrl: true, shift: true, alt: false, win: false };
    const PASS: Outcome = Outcome { toggle: false, swallow: false };
    const SWALLOW: Outcome = Outcome { toggle: false, swallow: true };
    const PRESSED: Outcome = Outcome { toggle: true, swallow: true };

    fn watcher(hotkey: Hotkey) -> Watcher {
        let mut w = Watcher::default();
        w.set(hotkey);
        w
    }

    #[test]
    fn ctrl_shift_counts_only_on_its_own() {
        let mut w = watcher(Hotkey::CtrlShift);
        assert_eq!(w.key(VK_LCONTROL, true, NONE), PASS);
        assert_eq!(w.key(VK_LSHIFT, true, CTRL), PASS);
        assert!(w.key(VK_LSHIFT, false, CTRL_SHIFT).toggle);
        assert_eq!(w.key(VK_LCONTROL, false, CTRL), PASS);
        // Ctrl+Shift+V is another shortcut.
        w.key(VK_LCONTROL, true, NONE);
        w.key(VK_LSHIFT, true, CTRL);
        w.key(VK_V, true, CTRL_SHIFT);
        assert_eq!(w.key(VK_LSHIFT, false, CTRL_SHIFT), PASS);
    }

    #[test]
    fn a_combination_toggles_once_and_hides_its_key() {
        let mut w = watcher(Hotkey::AltZ);
        assert_eq!(w.key(VK_LMENU, true, NONE), PASS);
        assert_eq!(w.key(VK_Z, true, ALT), PRESSED);
        assert_eq!(w.key(VK_Z, true, ALT), SWALLOW);
        assert_eq!(w.key(VK_LMENU, false, ALT), PASS);
        // Still held after Alt was released.
        assert_eq!(w.key(VK_Z, true, NONE), SWALLOW);
        assert_eq!(w.key(VK_Z, false, NONE), SWALLOW);
        assert_eq!(w.key(VK_Z, true, NONE), PASS);
        assert_eq!(w.key(VK_Z, false, NONE), PASS);
        assert_eq!(w.key(VK_Z, true, ALT), PRESSED);
    }

    #[test]
    fn a_combination_needs_exactly_its_modifiers() {
        let mut w = watcher(Hotkey::CtrlSpace);
        assert_eq!(w.key(VK_SPACE, true, CTRL_SHIFT), PASS);
        assert_eq!(w.key(VK_SPACE, true, NONE), PASS);
        assert_eq!(w.key(VK_SPACE, true, CTRL), PRESSED);
        let mut w = watcher(Hotkey::CtrlAltV);
        assert_eq!(w.key(VK_V, true, CTRL), PASS);
        assert_eq!(w.key(VK_V, true, Held { alt: true, ..CTRL }), PRESSED);
    }

    #[test]
    fn off_and_other_hotkeys_ignore_ctrl_shift() {
        for hotkey in [Hotkey::Off, Hotkey::AltZ] {
            let mut w = watcher(hotkey);
            w.key(VK_LCONTROL, true, NONE);
            w.key(VK_LSHIFT, true, CTRL);
            assert_eq!(w.key(VK_LSHIFT, false, CTRL_SHIFT), PASS);
        }
    }

    #[test]
    fn applying_the_same_hotkey_keeps_a_held_key() {
        // Toggling applies the config while the key is still down.
        let mut w = watcher(Hotkey::AltZ);
        w.key(VK_Z, true, ALT);
        w.set(Hotkey::AltZ);
        assert_eq!(w.key(VK_Z, true, ALT), SWALLOW);
    }
}
