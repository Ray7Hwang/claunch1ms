//! Hotkeys, a double-click on the desktop, a corner of the screen.
//!
//! One thread with a window of its own takes the hotkeys and, if one of the
//! other two is wanted, sees every mouse event before anybody else (a
//! low-level hook). As long as it has not answered, the mouse stands still
//! for the whole desktop; so all it does there is to compare a few numbers.
//! What needs asking another program is done by a thread that may wait.

use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use claunch1ms_core::{Corner, Hotkey};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetDoubleClickTime, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetParent, GetSystemMetrics, GetWindowRect, HHOOK, HWND_MESSAGE, MSG,
    MSLLHOOKSTRUCT, PostMessageW, RegisterClassW, SM_CXDOUBLECLK, SM_CYDOUBLECLK, SMTO_ABORTIFHUNG,
    SendMessageTimeoutW, SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_APP, WM_HOTKEY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WNDCLASSW, WindowFromPoint,
};
use windows::core::{PCWSTR, w};

use crate::journal;
use crate::main_window::{self, Notice};
use crate::wide::from_buffer;

const CLASS: PCWSTR = w!("claunch1msInput");
/// A boxed [`Wanted`] to follow from now on.
const WM_CONFIGURE: u32 = WM_APP;
/// See whether the hook still hears anything.
const WM_CHECK: u32 = WM_APP + 1;
/// Put the hook in anew.
const WM_RENEW: u32 = WM_APP + 2;

/// The launcher's hotkey; the items' follow.
const LAUNCHER: i32 = 1;
const ITEMS: i32 = 1000;
/// How close to the corner, in pixels, is in it.
const CLOSE: i32 = 2;
/// So long Explorer gets to select what was clicked.
const SETTLE: Duration = Duration::from_millis(15);
/// `LVM_GETSELECTEDCOUNT`.
const LVM_GETSELECTEDCOUNT: u32 = 0x1000 + 50;

/// Something the user did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Launcher,
    /// The hotkey of this number in [`Wanted::items`].
    Item(usize),
    /// The pointer was pushed into the corner, here; with a button held?
    Corner(i32, i32, bool),
    /// An empty spot of the desktop was double-clicked.
    Desktop(i32, i32),
    /// These hotkeys are taken by other programs. Follows each [`follow`].
    Refused(Vec<Hotkey>),
}

/// What to listen for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    pub launcher: Option<Hotkey>,
    pub items: Vec<Hotkey>,
    pub desktop: bool,
    pub corner: Corner,
    pub corner_needs_button: bool,
}

/// The thread's window, as a raw handle.
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// The click that was found to be on an empty spot of the desktop, by
/// [`mark`]; 0 is none.
static EMPTY: AtomicU64 = AtomicU64::new(0);

/// A click, by the time its button went down.
fn mark(time: u32) -> u64 {
    1 << 32 | u64::from(time)
}

/// What the desktop thread is to look at.
enum Look {
    /// A click that may become a double-click, by its [`mark`].
    First(u64, POINT),
    /// A double-click.
    Second(POINT),
}

fn post(message: u32, payload: isize) -> bool {
    let window = HWND(WINDOW.load(Ordering::Acquire) as *mut _);
    // SAFETY: a plain message to our own window.
    !window.is_invalid() && unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(payload)) }.is_ok()
}

/// Start listening, for nothing yet.
pub fn start() -> Result<(), String> {
    let (ready, started) = mpsc::channel();
    thread::Builder::new().name("input".into()).spawn(move || run(&ready)).map_err(|e| e.to_string())?;
    started.recv().map_err(|e| e.to_string())?
}

/// Listen for this from now on, and tell with [`Event::Refused`] which
/// hotkeys could not be had.
pub fn follow(wanted: Wanted) {
    let payload = Box::into_raw(Box::new(wanted));
    if !post(WM_CONFIGURE, payload as isize) {
        // SAFETY: nobody else got it.
        drop(unsafe { Box::from_raw(payload) });
    }
}

/// See whether Windows still tells us of the mouse: it drops a hook that was
/// too slow once, say while the computer was waking, and says nothing.
pub fn check() {
    post(WM_CHECK, 0);
}

/// Put the hook in anew, to be sure.
pub fn renew() {
    post(WM_RENEW, 0);
}

/// Whether a hotkey can be had now.
pub fn is_free(hotkey: Hotkey) -> bool {
    // SAFETY: a hotkey of this thread, given back at once.
    unsafe {
        let free = RegisterHotKey(None, 1, modifiers(hotkey), hotkey.vk.into()).is_ok();
        if free {
            let _ = UnregisterHotKey(None, 1);
        }
        free
    }
}

fn modifiers(hotkey: Hotkey) -> HOT_KEY_MODIFIERS {
    let all =
        [(hotkey.ctrl, MOD_CONTROL), (hotkey.alt, MOD_ALT), (hotkey.shift, MOD_SHIFT), (hotkey.win, MOD_WIN)];
    all.into_iter().filter(|(held, _)| *held).fold(MOD_NOREPEAT, |sum, (_, modifier)| sum | modifier)
}

fn tell(event: Event) {
    main_window::send(Notice::Input(event));
}

/// What the thread knows.
struct State {
    window: HWND,
    wanted: Wanted,
    hotkeys: Vec<i32>,
    hook: Option<HHOOK>,
    /// Where the hook last saw the pointer.
    seen: POINT,
    /// Mouse buttons held: 1 left, 2 right, 4 middle.
    buttons: u8,
    in_corner: bool,
    fired: bool,
    /// The screen the pointer was last on.
    monitor: Option<RECT>,
    /// When and where the left button last went down.
    last_down: Option<(u32, POINT)>,
    /// The button that is down made it a double-click.
    doubled: bool,
    /// The left button is down and nobody else knows.
    kept: bool,
    checks: mpsc::Sender<Look>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with_state<T: Default>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|cell| match cell.try_borrow_mut() {
        Ok(mut state) => state.as_mut().map(f).unwrap_or_default(),
        Err(_) => T::default(),
    })
}

fn make_window() -> windows::core::Result<HWND> {
    // SAFETY: registers a class and makes a message-only window of it, which
    // lives as long as the thread.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        });
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance),
            None,
        )
    }
}

fn run(ready: &mpsc::Sender<Result<(), String>>) {
    let window = match make_window() {
        Ok(window) => window,
        Err(e) => {
            let _ = ready.send(Err(e.message()));
            return;
        }
    };
    let (checks, looks) = mpsc::channel::<Look>();
    let _ = thread::Builder::new().name("desktop".into()).spawn(move || {
        for look in looks {
            match look {
                Look::First(mark, point) => {
                    if desktop_at(point).is_some() {
                        thread::sleep(SETTLE);
                        if is_empty_desktop_spot(point) {
                            EMPTY.store(mark, Ordering::Release);
                        }
                    }
                }
                Look::Second(point) => {
                    if is_empty_desktop_spot(point) {
                        tell(Event::Desktop(point.x, point.y));
                    }
                }
            }
        }
    });
    STATE.set(Some(State {
        window,
        wanted: Wanted::default(),
        hotkeys: Vec::new(),
        hook: None,
        seen: POINT::default(),
        buttons: 0,
        in_corner: false,
        fired: false,
        monitor: None,
        last_down: None,
        doubled: false,
        kept: false,
        checks,
    }));
    WINDOW.store(window.0 as isize, Ordering::Release);
    let _ = ready.send(Ok(()));
    let mut msg = MSG::default();
    // SAFETY: a plain message loop, until the process ends.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY if wparam.0 as i32 == LAUNCHER => tell(Event::Launcher),
        WM_HOTKEY => {
            if let Ok(number) = usize::try_from(wparam.0 as i32 - ITEMS) {
                tell(Event::Item(number));
            }
        }
        WM_CONFIGURE => {
            // SAFETY: `follow` boxed it for us.
            let wanted = *unsafe { Box::from_raw(lparam.0 as *mut Wanted) };
            with_state(|state| state.follow(wanted));
        }
        WM_CHECK => with_state(State::check),
        WM_RENEW => with_state(|state| {
            state.monitor = None;
            if state.hook.is_some() {
                state.unhook();
                state.hook();
            }
        }),
        // SAFETY: exactly what Windows passed us.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for this hook it points at such a structure.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if with_state(|state| state.on_mouse(wparam.0 as u32, info)) {
            return LRESULT(1);
        }
    }
    // SAFETY: passes the event on, unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

impl State {
    fn follow(&mut self, wanted: Wanted) {
        for id in self.hotkeys.drain(..) {
            // SAFETY: one we registered.
            let _ = unsafe { UnregisterHotKey(Some(self.window), id) };
        }
        let mut refused = Vec::new();
        let items = wanted.items.iter().enumerate().map(|(i, &hotkey)| (ITEMS + i as i32, hotkey));
        for (id, hotkey) in wanted.launcher.map(|hotkey| (LAUNCHER, hotkey)).into_iter().chain(items) {
            // SAFETY: for our own window.
            match unsafe { RegisterHotKey(Some(self.window), id, modifiers(hotkey), hotkey.vk.into()) } {
                Ok(()) => self.hotkeys.push(id),
                Err(_) => refused.push(hotkey),
            }
        }
        self.wanted = wanted;
        self.in_corner = false;
        match (self.wanted.desktop || self.wanted.corner != Corner::None, self.hook.is_some()) {
            (true, false) => self.hook(),
            (false, true) => self.unhook(),
            _ => {}
        }
        tell(Event::Refused(refused));
    }

    fn hook(&mut self) {
        // SAFETY: a hook of this thread, which has a message loop.
        let hook = unsafe {
            let _ = GetCursorPos(&mut self.seen);
            GetModuleHandleW(None)
                .and_then(|module| SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(module.into()), 0))
        };
        match hook {
            Ok(hook) => self.hook = Some(hook),
            Err(e) => journal::note(&format!("no mouse hook: {}", e.message())),
        }
        self.buttons = 0;
    }

    fn unhook(&mut self) {
        if let Some(hook) = self.hook.take() {
            // SAFETY: our own hook.
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
    }

    fn check(&mut self) {
        let mut now = POINT::default();
        // SAFETY: writes into `now`.
        let there = unsafe { GetCursorPos(&mut now) }.is_ok();
        // Over a window with administrator rights the hook hears nothing
        // either; then this does no harm.
        if there && self.hook.is_some() && now != self.seen {
            self.unhook();
            self.hook();
        }
    }

    /// Whether to keep it from everybody else.
    fn on_mouse(&mut self, message: u32, info: &MSLLHOOKSTRUCT) -> bool {
        self.seen = info.pt;
        let button = match message {
            WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
            WM_RBUTTONDOWN | WM_RBUTTONUP => 2,
            WM_MBUTTONDOWN | WM_MBUTTONUP => 4,
            WM_MOUSEMOVE => 0,
            _ => return false,
        };
        let down = matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN);
        if button == 1 && (down || self.kept) && self.on_left(down, info) {
            return true;
        }
        if down {
            self.buttons |= button;
        } else {
            self.buttons &= !button;
        }
        if button == 1 && !down {
            self.on_left(down, info);
        }
        if (down || button == 0) && self.wanted.corner != Corner::None {
            self.on_corner(info.pt);
        }
        false
    }

    fn on_corner(&mut self, point: POINT) {
        if !self.is_corner(point) {
            self.in_corner = false;
            self.fired = false;
            return;
        }
        let entered = !std::mem::replace(&mut self.in_corner, true);
        // Without a button it is entering that counts.
        let pressed = self.buttons != 0;
        if !self.fired && if self.wanted.corner_needs_button { pressed } else { entered } {
            self.fired = true;
            tell(Event::Corner(point.x, point.y, pressed));
        }
    }

    fn is_corner(&mut self, p: POINT) -> bool {
        let on = |r: &RECT| (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y);
        let screen = self.monitor.filter(on).unwrap_or_else(|| monitor_rect(p));
        self.monitor = Some(screen);
        let left = p.x <= screen.left + CLOSE;
        let right = p.x >= screen.right - 1 - CLOSE;
        let top = p.y <= screen.top + CLOSE;
        let bottom = p.y >= screen.bottom - 1 - CLOSE;
        match self.wanted.corner {
            Corner::None => false,
            Corner::TopLeft => top && left,
            Corner::TopRight => top && right,
            Corner::BottomLeft => bottom && left,
            Corner::BottomRight => bottom && right,
        }
    }

    /// Look for a double-click on the desktop. Whether the first click was on
    /// an empty spot is found out before the second comes, so the launcher is
    /// there as soon as the button is down again. That press is kept from the
    /// desktop, which would take the keyboard back.
    ///
    /// Should Explorer be slow to say, it is told when the button goes up: by
    /// then the desktop has done with it.
    fn on_left(&mut self, down: bool, info: &MSLLHOOKSTRUCT) -> bool {
        if !down {
            let look = match self.last_down {
                _ if std::mem::take(&mut self.kept) => return true,
                _ if std::mem::take(&mut self.doubled) => Look::Second(info.pt),
                Some((time, _)) if self.wanted.desktop => Look::First(mark(time), info.pt),
                _ => return false,
            };
            let _ = self.checks.send(look);
            return false;
        }
        self.kept = false;
        if !self.wanted.desktop {
            self.last_down = None;
            return false;
        }
        // SAFETY: plain questions.
        let (within, w, h) = unsafe {
            (GetDoubleClickTime(), GetSystemMetrics(SM_CXDOUBLECLK), GetSystemMetrics(SM_CYDOUBLECLK))
        };
        let first = self.last_down.filter(|(time, last)| {
            info.time.wrapping_sub(*time) <= within
                && (info.pt.x - last.x).abs() * 2 <= w
                && (info.pt.y - last.y).abs() * 2 <= h
        });
        self.doubled = first.is_some();
        // A third click begins a new one.
        self.last_down = (!self.doubled).then_some((info.time, info.pt));
        if let Some((time, _)) = first
            && EMPTY.swap(0, Ordering::AcqRel) == mark(time)
            && desktop_at(info.pt).is_some()
        {
            self.doubled = false;
            self.kept = true;
            tell(Event::Desktop(info.pt.x, info.pt.y));
        }
        self.kept
    }
}

/// The screen nearest to `p`.
fn monitor_rect(p: POINT) -> RECT {
    // SAFETY: MONITORINFO is sized correctly before the call.
    unsafe {
        let monitor = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(monitor, &mut info).as_bool() { info.rcMonitor } else { RECT::default() }
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 64];
    // SAFETY: the buffer length is passed via the slice.
    let len = unsafe { GetClassNameW(hwnd, &mut buffer) };
    from_buffer(&buffer, len)
}

/// True when the foreground window covers its whole monitor (games, videos),
/// except for the desktop itself.
pub fn is_fullscreen_app_active() -> bool {
    // SAFETY: read-only window queries.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return false;
        }
        if matches!(class_name(hwnd).as_str(), "Progman" | "WorkerW") {
            return false;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return false;
        }
        let center = POINT { x: (rect.left + rect.right) / 2, y: (rect.top + rect.bottom) / 2 };
        let screen = monitor_rect(center);
        rect.left <= screen.left
            && rect.top <= screen.top
            && rect.right >= screen.right
            && rect.bottom >= screen.bottom
    }
}

/// The desktop at this point.
enum Desktop {
    /// With its icons, a list.
    Icons(HWND),
    /// With the icons hidden.
    Bare,
}

/// The desktop, if that is what is at `point`. Never waits.
fn desktop_at(point: POINT) -> Option<Desktop> {
    let is_host = |hwnd| matches!(class_name(hwnd).as_str(), "Progman" | "WorkerW");
    // SAFETY: read-only window queries.
    unsafe {
        let hwnd = WindowFromPoint(point);
        if hwnd.is_invalid() {
            return None;
        }
        if is_host(hwnd) {
            return Some(Desktop::Bare);
        }
        if class_name(hwnd) != "SysListView32" {
            return None;
        }
        let view = GetParent(hwnd).ok().filter(|view| class_name(*view) == "SHELLDLL_DefView")?;
        GetParent(view).ok().filter(|host| is_host(*host)).map(|_| Desktop::Icons(hwnd))
    }
}

/// Whether `point` is on the desktop and not on an icon, after it was
/// clicked. May wait for Explorer, 200 ms at most.
fn is_empty_desktop_spot(point: POINT) -> bool {
    match desktop_at(point) {
        None => false,
        Some(Desktop::Bare) => true,
        Some(Desktop::Icons(list)) => {
            // A click on empty space clears the selection; on an icon it
            // selects that icon.
            let mut selected = 0usize;
            // SAFETY: a question that cannot hang.
            let answered = unsafe {
                SendMessageTimeoutW(
                    list,
                    LVM_GETSELECTEDCOUNT,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    200,
                    Some(&mut selected),
                )
            };
            answered.0 != 0 && selected == 0
        }
    }
}
