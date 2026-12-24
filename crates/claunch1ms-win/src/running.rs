//! Finding the window of a program that is already running, for items set
//! to switch to it instead of starting another.
//!
//! A program "is running" when a visible, unowned top-level window belongs
//! to a process whose image is the item's executable. Programs that only sit
//! in the notification area have no such window and are started again
//! (most of them then bring up their own window).

use std::collections::HashMap;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, ShowWindow, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PWSTR};

use crate::launch::search_path;

/// The frontmost main window of a running instance of `program` (a full
/// path, or a bare name looked up on `PATH`).
pub fn find_window(program: &str) -> Option<isize> {
    let wanted = full_path(program)?;
    let mut search = Search { wanted: normalize(&wanted), images: HashMap::new(), found: None };
    // SAFETY: the callback only reads window properties and writes into
    // `search`, which outlives the enumeration.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize)) };
    search.found.map(|hwnd| hwnd.0 as isize)
}

/// Restore the window if minimized and bring it to the front.
pub fn activate(raw: isize) {
    let window = HWND(raw as *mut _);
    // SAFETY: plain window calls; a stale handle makes them fail harmlessly.
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
    }
    crate::popup::bring_to_front(window);
}

struct Search {
    wanted: String,
    /// Image path match per process id, so each process is opened once.
    images: HashMap<u32, bool>,
    found: Option<HWND>,
}

unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the `&mut Search` passed by `find_window`.
    let search = unsafe { &mut *(data.0 as *mut Search) };
    // SAFETY: read-only queries on a window handed out by EnumWindows.
    let candidate = unsafe {
        IsWindowVisible(window).as_bool()
            && GetWindow(window, GW_OWNER).map_or(true, |owner| owner.is_invalid())
            && GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0
            && GetWindowTextLengthW(window) > 0
    };
    if !candidate {
        return BOOL(1);
    }
    let mut pid = 0u32;
    // SAFETY: writes the process id into `pid`.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    let wanted = &search.wanted;
    let matches = *search
        .images
        .entry(pid)
        .or_insert_with(|| image_path(pid).is_some_and(|path| normalize(&path) == *wanted));
    if matches {
        // EnumWindows goes from the top of the Z order down: the first hit is
        // the window the user saw last.
        search.found = Some(window);
        return BOOL(0);
    }
    BOOL(1)
}

/// Executable of a process, e.g. `C:\Windows\System32\notepad.exe`.
fn image_path(pid: u32) -> Option<String> {
    // SAFETY: the handle is closed before returning; the buffer length is
    // passed in `len`.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = u32::try_from(buffer.len()).unwrap_or(0);
        let result =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        result.ok()?;
        Some(String::from_utf16_lossy(&buffer[..(len as usize).min(buffer.len())]))
    }
}

fn full_path(program: &str) -> Option<String> {
    let program = program.trim().trim_matches('"');
    if program.is_empty() {
        return None;
    }
    if program.contains('\\') || program.contains('/') {
        Some(program.to_string())
    } else {
        search_path(program)
    }
}

fn normalize(path: &str) -> String {
    path.trim().replace('/', "\\").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_compare_loosely() {
        assert_eq!(normalize("C:/Program Files/App/App.EXE"), normalize("c:\\program files\\app\\app.exe"));
        assert!(full_path("cmd.exe").is_some_and(|path| path.to_lowercase().ends_with("\\cmd.exe")));
        assert_eq!(full_path("  "), None);
    }

    #[test]
    fn finds_nothing_for_a_program_without_windows() {
        assert_eq!(find_window("C:\\nowhere\\not-running.exe"), None);
    }
}
