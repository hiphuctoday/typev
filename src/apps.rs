//! Finding out which app is in front and which apps are running.

use std::collections::BTreeMap;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

/// Store apps run inside a window owned by this program.
pub const STORE_HOST: &str = "ApplicationFrameHost.exe";

/// Parts of the Windows shell that come to the front between real apps.
const SHELL: [&str; 7] = [
    "ShellExperienceHost.exe",
    "StartMenuExperienceHost.exe",
    "SearchHost.exe",
    "SearchApp.exe",
    "LockApp.exe",
    "ShellHost.exe",
    "typev.exe",
];

pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// Full path of a process, or only its name when Windows hides the path.
fn process_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    path_from_handle(pid).or_else(|| name_from_snapshot(pid))
}

fn path_from_handle(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        Some(String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

/// Works for protected games that refuse to be opened.
fn name_from_snapshot(pid: u32) -> Option<String> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry =
            PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            if entry.th32ProcessID == pid {
                found = Some(from_wide(&entry.szExeFile));
                break;
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

fn from_wide(text: &[u16]) -> String {
    let len = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..len])
}

/// Program name behind a window, such as `notepad.exe`.
pub fn window_app(hwnd: HWND) -> Option<String> {
    window_path(hwnd).map(|path| file_name(&path).to_owned())
}

/// Program path behind a window, looking through the Store app host.
fn window_path(hwnd: HWND) -> Option<String> {
    let pid = window_pid(hwnd);
    let path = process_path(pid)?;
    if !file_name(&path).eq_ignore_ascii_case(STORE_HOST) {
        return Some(path);
    }

    unsafe extern "system" fn find_other_pid(child: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` points at the local below for the whole call.
        let (host, found) = unsafe { &mut *(data.0 as *mut (u32, u32)) };
        let pid = window_pid(child);
        if pid != *host {
            *found = pid;
        }
        (*found == 0).into()
    }
    let mut search = (pid, 0u32);
    unsafe {
        let _ =
            EnumChildWindows(Some(hwnd), Some(find_other_pid), LPARAM(&raw mut search as isize));
    }
    process_path(search.1).or(Some(path))
}

/// Asks a window to close and waits up to 5 seconds for its process to end.
pub fn close_and_wait(hwnd: HWND) {
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, window_pid(hwnd));
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        if let Ok(process) = process {
            WaitForSingleObject(process, 5000);
            let _ = CloseHandle(process);
        }
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..len.max(0) as usize])
}

/// False for the taskbar, desktop, Alt+Tab switcher and typev itself.
pub fn is_user_app(hwnd: HWND, exe: &str) -> bool {
    if exe.eq_ignore_ascii_case("explorer.exe") {
        return class_name(hwnd) == "CabinetWClass";
    }
    !SHELL.iter().any(|s| s.eq_ignore_ascii_case(exe))
}

/// An app with a visible window.
pub struct RunningApp {
    pub exe: String,
    pub path: String,
    /// Title of one of its windows.
    pub title: String,
}

pub fn running() -> Vec<RunningApp> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` points at the local vector below for the whole call.
        let windows = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
        if unsafe { IsWindowVisible(hwnd) }.as_bool() {
            windows.push(hwnd);
        }
        true.into()
    }
    let mut windows: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut windows as isize));
    }

    let mut apps = BTreeMap::new();
    for hwnd in windows {
        let mut buffer = [0u16; 256];
        let len = unsafe { GetWindowTextW(hwnd, &mut buffer) };
        if len <= 0 {
            continue;
        }
        let Some(path) = window_path(hwnd) else { continue };
        let exe = file_name(&path).to_owned();
        // A bare Store host is a closed or suspended app, not something to add.
        if is_user_app(hwnd, &exe) && !exe.eq_ignore_ascii_case(STORE_HOST) {
            let title = String::from_utf16_lossy(&buffer[..len as usize]);
            apps.entry(exe.to_lowercase()).or_insert(RunningApp { exe, path, title });
        }
    }
    apps.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_file_name() {
        assert_eq!(file_name(r"C:\Games\My Game\game.exe"), "game.exe");
        assert_eq!(file_name("game.exe"), "game.exe");
    }

    #[test]
    fn both_ways_of_naming_a_process_agree() {
        let pid = std::process::id();
        let path = path_from_handle(pid).unwrap();
        let name = file_name(&path);
        assert!(name.starts_with("typev"));
        assert_eq!(name_from_snapshot(pid).unwrap(), name);
    }
}
