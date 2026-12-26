//! The window that is never seen: where Windows, the tray icon, the hotkeys,
//! the launcher and a second copy of the program reach the background
//! program.
//!
//! It is an ordinary top-level window, only hidden. A message-only window
//! would miss what Windows broadcasts: that it is shutting down, that the
//! screens changed, that the taskbar started anew.
//!
//! Whatever happens becomes a [`Notice`], and the handler gets them one at a
//! time, between the messages of the thread: never from within a callback of
//! the window toolkit, so it may show windows and menus as it likes.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::RegisterSuspendResumeNotification;
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE,
    DefWindowProcW, FindWindowW, GetWindowThreadProcessId, KillTimer, MSGFLT_ALLOW, PBT_APMRESUMEAUTOMATIC,
    PostMessageW, RegisterClassW, RegisterWindowMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, SetTimer,
    WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_LBUTTONUP,
    WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_RBUTTONUP, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_POPUP,
    WTS_CONSOLE_CONNECT, WTS_REMOTE_CONNECT, WTS_SESSION_UNLOCK,
};
use windows::core::{PCWSTR, w};

use crate::drop::Found;
use crate::input;
use crate::tray::{self, Item, Tray};

const CLASS: PCWSTR = w!("claunch1msMain");

/// There are notices waiting.
const WM_WAKE: u32 = WM_APP;
/// From the tray icon.
const WM_TRAY: u32 = WM_APP + 1;
/// From another copy: a [`Request`].
const WM_REQUEST: u32 = WM_APP + 2;
/// From the guard: is the program still answering? Answered with this.
const WM_ALIVE: u32 = WM_APP + 3;
const ALIVE: isize = 1;

/// What another copy of the program can ask of the running one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// It was started again: show the launcher.
    Open,
    Quit,
    /// Let go of the hotkeys: the settings window records one.
    Release,
    /// Take them again.
    Resume,
    /// Fetch every icon again.
    Icons,
}

impl Request {
    const ALL: [Request; 5] =
        [Request::Open, Request::Quit, Request::Release, Request::Resume, Request::Icons];
}

/// Something the background program should know.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// The handler has something waiting of its own.
    Wake,
    Request(Request),
    Input(input::Event),
    /// The tray icon was clicked.
    TrayOpen,
    /// The tray icon was right-clicked.
    TrayMenu,
    /// The session was unlocked or the computer woke: what happened.
    Unsettled(&'static str),
    /// Screens were added, removed or changed.
    Screens,
    /// The taskbar started anew, without our icon.
    TaskbarCreated,
    /// The taskbar did not take our icon a while ago: try again.
    TrayMissing,
    /// The time set with [`Window::after`] has passed.
    Timer(usize),
    /// The files of the config were changed.
    Files,
    /// The process that fetches icons has ended.
    Icons,
    /// Windows went dark or light, and the launcher with it.
    Redress,
    /// The launcher is no longer the window in front.
    Deactivated,
    /// The pointer left the launcher.
    PointerLeft,
    /// The user gave the launcher another size, by its edges.
    Resized,
    /// An edge of the launcher was double-clicked.
    EdgeDoubleClicked,
    /// The launcher was asked to close (Alt+F4).
    Close,
    /// Something is dragged over the launcher, at this point of it; or no
    /// longer.
    Dragged(Option<(i32, i32)>),
    /// It was dropped there.
    Dropped((i32, i32), Vec<Found>),
    /// Windows is ending the session.
    EndSession,
}

type Handler = Box<dyn FnMut(&Window, Notice)>;

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
}

static WAITING: Mutex<VecDeque<Notice>> = Mutex::new(VecDeque::new());
/// The window, as a raw handle.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// The number Windows gave the message "the taskbar was created".
static TASKBAR_CREATED: AtomicIsize = AtomicIsize::new(0);
/// A [`WM_WAKE`] is under way.
static WOKEN: AtomicBool = AtomicBool::new(false);

fn waiting() -> std::sync::MutexGuard<'static, VecDeque<Notice>> {
    WAITING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Have the handler called with a notice, from any thread. Before there is a
/// window it waits.
pub fn send(notice: Notice) {
    waiting().push_back(notice);
    wake();
}

fn wake() {
    let window = HWND(WINDOW.load(Ordering::Acquire) as *mut _);
    if !window.is_invalid() && !WOKEN.swap(true, Ordering::AcqRel) {
        // SAFETY: a plain message to our own window.
        if unsafe { PostMessageW(Some(window), WM_WAKE, WPARAM(0), LPARAM(0)) }.is_err() {
            WOKEN.store(false, Ordering::Release);
        }
    }
}

/// The running window, as the handler sees it.
pub struct Window(HWND);

impl Window {
    /// Put the icon in the notification area.
    pub fn tray(&self, tip: &str) -> Tray {
        Tray::new(self.0, WM_TRAY, tip)
    }

    /// Show the tray menu and wait for a choice.
    pub fn menu<T: Clone>(&self, items: &[Item<T>]) -> Option<T> {
        tray::menu(self.0, items)
    }

    /// A [`Notice::Timer`] after so long, once. Setting it again starts anew.
    pub fn after(&self, timer: usize, wait: Duration) {
        // SAFETY: a timer of our window.
        unsafe { SetTimer(Some(self.0), TIMERS + timer, wait.as_millis() as u32, None) };
    }

    pub fn cancel(&self, timer: usize) {
        // SAFETY: as above; it need not be there.
        let _ = unsafe { KillTimer(Some(self.0), TIMERS + timer) };
    }
}

/// The handler's timers are counted from here, past the tray icon's.
const TIMERS: usize = 100;

/// Create the window on this thread, which must have a message loop. The
/// handler is called there; `start` makes it, once there is a window.
pub fn open<H: FnMut(&Window, Notice) + 'static>(
    start: impl FnOnce(&Window) -> H,
) -> windows::core::Result<()> {
    tray::allow_dark_menus();
    // SAFETY: registers a class and creates one hidden window of it on this
    // thread. The registrations and filters are for that window.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")) as isize, Ordering::Release);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("claunch1ms"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        // Should this one run as administrator, others have fewer rights;
        // Windows would keep their messages from it.
        for msg in [WM_REQUEST, WM_TRAY, TASKBAR_CREATED.load(Ordering::Acquire) as u32] {
            let _ = ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW, None);
        }
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        let _ = RegisterSuspendResumeNotification(HANDLE(hwnd.0), DEVICE_NOTIFY_WINDOW_HANDLE);
        hwnd
    };
    let handler = start(&Window(hwnd));
    HANDLER.set(Some(Box::new(handler)));
    WINDOW.store(hwnd.0 as isize, Ordering::Release);
    wake();
    Ok(())
}

/// Drop the handler, and with it all it holds: the tray icon above all. To
/// be called when the message loop has ended.
pub fn close() {
    WINDOW.store(0, Ordering::Release);
    HANDLER.set(None);
}

/// Call the handler with what is waiting. It may run a message loop of its
/// own (a menu does), and so get here again: then it is out of its place,
/// and what arrived meanwhile waits for its return.
fn deliver(hwnd: HWND) {
    let Some(mut handler) = HANDLER.take() else { return };
    loop {
        let Some(notice) = waiting().pop_front() else { break };
        handler(&Window(hwnd), notice);
    }
    HANDLER.set(Some(handler));
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let notice = match msg {
        WM_WAKE => {
            WOKEN.store(false, Ordering::Release);
            deliver(hwnd);
            return LRESULT(0);
        }
        WM_ALIVE => {
            input::check();
            return LRESULT(ALIVE);
        }
        WM_REQUEST => Request::ALL.get(wparam.0).map(|&r| Notice::Request(r)),
        WM_TRAY => match lparam.0 as u32 {
            WM_LBUTTONUP => Some(Notice::TrayOpen),
            WM_RBUTTONUP | WM_CONTEXTMENU => Some(Notice::TrayMenu),
            _ => None,
        },
        WM_TIMER => {
            // SAFETY: a timer of this window.
            let _ = unsafe { KillTimer(Some(hwnd), wparam.0) };
            match wparam.0 {
                tray::RETRY => Some(Notice::TrayMissing),
                timer => timer.checked_sub(TIMERS).map(Notice::Timer),
            }
        }
        WM_WTSSESSION_CHANGE => match wparam.0 as u32 {
            WTS_SESSION_UNLOCK => Some(Notice::Unsettled("unlocked")),
            WTS_CONSOLE_CONNECT => Some(Notice::Unsettled("back at the console")),
            WTS_REMOTE_CONNECT => Some(Notice::Unsettled("remote desktop connected")),
            _ => None,
        },
        WM_POWERBROADCAST if wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC => Some(Notice::Unsettled("woke up")),
        WM_DISPLAYCHANGE => Some(Notice::Screens),
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION if wparam.0 != 0 => Some(Notice::EndSession),
        _ if msg as isize == TASKBAR_CREATED.load(Ordering::Acquire) => Some(Notice::TaskbarCreated),
        _ => None,
    };
    if let Some(notice) = notice {
        waiting().push_back(notice);
        deliver(hwnd);
    }
    // SAFETY: exactly what Windows passed us.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

// ---------------------------------------------------------------------------
// From outside
// ---------------------------------------------------------------------------

fn find() -> Option<HWND> {
    // SAFETY: a plain lookup.
    unsafe { FindWindowW(CLASS, None) }.ok()
}

/// Whether a background program runs.
pub fn is_there() -> bool {
    find().is_some()
}

/// Ask the running background program for something; `false` if there is
/// none.
pub fn request(request: Request) -> bool {
    let Some(hwnd) = find() else { return false };
    let code = Request::ALL.iter().position(|&r| r == request).unwrap_or(0);
    let mut pid = 0;
    // SAFETY: plain calls on a window that may be gone, which then fail. The
    // user just started this copy, so it may pass the foreground on.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        PostMessageW(Some(hwnd), WM_REQUEST, WPARAM(code), LPARAM(0)).is_ok()
    }
}

/// Whether the background program is there but does not answer.
pub fn is_hung() -> bool {
    let Some(hwnd) = find() else { return false };
    let mut answer = 0usize;
    // SAFETY: writes the answer into a local; gives up after a while.
    let sent = unsafe {
        SendMessageTimeoutW(hwnd, WM_ALIVE, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 2000, Some(&mut answer))
    };
    sent.0 == 0
}
