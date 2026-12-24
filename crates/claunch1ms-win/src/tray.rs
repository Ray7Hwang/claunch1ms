//! The icon in the notification area and its menu.

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, GetSystemMetrics, HICON, HMENU,
    IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, PostMessageW,
    SM_CXSMICON, SetForegroundWindow, SetTimer, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    WM_NULL,
};
use windows::core::{HSTRING, PCSTR, PCWSTR, w};

/// The icon among the resources of the executable.
const ICON: u16 = 1;
/// Our only icon's number.
const ID: u32 = 1;

/// The timer that has it added again, and how often that is tried.
pub(crate) const RETRY: usize = 1;
const TRIES: u32 = 60;

/// The icon. Its messages go to the window `owner` as `message`.
pub struct Tray {
    owner: HWND,
    message: u32,
    icon: HICON,
    tip: String,
    /// How often the taskbar did not take it.
    refused: Cell<u32>,
}

impl Tray {
    pub(crate) fn new(owner: HWND, message: u32, tip: &str) -> Tray {
        let tray = Tray { owner, message, icon: load_icon(), tip: tip.to_string(), refused: Cell::new(0) };
        tray.add();
        tray
    }

    /// Put it there. While Windows starts, the taskbar may be too busy to
    /// answer: then a timer is set, see
    /// [`Notice::TrayMissing`](crate::main_window::Notice::TrayMissing).
    pub fn add(&self) {
        // It may have taken it all the same, and then refuses another.
        if self.tell(NIM_ADD) || self.tell(NIM_MODIFY) || self.refused.get() >= TRIES {
            return;
        }
        self.refused.set(self.refused.get() + 1);
        // SAFETY: a timer of our window.
        unsafe { SetTimer(Some(self.owner), RETRY, 2000, None) };
    }

    pub fn change(&mut self, tip: &str) {
        if self.tip != tip {
            self.tip = tip.to_string();
            let _ = self.tell(NIM_MODIFY);
        }
    }

    /// Say something in a notification.
    pub fn notify(&self, text: &str) {
        let mut data = self.data();
        data.uFlags |= NIF_INFO;
        copy(text, &mut data.szInfo);
        copy("claunch1ms", &mut data.szInfoTitle);
        // SAFETY: a complete structure.
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.owner,
            uID: ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: self.message,
            hIcon: self.icon,
            ..Default::default()
        };
        copy(&self.tip, &mut data.szTip);
        data
    }

    fn tell(&self, what: NOTIFY_ICON_MESSAGE) -> bool {
        // SAFETY: a complete structure.
        unsafe { Shell_NotifyIconW(what, &self.data()) }.as_bool()
    }
}

/// Fill a text of the structure, which starts as zeros, up to its last unit.
fn copy(text: &str, to: &mut [u16]) {
    let room = to.len() - 1;
    for (slot, unit) in to[..room].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let _ = self.tell(NIM_DELETE);
        destroy(self.icon);
    }
}

fn load_icon() -> HICON {
    // SAFETY: loads a resource of this executable, at the size Windows draws
    // tray icons; without it the icon is empty.
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON);
        let module = GetModuleHandleW(None).unwrap_or_default();
        let name = PCWSTR(usize::from(ICON) as *const u16);
        LoadImageW(Some(module.into()), name, IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
    }
    .map_or(HICON::default(), |h| HICON(h.0))
}

fn destroy(icon: HICON) {
    // SAFETY: an icon we loaded, unshared, and no longer use.
    let _ = unsafe { DestroyIcon(icon) };
}

/// An entry of a menu: what to return when it is chosen, and its text.
#[derive(Debug, Clone)]
pub enum Item<T> {
    Plain(T, String),
    Check(T, String, bool),
    More(String, Vec<Item<T>>),
    Line,
}

/// Show a menu at the pointer and wait for a choice. `owner` is a window of
/// this thread; it gets the keyboard, or the menu would not close when
/// something else is clicked.
pub fn menu<T: Clone>(owner: HWND, items: &[Item<T>]) -> Option<T> {
    // SAFETY: a menu made, shown and destroyed here, with those in it. The
    // empty message afterwards is part of the documented recipe.
    unsafe {
        let mut choices = Vec::new();
        let menu = build(items, &mut choices)?;
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(owner);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, owner, None).0;
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        choices.into_iter().nth(usize::try_from(chosen).ok()?.checked_sub(1)?)
    }
}

/// # Safety
/// The menu is to be destroyed.
unsafe fn build<T: Clone>(items: &[Item<T>], choices: &mut Vec<T>) -> Option<HMENU> {
    // `&` would underline the next letter.
    let plain = |text: &str| HSTRING::from(text.replace('&', "&&"));
    // SAFETY: adds to a menu just made; a menu within goes with it.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for item in items {
            let _ = match item {
                Item::Plain(value, text) => {
                    choices.push(value.clone());
                    AppendMenuW(menu, MF_STRING, choices.len(), &plain(text))
                }
                Item::Check(value, text, on) => {
                    choices.push(value.clone());
                    let flags = if *on { MF_STRING | MF_CHECKED } else { MF_STRING };
                    AppendMenuW(menu, flags, choices.len(), &plain(text))
                }
                Item::More(text, items) => match build(items, choices) {
                    Some(more) => AppendMenuW(menu, MF_POPUP, more.0 as usize, &plain(text)),
                    None => Ok(()),
                },
                Item::Line => AppendMenuW(menu, MF_SEPARATOR, 0, None),
            };
        }
        Some(menu)
    }
}

/// Have the menu follow the dark mode of Windows' apps. There is no
/// documented way, so this asks for the function every program uses (number
/// 135 of `uxtheme.dll`, since Windows 10 1903), and leaves the menu light if
/// it is not there.
pub(crate) fn allow_dark_menus() {
    const SET_PREFERRED_APP_MODE: usize = 135;
    const ALLOW_DARK: i32 = 1;
    if windows_build() < 18362 {
        return;
    }
    // SAFETY: from this build on, the function has this signature; a missing
    // one is not called.
    unsafe {
        let Ok(module) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else {
            return;
        };
        if let Some(f) = GetProcAddress(module, PCSTR(SET_PREFERRED_APP_MODE as *const u8)) {
            let set: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set(ALLOW_DARK);
        }
    }
}

fn windows_build() -> u32 {
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    let mut info =
        OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    // SAFETY: writes one structure, whose size it carries.
    let _ = unsafe { RtlGetVersion(&mut info) };
    info.dwBuildNumber
}
