//! What the settings window needs of Windows beyond its toolkit: a title bar
//! in its own colour, its icon, coming to the front, file dialogs.

use std::path::PathBuf;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::{RAWINPUTDEVICE, RIDEV_REMOVE, RegisterRawInputDevices};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_NODEREFERENCELINKS, FOS_PICKFOLDERS, FileOpenDialog, IFileDialog,
    IFileOpenDialog, SIGDN_FILESYSPATH, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, GWL_STYLE, GetForegroundWindow, GetWindowLongPtrW, ICON_BIG, ICON_SMALL, IMAGE_ICON,
    IsIconic, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SW_RESTORE, SW_SHOWNORMAL, SendMessageW,
    SetForegroundWindow, ShowWindow, WM_SETICON, WS_CAPTION, WS_VISIBLE,
};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR};

use crate::popup;

/// A colour: red, green, blue.
pub type Rgb = (u8, u8, u8);

/// The visible window of this thread. The window library has one of its own,
/// visible in name only: it has no title bar.
fn own() -> Option<HWND> {
    unsafe extern "system" fn look(hwnd: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the local of `own`, which waits for us.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            if style & (WS_VISIBLE | WS_CAPTION).0 == (WS_VISIBLE | WS_CAPTION).0 {
                *(found.0 as *mut HWND) = hwnd;
                return false.into();
            }
        }
        true.into()
    }
    let mut found = HWND::default();
    // SAFETY: the callback only runs during the call.
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(look), LPARAM((&raw mut found) as isize)) };
    (!found.is_invalid()).then_some(found)
}

/// Give this thread's window the program's icon, and a title bar that goes
/// on in the colour below it. Windows 10 knows only dark and light ones.
/// `false`: there is no window yet.
pub fn dress(background: Rgb, dark: bool) -> bool {
    let Some(hwnd) = own() else { return false };
    let color = u32::from_le_bytes([background.0, background.1, background.2, 0]);
    let dark = BOOL::from(dark);
    // SAFETY: each call reads a local of the size given; the icons are
    // shared, and so never to be freed.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, (&raw const color).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const color).cast(), 4);
        let Ok(instance) = GetModuleHandleW(None) else { return true };
        let dpi = GetDpiForWindow(hwnd);
        for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let size = GetSystemMetricsForDpi(metric, dpi);
            // Resource 1 is the program's icon.
            let icon = LoadImageW(Some(instance.into()), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_SHARED);
            if let Ok(icon) = icon {
                SendMessageW(hwnd, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(icon.0 as isize)));
            }
        }
    }
    true
}

/// Give up the raw input the window library asks Windows for, and which
/// nothing here uses: every movement of the mouse would wake the program.
pub fn without_raw_input() {
    let give_up = |usage| RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: usage,
        dwFlags: RIDEV_REMOVE,
        ..Default::default()
    };
    let devices = [give_up(2), give_up(6)];
    // SAFETY: the devices are read during the call, at the size given.
    let _ = unsafe { RegisterRawInputDevices(&devices, size_of::<RAWINPUTDEVICE>() as u32) };
}

/// Bring this thread's window to the front.
pub fn come_forward() {
    let Some(hwnd) = own() else { return };
    // SAFETY: plain calls on our own window.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Whether this thread's window is the one in front.
pub fn is_in_front() -> bool {
    // SAFETY: no preconditions.
    own().is_some_and(|own| own == unsafe { GetForegroundWindow() })
}

/// The height of a title bar.
const TITLE: f32 = 32.0;

/// How large a window can be on the screen the pointer is on, in units of
/// 1/96 inch, without its title bar.
pub fn room() -> (f32, f32) {
    let (x, y) = popup::pointer();
    let (width, height) = popup::monitor_at(x, y).room();
    (width, height - TITLE)
}

/// Where a window of about this size, in units of 1/96 inch, is in the middle
/// of the screen the pointer is on. In pixels.
pub fn middle(width: f32, height: f32) -> (i32, i32) {
    let (x, y) = popup::pointer();
    let popup::Monitor { work, scale, .. } = popup::monitor_at(x, y);
    let (width, height) = ((width * scale) as i32, ((height + TITLE) * scale) as i32);
    (work.left + ((work.width() - width) / 2).max(0), work.top + ((work.height() - height) / 2).max(0))
}

/// Open a web page or a folder.
pub fn open(target: &str) -> bool {
    // SAFETY: the strings outlive the call.
    let got = unsafe { ShellExecuteW(None, None, &HSTRING::from(target), None, None, SW_SHOWNORMAL) };
    got.0 as isize > 32
}

/// Kinds of files a dialog shows: what they are called, and `*.a;*.b`.
pub type Filter<'a> = (&'a str, &'a str);

/// Let the user pick a file, or a folder if there are no `filters`.
pub fn ask_open(filters: &[Filter]) -> Option<PathBuf> {
    // SAFETY: COM calls on this thread, which has a message loop.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        // A shortcut is wanted itself, not what it points to.
        let options = dialog.GetOptions().ok()? | FOS_NODEREFERENCELINKS;
        dialog.SetOptions(if filters.is_empty() { options | FOS_PICKFOLDERS } else { options }).ok()?;
        ask(&dialog.cast().ok()?, filters)
    }
}

/// # Safety
/// COM is initialized on this thread.
unsafe fn ask(dialog: &IFileDialog, filters: &[Filter]) -> Option<PathBuf> {
    let texts: Vec<(HSTRING, HSTRING)> =
        filters.iter().map(|&(name, spec)| (name.into(), spec.into())).collect();
    let specs: Vec<COMDLG_FILTERSPEC> = texts
        .iter()
        .map(|(name, spec)| COMDLG_FILTERSPEC {
            pszName: PCWSTR(name.as_ptr()),
            pszSpec: PCWSTR(spec.as_ptr()),
        })
        .collect();
    // SAFETY: the texts outlive the calls, and the path is freed once read.
    unsafe {
        if !specs.is_empty() {
            dialog.SetFileTypes(&specs).ok()?;
        }
        dialog.SetOptions(dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM).ok()?;
        dialog.Show(own()).ok()?;
        let path = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        text.map(PathBuf::from)
    }
}
