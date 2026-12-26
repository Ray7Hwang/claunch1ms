//! What lies behind the icons: the glass, and the light around the pointer.
//!
//! It has a window of its own, right behind the launcher, which is
//! transparent. What is behind both is drawn into it, blurred ([`frost`]
//! says why Windows does not do that), and over that Windows' own
//! compositor draws the tint and the light: that always covers what a window
//! draws itself, hence the two. So the light follows the pointer without a
//! single pixel of the launcher being drawn anew.
//!
//! The glass shows what was behind when the launcher appeared. While it is
//! moved it looks again.
//!
//! [`frost`]: crate::frost

use std::cell::RefCell;
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Foundation::TimeSpan;
use windows::System::DispatcherQueueController;
use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionColorGradientStop, CompositionLinearGradientBrush, CompositionMappingMode,
    CompositionRadialGradientBrush, CompositionRoundedRectangleGeometry, Compositor, ContainerVisual,
    ShapeVisual, SpriteVisual,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DwmEnableBlurBehindWindow,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateRectRgn, DIB_RGB_COLORS, DeleteObject, GetDC, ReleaseDC,
    SetDIBitsToDevice,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWLP_HWNDPARENT, KillTimer, RegisterClassW, SW_HIDE, SW_SHOWNA,
    SWP_NOACTIVATE, SWP_NOZORDER, SetTimer, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_TIMER, WNDCLASSW, WS_DISABLED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Interface, Result, h, w};
use windows_numerics::{Vector2, Vector3};

use crate::frost::{Frost, Tone};
use crate::popup::{Popup, Rect};

/// So far the light reaches, and so far the lines of the grid show in it, in
/// units of 1/96 inch.
const LIGHT: f32 = 200.0;
const LINES: f32 = 127.0;
/// The corners of the window, as Windows rounds them.
const ROUND: f32 = 8.0;
/// The light comes and goes in this time.
const FADE: Duration = Duration::from_millis(80);
/// While it is moved, it is looked anew at what is behind this often.
const RENEW: Duration = Duration::from_millis(50);

/// How it is to look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub dark: bool,
    /// How much it hides of what is behind, 0 to 1.
    pub solid: f32,
    /// What is behind is blurred.
    pub glass: bool,
    pub light: bool,
}

impl Look {
    fn tone(self) -> Tone {
        Tone { dark: self.dark, solid: self.solid.clamp(0.0, 1.0) }
    }
}

/// The cells: where the first one begins in the window, and how large each
/// is, in units of 1/96 inch; and so much is left free at the far edges.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Lattice {
    pub x: f32,
    pub y: f32,
    pub cell: f32,
    pub edge: f32,
}

/// What is behind, and the pixels of it for the window.
type Seen = (Frost, Vec<u32>);

struct Glass {
    window: HWND,
    /// The window in front of it.
    launcher: HWND,
    look: Look,
    lattice: Lattice,
    /// The window, and the scale of its screen.
    at: Rect,
    scale: f32,
    lit: bool,
    compositor: Compositor,
    shown: bool,
    /// What is behind, while it is shown.
    frost: Option<Frost>,
    /// It is looked at, and drawn, on a thread of its own.
    looking: Option<JoinHandle<Option<Seen>>>,
    /// Both windows are left out of what is copied from the screen, and it
    /// was last looked at from here.
    aside: bool,
    seen_from: Option<Rect>,
    tint: SpriteVisual,
    rim: ShapeVisual,
    rim_shape: CompositionRoundedRectangleGeometry,
    light: ContainerVisual,
    lamp: SpriteVisual,
    lines: ContainerVisual,
    /// Of each line where it begins, and its brush.
    threads: Vec<((f32, f32), CompositionRadialGradientBrush)>,
    _target: DesktopWindowTarget,
    _queue: DispatcherQueueController,
}

thread_local! {
    static GLASS: RefCell<Option<Glass>> = const { RefCell::new(None) };
}

/// Do something with it, if it is there. That fails only when the compositor
/// is gone, and it with it.
fn with(run: impl FnOnce(&mut Glass) -> Result<()>) {
    GLASS.with(|glass| {
        if let Ok(mut glass) = glass.try_borrow_mut()
            && let Some(glass) = glass.as_mut()
        {
            let _ = run(glass);
        }
    });
}

/// Put it into the launcher. An error if this Windows cannot do it: the
/// launcher is then to draw a background of its own.
pub fn start(popup: &Popup, look: Look) -> Result<()> {
    let glass = Glass::new(popup.handle(), look)?;
    // SAFETY: two windows of this thread. The one that belongs to the other
    // is always in front of it.
    unsafe { SetWindowLongPtrW(popup.handle(), GWLP_HWNDPARENT, glass.window.0 as isize) };
    popup.shape(false);
    GLASS.set(Some(glass));
    Ok(())
}

pub fn dress(look: Look) {
    with(|glass| {
        if glass.look == look {
            return Ok(());
        }
        let turned = glass.look.glass != look.glass;
        glass.dress(look)?;
        if glass.shown {
            glass.paint();
            if turned {
                glass.look_again();
            }
        }
        Ok(())
    });
}

pub fn lay_out(lattice: Lattice) {
    with(|glass| {
        if glass.lattice != lattice {
            glass.lattice = lattice;
            glass.string()?;
        }
        Ok(())
    });
}

/// The window was moved, or given another size.
pub(crate) fn follow(at: Rect, scale: f32) {
    with(|glass| {
        let moved = glass.at != at;
        let sized = (glass.at.width(), glass.at.height(), glass.scale) != (at.width(), at.height(), scale);
        (glass.at, glass.scale) = (at, scale);
        // SAFETY: a window of this thread.
        unsafe {
            let (w, h) = (at.width(), at.height());
            let _ = SetWindowPos(glass.window, None, at.left, at.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if glass.shown && moved {
            glass.paint();
            glass.look_again();
        }
        if sized { glass.fit() } else { Ok(()) }
    });
}

/// The pointer is at this pixel of the window.
pub(crate) fn shine(x: i32, y: i32) {
    with(|glass| {
        if !glass.look.light {
            return Ok(());
        }
        glass.aim(x as f32, y as f32)?;
        glass.fade(true)
    });
}

/// It left the window.
pub(crate) fn dim() {
    with(|glass| glass.fade(false));
}

/// The launcher is where it will be seen, and has yet to be drawn: meanwhile
/// what is behind it can be.
pub(crate) fn begin() {
    with(|glass| {
        let (at, scale, tone) = (glass.at, glass.scale, glass.look.tone());
        let look = move || {
            let frost = Frost::of(at, scale)?;
            let pixels = frost.show(at, tone);
            Some((frost, pixels))
        };
        glass.looking = None;
        if glass.look.glass {
            glass.looking = std::thread::Builder::new().name("glass".into()).spawn(look).ok();
        }
        Ok(())
    });
}

/// The launcher is about to be seen.
pub(crate) fn show() {
    with(|glass| {
        glass.shown = true;
        let window = Popup::of(glass.window);
        window.cloak(true);
        // SAFETY: a window of this thread.
        let _ = unsafe { ShowWindow(glass.window, SW_SHOWNA) };
        let seen = glass.looking.take().and_then(|looking| looking.join().ok()?);
        let (frost, pixels) = seen.unzip();
        glass.frost = frost;
        match pixels {
            Some(pixels) => glass.put(&pixels),
            None => glass.paint(),
        }
        let dressed = glass.dress(glass.look);
        window.cloak(false);
        dressed
    });
}

/// It is hidden. The next time it begins dark.
pub(crate) fn hide() {
    with(|glass| {
        // SAFETY: a window of this thread.
        let _ = unsafe { ShowWindow(glass.window, SW_HIDE) };
        glass.shown = false;
        glass.frost = None;
        glass.step_aside(false);
        glass.lit = false;
        glass.light.StopAnimation(h!("Opacity"))?;
        glass.light.SetOpacity(0.0)
    });
}

fn offset(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

fn size(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

/// Alpha, red, green and blue, as they are written.
fn color(argb: u32) -> Color {
    let [a, r, g, b] = argb.to_be_bytes();
    Color { A: a, R: r, G: g, B: b }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_TIMER {
        with(Glass::renew);
        return LRESULT(0);
    }
    // SAFETY: exactly what Windows passed us.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// The window behind the launcher. Nothing can be done to it: the launcher
/// is in front of all of it.
fn behind() -> Result<HWND> {
    // SAFETY: registers a class and creates one hidden window of it on this
    // thread.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = w!("claunch1msGlass");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: class,
            ..Default::default()
        });
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            class,
            None,
            WS_POPUP | WS_DISABLED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        // Where nothing is drawn, what is behind it shows.
        let nowhere = CreateRectRgn(0, 0, -1, -1);
        let see_through = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: true.into(),
            hRgnBlur: nowhere,
            ..Default::default()
        };
        let _ = DwmEnableBlurBehindWindow(window, &see_through);
        let _ = DeleteObject(nowhere.into());
        Ok(window)
    }
}

impl Glass {
    fn new(launcher: HWND, look: Look) -> Result<Glass> {
        let options = DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        // SAFETY: the compositor wants such a queue on its thread; the
        // thread's own message loop runs it.
        let queue = unsafe { CreateDispatcherQueueController(options) }?;
        let compositor = Compositor::new()?;
        let window = behind()?;
        Popup::of(window).shape(true);
        // SAFETY: a window of this thread.
        let target = unsafe {
            compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, true)
        }?;
        let root = compositor.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(size(1.0, 1.0))?;
        target.SetRoot(&root)?;
        let tint = compositor.CreateSpriteVisual()?;
        tint.SetRelativeSizeAdjustment(size(1.0, 1.0))?;
        let light = compositor.CreateContainerVisual()?;
        light.SetOpacity(0.0)?;
        let (lamp, lines) = (compositor.CreateSpriteVisual()?, compositor.CreateContainerVisual()?);
        light.Children()?.InsertAtTop(&lamp)?;
        light.Children()?.InsertAtTop(&lines)?;
        let rim = compositor.CreateShapeVisual()?;
        let children = root.Children()?;
        children.InsertAtTop(&tint)?;
        children.InsertAtTop(&light)?;
        children.InsertAtTop(&rim)?;
        let mut glass = Glass {
            window,
            launcher,
            look,
            lattice: Lattice::default(),
            at: Rect::default(),
            scale: 1.0,
            lit: false,
            shown: false,
            frost: None,
            looking: None,
            aside: false,
            seen_from: None,
            tint,
            rim,
            rim_shape: compositor.CreateRoundedRectangleGeometry()?,
            light,
            lamp,
            lines,
            threads: Vec::new(),
            compositor,
            _target: target,
            _queue: queue,
        };
        glass.dress(look)?;
        Ok(glass)
    }

    fn stop(&self, at: f32, argb: u32) -> Result<CompositionColorGradientStop> {
        self.compositor.CreateColorGradientStopWithOffsetAndColor(at, color(argb))
    }

    /// From top to bottom.
    fn shade(&self, top: u32, bottom: u32) -> Result<CompositionLinearGradientBrush> {
        let brush = self.compositor.CreateLinearGradientBrush()?;
        brush.SetEndPoint(size(0.0, 1.0))?;
        brush.ColorStops()?.Append(&self.stop(0.0, top)?)?;
        brush.ColorStops()?.Append(&self.stop(1.0, bottom)?)?;
        Ok(brush)
    }

    /// From its middle outwards.
    fn glow(&self, stops: &[(f32, u32)]) -> Result<CompositionRadialGradientBrush> {
        let brush = self.compositor.CreateRadialGradientBrush()?;
        for &(at, argb) in stops {
            brush.ColorStops()?.Append(&self.stop(at, argb)?)?;
        }
        Ok(brush)
    }

    fn dress(&mut self, look: Look) -> Result<()> {
        self.look = look;
        // What is behind is not to be seen as it is.
        let solid = if look.glass && self.frost.is_none() { 1.0 } else { look.solid.clamp(0.0, 1.0) };
        let alpha = ((solid * 255.0).round() as u32) << 24;
        let (top, bottom) = if look.dark { (0x26292e, 0x1b1d21) } else { (0xfafbfc, 0xeff1f5) };
        self.tint.SetBrush(&self.shade(alpha | top, alpha | bottom)?)?;

        let glow = if look.dark {
            [(0.0, 0x2eff_ffff), (0.45, 0x10ff_ffff), (1.0, 0x00ff_ffff)]
        } else {
            [(0.0, 0xb0ff_ffff), (0.45, 0x50ff_ffff), (1.0, 0x00ff_ffff)]
        };
        self.lamp.SetBrush(&self.glow(&glow)?)?;
        if !look.light {
            self.fade(false)?;
        }

        // Light falls on it from above.
        let (top, bottom) = if look.dark { (0x70ff_ffff, 0x18ff_ffff) } else { (0xe0ff_ffff, 0x2000_0000) };
        let edge = self.compositor.CreateSpriteShapeWithGeometry(&self.rim_shape)?;
        edge.SetStrokeBrush(&self.shade(top, bottom)?)?;
        edge.SetStrokeThickness(1.0)?;
        self.rim.Shapes()?.Clear()?;
        self.rim.Shapes()?.Append(&edge)?;
        self.fit()
    }

    /// As large as the window.
    fn fit(&mut self) -> Result<()> {
        let (w, h) = (self.at.width() as f32, self.at.height() as f32);
        self.rim.SetSize(size(w, h))?;
        self.rim_shape.SetOffset(size(0.5, 0.5))?;
        self.rim_shape.SetSize(size((w - 1.0).max(0.0), (h - 1.0).max(0.0)))?;
        self.rim_shape.SetCornerRadius(size(ROUND * self.scale, ROUND * self.scale))?;
        self.lamp.SetSize(size(2.0 * LIGHT * self.scale, 2.0 * LIGHT * self.scale))?;
        self.string()
    }

    /// Draw the lines between the cells, seen only in the light.
    fn string(&mut self) -> Result<()> {
        let children = self.lines.Children()?;
        children.RemoveAll()?;
        self.threads.clear();
        let (scale, Lattice { x, y, cell, edge }) = (self.scale, self.lattice);
        let room = (self.at.width() as f32 / scale - x - edge, self.at.height() as f32 / scale - y - edge);
        if !self.look.light || cell < 8.0 || room.0 < cell || room.1 < cell {
            return Ok(());
        }
        // On the very pixels the launcher frames a cell with.
        let pixel = |at: f32| (at * scale).round();
        let far = |from: f32, room: f32| pixel(from + room.min((room / cell - 0.01).ceil() * cell)) + 1.0;
        let (right, bottom) = (far(x, room.0), far(y, room.1));
        let argb = if self.look.dark { 0xffffff } else { 0x000000 };
        let strength = if self.look.dark { 0x8c } else { 0x38 };
        let many = |room: f32| (room / cell + 0.01) as i32;
        let upright = (0..=many(room.0)).map(|i| (pixel(x + i as f32 * cell), pixel(y), true));
        let level = (0..=many(room.1)).map(|i| (pixel(x), pixel(y + i as f32 * cell), false));
        for (left, top, upright) in upright.chain(level) {
            let brush = self.glow(&[(0.0, strength << 24 | argb), (1.0, argb)])?;
            brush.SetMappingMode(CompositionMappingMode::Absolute)?;
            brush.SetEllipseRadius(size(LINES * scale, LINES * scale))?;
            let line = self.compositor.CreateSpriteVisual()?;
            line.SetOffset(offset(left, top))?;
            line.SetSize(if upright { size(1.0, bottom - top) } else { size(right - left, 1.0) })?;
            line.SetBrush(&brush)?;
            children.InsertAtTop(&line)?;
            self.threads.push(((left, top), brush));
        }
        Ok(())
    }

    fn aim(&self, x: f32, y: f32) -> Result<()> {
        let reach = LIGHT * self.scale;
        self.lamp.SetOffset(offset(x - reach, y - reach))?;
        for ((left, top), brush) in &self.threads {
            brush.SetEllipseCenter(size(x - left, y - top))?;
        }
        Ok(())
    }

    fn fade(&mut self, lit: bool) -> Result<()> {
        if self.lit == lit {
            return Ok(());
        }
        self.lit = lit;
        let fade = self.compositor.CreateScalarKeyFrameAnimation()?;
        fade.InsertKeyFrame(1.0, if lit { 1.0 } else { 0.0 })?;
        fade.SetDuration(TimeSpan::from(FADE))?;
        self.light.StartAnimation(h!("Opacity"), &fade)
    }

    /// Draw what is behind it, or nothing: then that shows as it is.
    fn paint(&self) {
        let nothing = || vec![0; (self.at.width().max(0) * self.at.height().max(0)) as usize];
        self.put(&self.frost.as_ref().map_or_else(nothing, |frost| frost.show(self.at, self.look.tone())));
    }

    /// Something else is behind it now. Look at that, until it stays.
    fn look_again(&mut self) {
        self.seen_from = None;
        if self.look.glass {
            self.step_aside(true);
        } else if self.frost.take().is_some() {
            self.paint();
        }
    }

    /// Leave both windows out of what is copied from the screen, or not.
    /// Windows does so with its next refresh: that is waited for.
    fn step_aside(&mut self, aside: bool) {
        if self.aside == aside {
            return;
        }
        self.aside = aside;
        let affinity = if aside { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        // SAFETY: windows of this thread.
        unsafe {
            for window in [self.window, self.launcher] {
                // An older Windows cannot: then what was seen has to do.
                self.aside &= SetWindowDisplayAffinity(window, affinity).is_ok();
            }
            if self.aside {
                SetTimer(Some(self.window), 1, RENEW.as_millis() as u32, None);
            } else {
                let _ = KillTimer(Some(self.window), 1);
            }
        }
    }

    fn renew(&mut self) -> Result<()> {
        if self.seen_from == Some(self.at) {
            self.step_aside(false);
            return Ok(());
        }
        self.seen_from = Some(self.at);
        let had = self.frost.is_some();
        self.frost = Frost::of(self.at, self.scale);
        self.paint();
        if self.frost.is_some() == had { Ok(()) } else { self.dress(self.look) }
    }

    /// Put these pixels, as many as it has, into the window.
    fn put(&self, pixels: &[u32]) {
        let (w, h) = (self.at.width(), self.at.height());
        if pixels.len() != (w.max(0) * h.max(0)) as usize {
            return;
        }
        let about = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // The top row first.
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: a window of this thread; the pixels are as many as said.
        unsafe {
            let to = GetDC(Some(self.window));
            let from = pixels.as_ptr().cast();
            SetDIBitsToDevice(to, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, from, &about, DIB_RGB_COLORS);
            ReleaseDC(Some(self.window), to);
        }
    }
}
