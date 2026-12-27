#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_icon;
mod apps;
mod config;
mod engine;
mod english;
mod hook;
mod icon;
mod settings;
mod tray;
mod update;
mod widgets;

use std::io::Write;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow,
};
use windows::core::{HSTRING, PCWSTR, w};

fn main() {
    if std::env::args().any(|a| a == "--quit") {
        // Used by the installer, so it can replace the program file.
        tray::quit_running();
    } else if std::env::args().any(|a| a == "--settings") {
        if is_first(w!("typev_settings_running")) {
            if let Err(e) = settings::run() {
                log(&format!("settings window failed: {e}"));
            }
        } else {
            focus_settings();
        }
    } else if is_first(w!("typev_running")) {
        if let Err(e) = tray::run() {
            log(&format!("typev failed: {e}"));
        }
    } else {
        // Already running: starting it again shows the settings.
        open_settings();
    }
}

/// Whether this is the first process to claim `name`. The mutex is kept until
/// the process ends.
fn is_first(name: PCWSTR) -> bool {
    unsafe { CreateMutexW(None, false, name).is_ok() && GetLastError() != ERROR_ALREADY_EXISTS }
}

fn focus_settings() {
    unsafe {
        if let Ok(hwnd) = FindWindowW(None, &HSTRING::from(settings::TITLE)) {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

pub fn open_settings() {
    let started = std::env::current_exe()
        .and_then(|exe| std::process::Command::new(exe).arg("--settings").spawn());
    if let Err(e) = started {
        log(&format!("cannot open settings: {e}"));
    }
}

/// Appends to the file named by `TYPEV_LOG`, if set. Never logs typed keys.
pub fn log(message: &str) {
    let Some(path) = std::env::var_os("TYPEV_LOG") else { return };
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{message}");
    }
}
