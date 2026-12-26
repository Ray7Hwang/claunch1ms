//! Showing and hiding the launcher.
//!
//! The window is made once and then only shown and hidden, so it is there at
//! once. It is placed on the screen the pointer is on, in that screen's
//! scale, and only uncovered when it has been drawn: no flash of what it
//! showed the last time.

use std::sync::atomic::{AtomicBool, Ordering};

use claunch1ms_core::Corner;
use claunch1ms_core::model::MIN_WINDOW;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWMWCP_ROUND, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, RDW_INVALIDATE, RDW_UPDATENOW,
    RedrawWindow, ScreenToClient,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetFocus, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT,
    HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_TOPMOST, IsWindowVisible, MINMAXINFO, PostMessageW, SW_HIDE,
    SW_SHOWNA, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_EXITSIZEMOVE, WM_GETMINMAXINFO,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCMOUSELEAVE,
    WM_NCMOUSEMOVE, WM_PAINT, WM_SIZING, WM_WINDOWPOSCHANGED, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

use crate::glass;
use crate::main_window::{self, Notice};

/// So far in from its edge the window is taken hold of to resize it, and so
/// far from a corner both ways at once, in units of 1/96 inch.
const EDGE: f32 = 5.0;
const CORNER: f32 = 14.0;

/// An edge of the window is being dragged.
static SIZING: AtomicBool = AtomicBool::new(false);

/// A screen, in pixels, with its scale (1 = 96 dots per inch).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub bounds: Rect,
    /// Without the taskbar.
    pub work: Rect,
    pub scale: f32,
}

/// A rectangle of the screen, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    /// What of a window the point is on, as Windows calls it: an edge or a
    /// corner to resize it by, or the inside.
    fn part_at(&self, x: i32, y: i32, scale: f32) -> u32 {
        let (left, right) = (x - self.left, self.right - 1 - x);
        let (top, bottom) = (y - self.top, self.bottom - 1 - y);
        let (edge, corner) = ((EDGE * scale) as i32, (CORNER * scale) as i32);
        if left.min(right).min(top).min(bottom) >= edge {
            return HTCLIENT;
        }
        match (left < corner, right < corner, top < corner, bottom < corner) {
            (true, _, true, _) => HTTOPLEFT,
            (_, true, true, _) => HTTOPRIGHT,
            (true, _, _, true) => HTBOTTOMLEFT,
            (_, true, _, true) => HTBOTTOMRIGHT,
            _ if left < edge => HTLEFT,
            _ if right < edge => HTRIGHT,
            _ if top < edge => HTTOP,
            _ => HTBOTTOM,
        }
    }

    /// Grown until this point is in it.
    pub fn with(&self, x: i32, y: i32) -> Rect {
        Rect {
            left: self.left.min(x),
            top: self.top.min(y),
            right: self.right.max(x + 1),
            bottom: self.bottom.max(y + 1),
        }
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Rect {
        Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}

/// Where the launcher is to appear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// Its middle at this point, as far as the screen allows.
    Around(i32, i32),
    /// In this corner of the screen the point is on.
    Corner(i32, i32, Corner),
}

pub fn pointer() -> (i32, i32) {
    let mut p = POINT::default();
    // SAFETY: writes into `p`.
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// Whether a mouse button is held, wherever that began.
pub fn button_is_down() -> bool {
    // SAFETY: no preconditions.
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|key| unsafe { GetAsyncKeyState(key.0.into()) } < 0)
}

/// The screen nearest to a point.
pub fn monitor_at(x: i32, y: i32) -> Monitor {
    // SAFETY: the structure carries its size; the rest are plain values.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let (mut dpi, mut same) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        Monitor { bounds: info.rcMonitor.into(), work: info.rcWork.into(), scale: dpi.max(96) as f32 / 96.0 }
    }
}

impl Monitor {
    /// The room on it, in units of 1/96 inch.
    pub fn room(&self) -> (f32, f32) {
        (self.work.width() as f32 / self.scale, self.work.height() as f32 / self.scale)
    }
}

/// Where a window of this size (in units of 1/96 inch) goes.
pub fn place(anchor: Anchor, (width, height): (f32, f32)) -> Rect {
    let (Anchor::Around(x, y) | Anchor::Corner(x, y, _)) = anchor;
    let Monitor { work, scale, .. } = monitor_at(x, y);
    let w = ((width * scale).round() as i32).min(work.width());
    let h = ((height * scale).round() as i32).min(work.height());
    let (left, top) = match anchor {
        Anchor::Around(x, y) => (x - w / 2, y - h / 2),
        Anchor::Corner(_, _, corner) => (
            if matches!(corner, Corner::TopLeft | Corner::BottomLeft) { work.left } else { work.right },
            if matches!(corner, Corner::TopLeft | Corner::TopRight) { work.top } else { work.bottom },
        ),
    };
    within(work, left, top, w, h)
}

fn within(work: Rect, left: i32, top: i32, w: i32, h: i32) -> Rect {
    let left = left.clamp(work.left, work.right - w);
    let top = top.clamp(work.top, work.bottom - h);
    Rect { left, top, right: left + w, bottom: top + h }
}

/// The launcher's window.
#[derive(Debug, Clone, Copy)]
pub struct Popup(HWND);

impl Popup {
    /// Take charge of a window the toolkit made on this thread: hide it, keep
    /// it out of the taskbar, and hear when it is left.
    pub fn adopt(raw: isize) -> Popup {
        let popup = Popup(HWND(raw as *mut _));
        // SAFETY: a window of this thread, which outlives the subclass:
        // Windows removes that with it.
        unsafe {
            popup.set(DWMWA_CLOAK, 1);
            let _ = ShowWindow(popup.0, SW_HIDE);
            let style = GetWindowLongPtrW(popup.0, GWL_EXSTYLE);
            let style = style & !(WS_EX_APPWINDOW.0 as isize) | WS_EX_TOOLWINDOW.0 as isize;
            SetWindowLongPtrW(popup.0, GWL_EXSTYLE, style);
            popup.shape(true);
            let _ = SetWindowSubclass(popup.0, Some(subclass_proc), 1, 0);
        }
        popup
    }

    pub(crate) fn of(window: HWND) -> Popup {
        Popup(window)
    }

    /// Drawn, but not to be seen.
    pub(crate) fn cloak(&self, on: bool) {
        self.set(DWMWA_CLOAK, on.into());
    }

    /// Rounded, with a shadow, or neither. Either way it is there at once.
    pub(crate) fn shape(&self, round: bool) {
        let corners = if round { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
        self.set(DWMWA_WINDOW_CORNER_PREFERENCE, corners.0);
        self.set(DWMWA_TRANSITIONS_FORCEDISABLED, 1);
    }

    pub(crate) fn handle(&self) -> HWND {
        self.0
    }

    fn set(&self, attribute: DWMWINDOWATTRIBUTE, value: i32) {
        // SAFETY: reads a local of the size given. What Windows 10 does not
        // know, it ignores.
        let _ = unsafe { DwmSetWindowAttribute(self.0, attribute, (&raw const value).cast(), 4) };
    }

    /// Show it over everything else, freshly drawn. With `focus` it gets the
    /// keyboard.
    pub fn show(&self, rect: Rect, focus: bool) {
        // SAFETY: calls on our own window, on its thread.
        unsafe {
            self.set(DWMWA_CLOAK, 1);
            self.move_to(rect);
            glass::begin();
            let _ = ShowWindow(self.0, SW_SHOWNA);
            self.draw();
            glass::show();
            self.set(DWMWA_CLOAK, 0);
        }
        if focus {
            bring_to_front(self.0);
        }
    }

    /// The screen it is on.
    pub fn monitor(&self) -> Monitor {
        let rect = self.rect();
        monitor_at((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2)
    }

    /// How large it is, in units of 1/96 inch.
    pub fn size(&self) -> (f32, f32) {
        let (rect, scale) = (self.rect(), self.monitor().scale);
        (rect.width() as f32 / scale, rect.height() as f32 / scale)
    }

    /// Give it another size (in units of 1/96 inch) where it is.
    pub fn resize(&self, (width, height): (f32, f32)) {
        let (Monitor { work, scale, .. }, now) = (self.monitor(), self.rect());
        let w = ((width * scale).round() as i32).min(work.width());
        let h = ((height * scale).round() as i32).min(work.height());
        if (w, h) != (now.width(), now.height()) {
            self.move_to(within(work, now.left, now.top, w, h));
        }
    }

    pub fn move_to(&self, rect: Rect) {
        let (x, y, w, h) = (rect.left, rect.top, rect.width(), rect.height());
        // SAFETY: as in `show`.
        unsafe {
            let _ = SetWindowPos(self.0, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
            // Onto a screen of another scale, the toolkit resizes it in
            // answer to that: say it once more.
            let _ = SetWindowPos(self.0, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// Draw all of it, now.
    pub fn draw(&self) {
        // SAFETY: as in `show`.
        let _ = unsafe { RedrawWindow(Some(self.0), None, None, RDW_INVALIDATE | RDW_UPDATENOW) };
    }

    /// Draw it once more while it is hidden, where Windows never asks for it.
    /// The toolkit does, with every refresh of the screen, until it has drawn
    /// what changed.
    pub fn settle(&self) {
        if !self.is_visible() {
            // SAFETY: as in `show`.
            unsafe { SendMessageW(self.0, WM_PAINT, None, None) };
        }
    }

    pub fn hide(&self) {
        // SAFETY: as in `show`.
        let _ = unsafe { ShowWindow(self.0, SW_HIDE) };
        glass::hide();
    }

    pub fn is_visible(&self) -> bool {
        // SAFETY: a plain question.
        unsafe { IsWindowVisible(self.0) }.as_bool()
    }

    pub fn is_in_front(&self) -> bool {
        // SAFETY: a plain question.
        unsafe { GetForegroundWindow() == self.0 }
    }

    pub fn focus(&self) {
        bring_to_front(self.0);
    }

    pub fn rect(&self) -> Rect {
        let mut rect = RECT::default();
        // SAFETY: writes into `rect`.
        let _ = unsafe { GetWindowRect(self.0, &mut rect) };
        rect.into()
    }

    /// Move it with the pointer until the button is let go of.
    pub fn grab(&self) {
        // SAFETY: what a title bar does when it is pressed.
        unsafe {
            let _ = ReleaseCapture();
            SendMessageW(self.0, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
            // Windows kept to itself that the button was let go of. Unless it
            // is told, the toolkit gives every later click to what was pressed.
            let (x, y) = pointer();
            let (x, y) = to_client(self.0, x, y);
            let at = (y as u16 as u32) << 16 | x as u16 as u32;
            let _ = PostMessageW(Some(self.0), WM_LBUTTONUP, WPARAM(0), LPARAM(at as isize));
        }
    }

    /// Show a menu at the pointer and wait for a choice.
    pub fn menu<T: Clone>(&self, items: &[crate::tray::Item<T>]) -> Option<T> {
        crate::tray::menu(self.0, items)
    }
}

fn scale_of(hwnd: HWND) -> f32 {
    // SAFETY: a plain question.
    unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0
}

/// A point of the screen, as one of the window.
pub(crate) fn to_client(hwnd: HWND, x: i32, y: i32) -> (i32, i32) {
    let mut p = POINT { x, y };
    // SAFETY: changes `p`.
    let _ = unsafe { ScreenToClient(hwnd, &mut p) };
    (p.x, p.y)
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        WM_ACTIVATE if wparam.0 as u32 & 0xFFFF == WA_INACTIVE => main_window::send(Notice::Deactivated),
        WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
            glass::dim();
            main_window::send(Notice::PointerLeft);
        }
        WM_MOUSEMOVE => glass::shine(lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32),
        WM_WINDOWPOSCHANGED => glass::follow(Popup(hwnd).rect(), scale_of(hwnd)),
        // The window has no border: its outermost pixels are one.
        WM_NCHITTEST => {
            let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
            let part = Popup(hwnd).rect().part_at(x, y, scale_of(hwnd));
            if part != HTCLIENT {
                return LRESULT(part as isize);
            }
        }
        // On the edge the pointer has left what the toolkit watches.
        WM_NCMOUSEMOVE => {
            let mut wanted = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: the structure carries its size.
            let _ = unsafe { TrackMouseEvent(&mut wanted) };
        }
        // Windows would make it as high as the screen.
        WM_NCLBUTTONDBLCLK if wparam.0 as u32 != HTCAPTION => {
            main_window::send(Notice::EdgeDoubleClicked);
            return LRESULT(0);
        }
        WM_SIZING => SIZING.store(true, Ordering::Relaxed),
        WM_EXITSIZEMOVE if SIZING.swap(false, Ordering::Relaxed) => main_window::send(Notice::Resized),
        WM_GETMINMAXINFO => {
            // SAFETY: exactly what Windows passed us.
            let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            let scale = scale_of(hwnd);
            // SAFETY: with this message Windows passes such a structure.
            let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
            info.ptMinTrackSize =
                POINT { x: (MIN_WINDOW.0 * scale).round() as i32, y: (MIN_WINDOW.1 * scale).round() as i32 };
            return result;
        }
        WM_CLOSE => {
            main_window::send(Notice::Close);
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: exactly what Windows passed us.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Bring a window to the front even while another program is there. Windows
/// lets only that one decide, so its input is joined with ours meanwhile.
pub(crate) fn bring_to_front(window: HWND) {
    // SAFETY: the inputs are parted again before returning.
    unsafe {
        let front = GetForegroundWindow();
        if front == window {
            return;
        }
        let current = GetCurrentThreadId();
        let other = GetWindowThreadProcessId(front, None);
        let joined = other != 0 && other != current && AttachThreadInput(current, other, true) != BOOL(0);
        let _ = BringWindowToTop(window);
        let _ = SetForegroundWindow(window);
        let _ = SetFocus(Some(window));
        if joined {
            let _ = AttachThreadInput(current, other, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_on_the_screen() {
        let (x, y) = pointer();
        let work = monitor_at(x, y).work;
        let rect = place(Anchor::Around(work.right - 1, work.bottom - 1), (300.0, 200.0));
        assert_eq!((rect.right, rect.bottom), (work.right, work.bottom));
        let rect = place(Anchor::Corner(work.left, work.top, Corner::TopLeft), (300.0, 200.0));
        assert_eq!((rect.left, rect.top), (work.left, work.top));
        assert!(rect.contains(work.left, work.top) && !rect.contains(rect.right, rect.top));
        let grown = rect.with(rect.right, rect.top - 1);
        assert!(grown.contains(rect.right, rect.top - 1) && grown.contains(rect.left, rect.bottom - 1));
    }

    #[test]
    fn its_outermost_pixels_resize_it() {
        let rect = Rect { left: -100, top: 50, right: 200, bottom: 250 };
        let part = |x, y| rect.part_at(x, y, 1.0);
        assert_eq!([part(-100, 150), part(199, 150)], [HTLEFT, HTRIGHT]);
        assert_eq!([part(50, 50), part(50, 249)], [HTTOP, HTBOTTOM]);
        assert_eq!([part(-100, 60), part(190, 249)], [HTTOPLEFT, HTBOTTOMRIGHT]);
        assert_eq!([part(-95, 150), part(-90, 60), part(50, 244)], [HTCLIENT; 3]);
    }
}
