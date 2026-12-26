//! The background program: the launcher, its hotkeys, the tray icon.
//!
//! Everything arrives as a [`Notice`], one at a time, on the one thread that
//! owns the windows. Two others only listen: to the mouse and hotkeys
//! ([`input`]) and to changes of the config's folder.

mod starter;
mod view;

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use claunch1ms_core::i18n::{Texts, fill};
use claunch1ms_core::model::{Config, Item, Kind, Page};
use claunch1ms_core::store::{Opened, Store};
use claunch1ms_ui::launcher::{Act, Icons, Launcher};
use claunch1ms_win::input::{self, Event, Wanted};
use claunch1ms_win::link::{self, News};
use claunch1ms_win::main_window::{self, Notice, Request, Window};
use claunch1ms_win::popup::{self, Anchor, Monitor, Popup};
use claunch1ms_win::process::FolderWatch;
use claunch1ms_win::tray::{self, Tray};
use claunch1ms_win::{Signal, clipboard, drop, icons, journal, process, text_size, window};

use crate::files;
use view::View;

/// So many deletions and moves can be taken back.
const UNDO: usize = 30;

/// The timers, by number.
const LEAVE: usize = 0;
const TOAST: usize = 1;
const RESUME: usize = 2;
const TRIM: usize = 3;
const RETRY: usize = 4;
const ZOOM: usize = 5;

pub fn run(show: bool) {
    let dir = files::dir();
    journal::open(&dir);
    if let Err(e) = start(show, dir) {
        journal::note(&format!("could not start: {e}"));
        std::process::exit(1);
    }
}

fn start(show: bool, dir: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    process::without_input_methods();
    let launcher = Launcher::new()?;
    input::start()?;
    let watched = dir.clone();
    std::thread::Builder::new().name("files".into()).spawn(move || watch(&watched))?;
    main_window::open(|window| {
        let mut app = App::new(window, launcher, Store::new(dir, journal::today), show);
        move |window: &Window, notice| app.on(window, notice)
    })?;
    journal::note(concat!("started, version ", env!("CARGO_PKG_VERSION")));
    claunch1ms_ui::run_event_loop_until_quit()?;
    main_window::close();
    journal::note("ended");
    Ok(())
}

/// Tell when a file of the config's folder changes.
fn watch(dir: &std::path::Path) {
    let Ok(never) = Signal::new() else { return };
    let day = Duration::from_secs(24 * 60 * 60);
    let mut folder = FolderWatch::new(dir);
    loop {
        match &folder {
            Ok(watched) if watched.wait(&never, day) => {
                // An editor may still be writing.
                std::thread::sleep(Duration::from_millis(80));
                main_window::send(Notice::Files);
            }
            // Deleted, and perhaps made again by now.
            _ => {
                std::thread::sleep(Duration::from_secs(5));
                folder = FolderWatch::new(dir);
            }
        }
    }
}

struct App {
    store: Store,
    config: Config,
    t: &'static Texts,
    launcher: Launcher,
    popup: Option<Popup>,
    tray: Tray,
    icons: Icons,
    /// The helper that fetches icons is at work.
    fetching: bool,
    /// Icons that were fetched for once and still are not there.
    in_vain: HashSet<PathBuf>,
    view: View,
    pinned: bool,
    /// Called with the mouse, and not used with the keyboard since.
    by_mouse: bool,
    /// Called from this corner.
    corner: Option<(i32, i32)>,
    /// Show it as soon as there is a window.
    show_first: bool,
    /// The item being dragged, and the page it was on.
    lifted: Option<(usize, Item)>,
    /// The pages before each of the last changes.
    undo: Vec<Vec<Page>>,
    /// Where the items with hotkeys are, in the order these were given.
    hotkeys: Vec<(usize, usize)>,
    /// Hotkeys other programs have, as last told to the user.
    refused: String,
    /// The settings window records a hotkey.
    released: bool,
    paused: bool,
    /// What was wrong with the config, as last told.
    damage: String,
    /// The window or the icons were given another size, not written yet.
    sized: bool,
}

impl App {
    fn new(window: &Window, launcher: Launcher, store: Store, show: bool) -> App {
        let mut welcome = None;
        let mut damage = String::new();
        let config = match store.open() {
            Opened::Read(config) => config,
            Opened::Damaged(config, why) => {
                damage = why;
                config
            }
            Opened::Missing => {
                let (config, taken_over) = starter::config();
                welcome = Some(taken_over);
                store.edit(|new| *new = config.clone()).unwrap_or(config)
            }
        };
        let t = claunch1ms_ui::language(&config).texts();
        let tray = window.tray("claunch1ms");
        let mut app = App {
            icons: Icons::new(store.dir().join(icons::FOLDER)),
            store,
            t,
            launcher,
            popup: None,
            tray,
            fetching: false,
            in_vain: HashSet::new(),
            view: View::default(),
            pinned: false,
            by_mouse: false,
            corner: None,
            show_first: show || welcome.is_some(),
            lifted: None,
            undo: Vec::new(),
            hotkeys: Vec::new(),
            refused: String::new(),
            released: false,
            paused: false,
            damage: String::new(),
            sized: false,
            config,
        };
        app.apply();
        if !damage.is_empty() {
            app.tell_damage(damage);
        }
        if let Some(Some(count)) = welcome {
            app.toast(window, &fill(t.imported, &[&count.to_string()]), false);
        }
        window.after(TRIM, Duration::from_secs(10));
        app
    }

    fn on(&mut self, window: &Window, notice: Notice) {
        // Hidden again, or changed while hidden: once it is quiet, rest.
        let stirred = notice != Notice::Timer(TRIM);
        self.follow(window, notice);
        if stirred && !self.is_shown() {
            window.after(TRIM, Duration::from_secs(5));
        }
    }

    fn follow(&mut self, window: &Window, notice: Notice) {
        match notice {
            Notice::Wake => self.on_wake(window),
            Notice::Request(request) => self.on_request(window, request),
            Notice::Input(event) => self.on_input(window, event),
            Notice::TrayOpen => self.show_at_pointer(window, false),
            Notice::TrayMenu => self.tray_menu(window),
            Notice::Unsettled(what) => {
                journal::note(what);
                input::renew();
            }
            Notice::Screens => {
                input::renew();
                // Where it was may be gone.
                self.hide(window);
            }
            Notice::TaskbarCreated | Notice::TrayMissing => self.tray.add(),
            Notice::Timer(LEAVE) => self.on_left(window),
            Notice::Timer(TOAST) => self.launcher.show_toast("", false),
            Notice::Timer(RESUME) => self.release(window, false),
            Notice::Timer(TRIM) => {
                if let Some(popup) = self.popup {
                    popup.settle();
                }
                if self.launcher.is_moving() && !self.is_shown() {
                    window.after(TRIM, Duration::from_millis(200));
                } else {
                    process::trim_memory();
                }
            }
            Notice::Timer(RETRY) => self.listen(),
            Notice::Timer(ZOOM) => self.keep_size(),
            Notice::Timer(_) => {}
            Notice::Files => self.on_files(),
            Notice::Icons => self.on_icons(),
            Notice::Redress => {
                self.launcher.dress(&self.config, self.t);
                self.draw();
            }
            Notice::Deactivated => {
                // It may have the keyboard again, after a menu.
                if !self.pinned && self.popup.is_some_and(|popup| !popup.is_in_front()) {
                    self.hide(window);
                }
            }
            Notice::PointerLeft => self.expect_leaving(window),
            Notice::Resized => self.on_resized(),
            Notice::EdgeDoubleClicked => self.fit_window(),
            Notice::Close => self.hide(window),
            Notice::Dragged(at) => self.on_dragged(window, at),
            Notice::Dropped(at, found) => self.on_dropped(window, at, found),
            Notice::EndSession => journal::note("the session ends"),
        }
    }

    fn on_wake(&mut self, window: &Window) {
        if self.popup.is_none()
            && let Some(popup) = self.launcher.popup()
        {
            self.popup = Some(popup);
            window::without_raw_input();
            if let Err(e) = drop::accept(&popup) {
                journal::note(&format!("nothing can be dropped: {}", e.message()));
            }
            if let Err(e) = self.launcher.start_glass(&popup, &self.config) {
                journal::note(&format!("no glass: {e}"));
            }
            // Drawn once unseen, it has all it needs when first called.
            let (x, y) = popup::pointer();
            self.prepare(x, y);
            if std::mem::take(&mut self.show_first) {
                self.show_at_pointer(window, false);
            }
        }
        while let Some(act) = self.launcher.next_act() {
            self.on_act(window, act);
        }
    }

    fn on_request(&mut self, window: &Window, request: Request) {
        match request {
            Request::Open => self.show_at_pointer(window, false),
            Request::Quit => {
                let _ = claunch1ms_ui::quit_event_loop();
            }
            Request::Release => {
                self.release(window, true);
                // Should the settings window never say it is done.
                window.after(RESUME, Duration::from_secs(60));
            }
            Request::Resume => self.release(window, false),
            Request::Icons => {
                self.icons.clear();
                self.in_vain.clear();
                self.load_icons();
            }
        }
    }

    fn release(&mut self, window: &Window, released: bool) {
        window.cancel(RESUME);
        if self.released != released {
            self.released = released;
            self.listen();
        }
    }

    // -----------------------------------------------------------------------
    // The config
    // -----------------------------------------------------------------------

    /// Follow the config as it is now.
    fn apply(&mut self) {
        self.t = claunch1ms_ui::language(&self.config).texts();
        self.launcher.dress(&self.config, self.t);
        self.listen();
        if let Some(popup) = self.popup.filter(|popup| popup.is_visible()) {
            popup.resize(self.launcher.size());
            self.measure(popup.monitor());
        }
        if self.icons.size() != 0 {
            self.load_icons();
        }
        self.draw();
    }

    /// Ask for the hotkeys and mouse events the config wants.
    fn listen(&mut self) {
        let triggers = &self.config.triggers;
        let mut wanted = Wanted::default();
        self.hotkeys.clear();
        if !self.released && !self.paused {
            wanted.launcher = triggers.hotkey.parse().ok();
            for (page, index, item) in self.config.items() {
                if let Ok(hotkey) = item.hotkey.parse() {
                    self.hotkeys.push((page, index));
                    wanted.items.push(hotkey);
                }
            }
            wanted.desktop = triggers.desktop_double_click;
            wanted.corner = triggers.corner;
            wanted.corner_needs_button = triggers.corner_needs_button;
        }
        input::follow(wanted);
    }

    fn on_files(&mut self) {
        match self.store.open() {
            Opened::Read(mut config) => {
                self.damage.clear();
                if self.sized {
                    // The file does not know yet what the wheel just did, and
                    // is read meanwhile: fetching the icons stirs its folder.
                    let (now, read) = (&self.config.layout, &mut config.layout);
                    (read.width, read.height, read.icon_size) = (now.width, now.height, now.icon_size);
                }
                if config != self.config {
                    self.config = config;
                    self.apply();
                    link::tell(News::Changed);
                }
            }
            Opened::Damaged(_, why) if why != self.damage => self.tell_damage(why),
            _ => {}
        }
    }

    fn tell_damage(&mut self, why: String) {
        journal::note(&format!("config.toml: {why}"));
        self.tray.notify(&fill(self.t.config_damaged, &[&why]));
        self.damage = why;
    }

    /// Change the pages, so that it can be taken back.
    fn change(&mut self, change: impl FnOnce(&mut Config)) {
        let before = self.config.pages.clone();
        if self.write(change) && self.config.pages != before {
            self.undo.push(before);
            if self.undo.len() > UNDO {
                self.undo.remove(0);
            }
        }
    }

    fn write(&mut self, change: impl FnOnce(&mut Config)) -> bool {
        // Whatever else is written first, a size not written yet goes along.
        let layout = &self.config.layout;
        let sizes = (layout.width, layout.height, layout.icon_size);
        let sized = std::mem::take(&mut self.sized);
        let change = |config: &mut Config| {
            if sized {
                let layout = &mut config.layout;
                (layout.width, layout.height, layout.icon_size) = sizes;
            }
            change(config);
        };
        match self.store.edit(change) {
            Ok(config) => {
                self.config = config;
                self.apply();
                link::tell(News::Changed);
                true
            }
            Err(e) => {
                journal::note(&format!("config.toml could not be written: {e}"));
                self.tray.notify(&fill(self.t.not_saved, &[&e.to_string()]));
                false
            }
        }
    }

    // -----------------------------------------------------------------------
    // Icons
    // -----------------------------------------------------------------------

    /// Read the icons, and have a helper fetch those that are missing.
    fn load_icons(&mut self) {
        self.icons.load(&self.config);
        if self.fetching || self.icons.missing().is_subset(&self.in_vain) {
            return;
        }
        match process::spawn_self(&["--icons", &self.icons.size().to_string()]) {
            Ok(mut helper) => {
                self.fetching = true;
                self.in_vain = self.icons.missing().clone();
                std::thread::spawn(move || {
                    let ended = helper.wait();
                    if !ended.is_ok_and(|status| status.success()) {
                        journal::note("fetching icons ended unexpectedly");
                    }
                    main_window::send(Notice::Icons);
                });
            }
            Err(e) => journal::note(&format!("icons could not be fetched: {e}")),
        }
    }

    fn on_icons(&mut self) {
        self.fetching = false;
        self.load_icons();
        self.draw();
    }

    // -----------------------------------------------------------------------
    // Showing and hiding
    // -----------------------------------------------------------------------

    fn is_shown(&self) -> bool {
        self.popup.is_some_and(|popup| popup.is_visible())
    }

    /// See how much fits into the window on this screen. `true` if the icons
    /// are wanted in another size there.
    fn measure(&mut self, screen: Monitor) -> bool {
        self.launcher.set_scale(screen.scale);
        let (size, room) = (self.launcher.size(), screen.room());
        self.view.grid = self.launcher.grid((size.0.min(room.0), size.1.min(room.1)));
        self.icons.set_size((self.config.layout.icon_size * screen.scale).round() as u32)
    }

    /// The user gave the window another size: that is how large it is from
    /// now on. The items stay in their cells, on screen or not.
    fn on_resized(&mut self) {
        let Some(popup) = self.popup.filter(|popup| popup.is_visible()) else { return };
        let (now, was, screen) = (popup.size(), self.launcher.size(), popup.monitor());
        let room = screen.room();
        // Only the side that was dragged: the other goes on following the
        // cells. A click on an edge drags none.
        let dragged = |now: f32, was: f32, room: f32| ((now - was.min(room)) * screen.scale).abs() >= 1.0;
        let layout = &mut self.config.layout;
        if dragged(now.0, was.0, room.0) {
            layout.width = Some(now.0);
        }
        if dragged(now.1, was.1, room.1) {
            layout.height = Some(now.1);
        }
        self.keep_size();
    }

    /// Write down how large the window and the icons are.
    fn keep_size(&mut self) {
        self.sized = true;
        self.launcher.dress(&self.config, self.t);
        // For the settings, which tell the size in cells.
        let (rows, columns) = self.launcher.grid(self.launcher.size());
        self.write(|config| (config.layout.rows, config.layout.columns) = (rows as u16, columns as u16));
    }

    /// Larger or smaller icons, in a window that stays as it is.
    fn zoom(&mut self, window: &Window, steps: i32) {
        let Some(popup) = self.popup else { return };
        let layout = &mut self.config.layout;
        let icon = (layout.icon_size + steps as f32 * 4.0).clamp(16.0, 128.0);
        if icon == layout.icon_size {
            return;
        }
        // As large as it is on screen, which may be less than it asked for.
        let size = popup.size();
        (layout.icon_size, layout.width, layout.height) = (icon, Some(size.0), Some(size.1));
        self.sized = true;
        self.launcher.dress(&self.config, self.t);
        self.view.grid = self.launcher.grid(size);
        self.draw();
        self.launcher.point();
        // The icons are only drawn larger or smaller, until this is over.
        window.after(ZOOM, Duration::from_millis(400));
    }

    /// As large as it takes to see every icon where it is.
    fn fit_window(&mut self) {
        self.write(|config| {
            let most = |used: fn(&Page) -> u16| config.pages.iter().map(used).max().unwrap_or(0);
            let (rows, columns) = (most(Page::used_rows), most(Page::used_columns));
            let layout = &mut config.layout;
            (layout.rows, layout.columns) = (rows, columns);
            (layout.width, layout.height) = (None, None);
        });
    }

    /// Have it ready for the screen at this point.
    fn prepare(&mut self, x: i32, y: i32) {
        self.launcher.set_text_scale(text_size::scale());
        if self.measure(popup::monitor_at(x, y)) {
            self.load_icons();
        }
        self.view.rest();
        self.launcher.rest();
        self.draw();
    }

    fn show(&mut self, window: &Window, anchor: Anchor, by_mouse: bool, focus: bool) {
        let Some(popup) = self.popup else {
            self.show_first = true;
            return;
        };
        window.cancel(TRIM);
        window.cancel(LEAVE);
        self.by_mouse = by_mouse;
        if self.is_shown() {
            return popup.focus();
        }
        let (Anchor::Around(x, y) | Anchor::Corner(x, y, _)) = anchor;
        self.corner = matches!(anchor, Anchor::Corner(..)).then_some((x, y));
        self.prepare(x, y);
        popup.show(popup::place(anchor, self.launcher.size()), focus);
    }

    fn show_at_pointer(&mut self, window: &Window, by_mouse: bool) {
        let (x, y) = popup::pointer();
        self.show(window, Anchor::Around(x, y), by_mouse, true);
    }

    fn hide(&mut self, window: &Window) {
        let Some(popup) = self.popup.filter(|popup| popup.is_visible()) else { return };
        popup.hide();
        self.launcher.show_toast("", false);
        // The blinking is not to go on unseen.
        if self.view.searching {
            self.end_search();
        }
        window.cancel(LEAVE);
    }

    fn expect_leaving(&self, window: &Window) {
        if self.by_mouse && !self.pinned && self.config.general.hide_on_leave {
            window.after(LEAVE, Duration::from_millis(self.config.general.hide_delay_ms.into()));
        }
    }

    fn on_left(&mut self, window: &Window) {
        let (x, y) = popup::pointer();
        let Some(popup) = self.popup.filter(|popup| popup.is_visible()) else { return };
        if !self.by_mouse || self.pinned || popup.rect().contains(x, y) {
            return;
        }
        // From the corner to the window it leads over the taskbar. And with
        // a button held an icon or a file is on its way: it may come back.
        let on_the_way = self.corner.is_some_and(|(cx, cy)| popup.rect().with(cx, cy).contains(x, y));
        if on_the_way || popup::button_is_down() {
            return self.expect_leaving(window);
        }
        self.hide(window);
    }

    fn on_input(&mut self, window: &Window, event: Event) {
        match event {
            Event::Launcher => match self.popup {
                Some(popup) if popup.is_visible() && popup.is_in_front() => self.hide(window),
                _ => self.show_at_pointer(window, false),
            },
            Event::Item(number) => {
                let item = self
                    .hotkeys
                    .get(number)
                    .map(|&(page, index)| self.config.pages[page].items[index].clone());
                if let Some(item) = item {
                    self.start("plain", &item, &[]);
                }
            }
            Event::Desktop(x, y) => self.show(window, Anchor::Around(x, y), true, true),
            Event::Corner(x, y, held) => {
                // Not over a game or a film.
                if !input::is_fullscreen_app_active() {
                    self.show(window, Anchor::Corner(x, y, self.config.triggers.corner), true, !held);
                    self.expect_leaving(window);
                }
            }
            Event::Refused(hotkeys) => self.on_refused(window, &hotkeys),
        }
    }

    fn on_refused(&mut self, window: &Window, hotkeys: &[claunch1ms_core::Hotkey]) {
        if self.released {
            return;
        }
        let names: Vec<String> = hotkeys.iter().map(ToString::to_string).collect();
        let names = names.join(", ");
        if !names.is_empty() {
            // The other program may let go of them.
            window.after(RETRY, Duration::from_secs(10));
        }
        if names != self.refused {
            if !names.is_empty() {
                journal::note(&format!("taken by another program: {names}"));
                self.tray.notify(&fill(self.t.hotkey_taken, &[&names]));
            }
            self.refused = names;
        }
    }

    fn tray_menu(&mut self, window: &Window) {
        #[derive(Clone)]
        enum Choice {
            Open,
            Settings,
            Pause,
            Quit,
        }
        let menu = [
            tray::Item::Plain(Choice::Open, self.t.open.into()),
            tray::Item::Plain(Choice::Settings, self.t.settings.into()),
            tray::Item::Line,
            tray::Item::Check(Choice::Pause, self.t.pause.into(), self.paused),
            tray::Item::Line,
            tray::Item::Plain(Choice::Quit, self.t.quit.into()),
        ];
        match window.menu(&menu) {
            Some(Choice::Open) => self.show_at_pointer(window, false),
            Some(Choice::Settings) => self.spawn(&["--settings"]),
            Some(Choice::Pause) => {
                self.paused = !self.paused;
                let tip =
                    if self.paused { format!("claunch1ms ({})", self.t.paused) } else { "claunch1ms".into() };
                self.tray.change(&tip);
                self.listen();
            }
            Some(Choice::Quit) => {
                link::tell(News::Quit);
                let _ = claunch1ms_ui::quit_event_loop();
            }
            None => {}
        }
    }

    // -----------------------------------------------------------------------
    // Items
    // -----------------------------------------------------------------------

    fn spawn(&self, args: &[&str]) {
        if let Err(e) = process::spawn_self(args) {
            journal::note(&format!("{} could not be started: {e}", args[0]));
            self.tray.notify(&e.to_string());
        }
    }

    /// Have a helper open an item: `plain`, as `admin`, its `location`, or
    /// `with` files.
    fn start(&self, how: &str, item: &Item, files: &[String]) {
        let Ok(text) = toml::to_string(item) else { return };
        let mut args = vec!["--open", how, &text];
        args.extend(files.iter().map(String::as_str));
        self.spawn(&args);
    }

    fn open(&mut self, window: &Window, how: &str, item: &Item, stay: bool) {
        self.start(how, item, &[]);
        if self.config.general.hide_after_launch && !self.pinned && !stay {
            self.hide(window);
        }
    }

    fn toast(&mut self, window: &Window, text: &str, undo: bool) {
        self.launcher.show_toast(text, undo);
        window.after(TOAST, Duration::from_secs(8));
    }

    /// The columns on screen, for new items to come into sight.
    fn columns(&self) -> u16 {
        (self.view.first.1 + self.view.grid.1).clamp(1, u16::MAX.into()) as u16
    }

    /// Put new items on the page, from this cell on.
    fn add(&mut self, window: &Window, (row, col): (i32, i32), found: Vec<Item>) {
        let Some(first) = found.first().map(|item| item.name.clone()) else { return };
        let (count, page) = (found.len(), self.view.page);
        let (row, col) = (row.clamp(0, u16::MAX.into()) as u16, col.clamp(0, u16::MAX.into()) as u16);
        let columns = self.columns();
        self.change(|config| {
            if let Some(page) = config.pages.get_mut(page) {
                for item in found {
                    page.place(Item { row, col, ..item }, columns);
                }
            }
        });
        let t = self.t;
        let text =
            if count == 1 { fill(t.added, &[&first]) } else { fill(t.added_many, &[&count.to_string()]) };
        self.toast(window, &text, true);
    }

    fn remove(&mut self, window: &Window, at: (usize, usize)) {
        let item = self.config.pages[at.0].items[at.1].clone();
        self.change(|config| {
            if let Some((page, index)) = config.find(at.0, &item) {
                config.pages[page].items.remove(index);
            }
        });
        self.toast(window, &fill(self.t.removed, &[&item.name]), true);
    }

    fn take_back(&mut self) {
        if let Some(pages) = self.undo.pop() {
            self.write(|config| config.pages = pages);
            self.launcher.show_toast("", false);
        }
    }

    fn paste(&mut self, window: &Window, cell: Option<(i32, i32)>) -> bool {
        let found = drop::from_clipboard();
        let any = !found.is_empty();
        self.add(window, cell.unwrap_or((0, 0)), found);
        any
    }

    fn on_dragged(&mut self, window: &Window, at: Option<(i32, i32)>) {
        window.cancel(LEAVE);
        if at.is_some() && self.view.searching {
            self.end_search();
        }
        self.launcher.drag(at);
        if at.is_none() {
            self.expect_leaving(window);
        }
    }

    fn on_dropped(&mut self, window: &Window, at: (i32, i32), found: Vec<Item>) {
        let cell = self.launcher.drag(Some(at));
        self.launcher.drag(None);
        let Some(popup) = self.popup else { return };
        popup.focus();
        if found.is_empty() {
            return;
        }
        let onto = cell.and_then(|cell| self.item_at(cell)).filter(|item| item.kind == Kind::Program);
        let files = found.iter().all(|item| item.kind.is_file());
        if let Some(program) = onto.filter(|_| files) {
            let menu = [
                tray::Item::Plain(true, fill(self.t.open_with, &[&program.name])),
                tray::Item::Plain(false, self.t.add_here.into()),
            ];
            match popup.menu(&menu) {
                Some(true) => {
                    let files: Vec<String> = found.into_iter().map(|item| item.target).collect();
                    self.start("with", &program, &files);
                    if !self.pinned {
                        self.hide(window);
                    }
                    return;
                }
                Some(false) => {}
                None => return,
            }
        }
        self.add(window, cell.unwrap_or((0, 0)), found);
    }

    // -----------------------------------------------------------------------
    // What is done in the window
    // -----------------------------------------------------------------------

    fn on_act(&mut self, window: &Window, act: Act) {
        match act {
            Act::Open { row, col, control, shift } => {
                if let Some(item) = self.item_at((row, col)) {
                    let how = if control && shift { "admin" } else { "plain" };
                    self.open(window, how, &item, control && !shift);
                }
            }
            Act::Menu { row, col } => self.cell_menu(window, (row, col)),
            Act::Lift { row, col } => {
                let place = self.view.place_of(&self.config, (row, col));
                self.lifted = place.map(|(page, index)| (page, self.config.pages[page].items[index].clone()));
            }
            Act::Move { row, col } => {
                let Some((page, item)) = self.lifted.take() else { return };
                // Another page may have come up under it meanwhile.
                let onto = self.view.page;
                let (row, col) = (row.max(0) as u16, col.max(0) as u16);
                let columns = self.columns();
                self.change(|config| {
                    let Some((page, index)) = config.find(page, &item) else { return };
                    if page == onto {
                        config.pages[page].move_item(index, row, col);
                    } else if onto < config.pages.len() {
                        config.pages[page].items.remove(index);
                        config.pages[onto].place(Item { row, col, ..item }, columns);
                    }
                });
            }
            Act::Wheel { down, across, over_head, control } => {
                let (mut down, mut across) = self.view.wheel(down, across);
                let more = self.view.can_scroll(&self.config);
                if control {
                    return self.zoom(window, down);
                }
                if over_head || !(more.0 || more.1) {
                    return self.turn_page(-down);
                }
                if !more.0 && across == 0 {
                    (down, across) = (0, down);
                }
                self.view.scroll_by(&self.config, (-down, -across));
                self.launcher.scroll(self.view.first);
                self.launcher.point();
            }
            Act::Key { text, control, alt, shift } => self.on_key(window, &text, control, alt, shift),
            Act::Page(page) => self.go_to_page(page),
            Act::PageMenu(page) => self.page_menu(page),
            Act::Search if self.view.searching => self.end_search(),
            Act::Search => {
                // Who is about to type may leave with the pointer.
                self.by_mouse = false;
                self.search(String::new());
            }
            Act::Pin => {
                self.pinned = !self.pinned;
                self.draw();
            }
            Act::Settings => self.spawn(&["--settings"]),
            Act::Undo => self.take_back(),
            Act::Grab => {
                if let Some(popup) = self.popup {
                    popup.grab();
                }
            }
        }
    }

    fn item_at(&self, cell: (i32, i32)) -> Option<Item> {
        let (page, index) = self.view.place_of(&self.config, cell)?;
        Some(self.config.pages[page].items[index].clone())
    }

    fn edit(&self, page: usize, row: u16, col: u16) {
        self.spawn(&["--item", &page.to_string(), &row.to_string(), &col.to_string()]);
    }

    fn cell_menu(&mut self, window: &Window, cell: (i32, i32)) {
        use tray::Item::{Line, More, Plain};
        #[derive(Clone)]
        enum Choice {
            Open,
            Admin,
            Location,
            Copy,
            Move(usize),
            Edit,
            Remove,
            New,
            Paste,
            Undo,
            Page,
            Pages,
            Fit,
            Settings,
        }
        let Some(popup) = self.popup else { return };
        let t = self.t;
        let place = self.view.place_of(&self.config, cell);
        let item = place.map(|(page, index)| self.config.pages[page].items[index].clone());
        if item.is_none() && !self.view.query.is_empty() {
            return;
        }
        let mut menu = Vec::new();
        if let Some(item) = &item {
            menu.push(Plain(Choice::Open, t.open.into()));
            if matches!(item.kind, Kind::Program | Kind::Document) {
                menu.push(Plain(Choice::Admin, t.run_as_admin.into()));
            }
            if item.kind.is_file() {
                menu.push(Plain(Choice::Location, t.open_location.into()));
            }
            menu.push(Plain(Choice::Copy, t.copy_path.into()));
            menu.push(Line);
            if self.config.pages.len() > 1 {
                let pages = view::page_names(&self.config).into_iter().enumerate();
                let own = place.map(|(page, _)| page);
                let pages = pages.filter(|(page, _)| Some(*page) != own);
                menu.push(More(
                    t.move_to.into(),
                    pages.map(|(page, name)| Plain(Choice::Move(page), name)).collect(),
                ));
            }
            menu.push(Plain(Choice::Edit, t.edit.into()));
            menu.push(Plain(Choice::Remove, t.remove.into()));
        } else {
            menu.push(Plain(Choice::New, t.new_item.into()));
            menu.push(Plain(Choice::Paste, t.paste.into()));
            if !self.undo.is_empty() {
                menu.push(Plain(Choice::Undo, t.undo.into()));
            }
            menu.push(Line);
            menu.push(Plain(Choice::Page, t.new_page.into()));
            menu.push(Plain(Choice::Pages, t.edit_pages.into()));
            menu.push(Line);
            menu.push(Plain(Choice::Fit, t.fit_window.into()));
            menu.push(Plain(Choice::Settings, t.settings.into()));
        }
        let Some(choice) = popup.menu(&menu) else { return };
        match (choice, item, place) {
            (Choice::Open, Some(item), _) => self.open(window, "plain", &item, false),
            (Choice::Admin, Some(item), _) => self.open(window, "admin", &item, false),
            (Choice::Location, Some(item), _) => self.open(window, "location", &item, false),
            (Choice::Copy, Some(item), _) => {
                clipboard::set_text(&item.target);
            }
            (Choice::Move(to), Some(item), Some((from, _))) => {
                let columns = self.columns();
                self.change(|config| {
                    if let Some((page, index)) = config.find(from, &item)
                        && to < config.pages.len()
                    {
                        let item = config.pages[page].items.remove(index);
                        config.pages[to].place(Item { row: 0, col: 0, ..item }, columns);
                    }
                });
            }
            (Choice::Edit, Some(item), Some((page, _))) => self.edit(page, item.row, item.col),
            (Choice::Remove, _, Some(place)) => self.remove(window, place),
            (Choice::New, ..) => self.edit(self.view.page, cell.0.max(0) as u16, cell.1.max(0) as u16),
            (Choice::Paste, ..) => {
                self.paste(window, Some(cell));
            }
            (Choice::Undo, ..) => self.take_back(),
            (Choice::Page, ..) => self.new_page(),
            (Choice::Pages, ..) => self.spawn(&["--settings", "pages"]),
            (Choice::Fit, ..) => self.fit_window(),
            (Choice::Settings, ..) => self.spawn(&["--settings"]),
            _ => {}
        }
    }

    fn page_menu(&mut self, page: usize) {
        self.go_to_page(page);
        let Some(popup) = self.popup else { return };
        let menu = [
            tray::Item::Plain(true, self.t.new_page.into()),
            tray::Item::Plain(false, self.t.edit_pages.into()),
        ];
        match popup.menu(&menu) {
            Some(true) => self.new_page(),
            Some(false) => self.spawn(&["--settings", "pages"]),
            None => {}
        }
    }

    fn new_page(&mut self) {
        let t = self.t;
        self.change(|config| {
            config.pages.push(Page::new(fill(t.page_number, &[&(config.pages.len() + 1).to_string()])))
        });
        self.go_to_page(self.config.pages.len() - 1);
    }

    fn go_to_page(&mut self, page: usize) {
        if page < self.config.pages.len() && page != self.view.page {
            self.view.go_to(page);
            self.launcher.light(None);
            self.draw();
        }
    }

    fn turn_page(&mut self, by: i32) {
        let count = self.config.pages.len() as i32;
        if count > 1 && self.view.query.is_empty() {
            self.go_to_page((self.view.page as i32 + by).rem_euclid(count) as usize);
        }
    }

    fn search(&mut self, query: String) {
        self.view.search(&self.config, query);
        self.launcher.light((!self.view.query.is_empty() && !self.view.is_empty()).then_some((0, 0)));
        self.draw();
    }

    /// Back to the page.
    fn end_search(&mut self) {
        self.view.rest();
        self.launcher.light(None);
        self.draw();
    }

    fn on_key(&mut self, window: &Window, text: &str, control: bool, alt: bool, shift: bool) {
        let mut chars = text.chars();
        let (Some(key), None) = (chars.next(), chars.next()) else { return };
        // The keyboard is in use: the pointer lying elsewhere means nothing.
        self.by_mouse = false;
        let hot = self.launcher.hot();
        match key {
            '\u{1b}' if self.view.searching => self.end_search(),
            '\u{1b}' => self.hide(window),
            '\n' if alt => {
                if let Some((page, index)) = hot.and_then(|cell| self.view.place_of(&self.config, cell)) {
                    let item = &self.config.pages[page].items[index];
                    self.edit(page, item.row, item.col);
                }
            }
            '\n' => {
                if let Some((row, col)) = hot {
                    self.on_act(window, Act::Open { row, col, control, shift });
                }
            }
            '\u{8}' if !self.view.query.is_empty() => {
                let mut query = self.view.query.clone();
                query.pop();
                self.search(if control { String::new() } else { query });
            }
            '\u{7f}' => {
                if let Some(place) = hot.and_then(|cell| self.view.place_of(&self.config, cell)) {
                    self.remove(window, place);
                }
            }
            '\t' if control => self.turn_page(1),
            '\u{19}' if control => self.turn_page(-1),
            '\u{f72c}' => self.turn_page(-1),
            '\u{f72d}' => self.turn_page(1),
            '\u{f735}' => self.cell_menu(window, hot.unwrap_or((0, 0))),
            '\u{f700}'..='\u{f703}' | '\u{f729}' | '\u{f72b}' | '\t' | '\u{19}' => {
                let to = self.view.next(&self.config, hot, key);
                if let Some(cell) = to {
                    self.launcher.light(Some(cell));
                    self.view.reveal(&self.config, cell);
                    self.launcher.scroll(self.view.first);
                }
            }
            '1'..='9' if control => self.go_to_page(key as usize - '1' as usize),
            'z' | 'Z' if control => self.take_back(),
            'c' | 'C' if control => {
                if let Some(item) = hot.and_then(|cell| self.item_at(cell)) {
                    clipboard::set_text(&item.target);
                }
            }
            'v' | 'V' if control => {
                if !self.paste(window, hot)
                    && let Some(text) = clipboard::text()
                {
                    let line = text.lines().next().unwrap_or_default().trim();
                    self.search(self.view.query.clone() + line);
                }
            }
            ',' if control => self.spawn(&["--settings"]),
            _ if control || alt || key.is_control() || ('\u{e000}'..='\u{f8ff}').contains(&key) => {}
            ' ' if self.view.query.is_empty() => {}
            _ => {
                let mut query = self.view.query.clone();
                query.push(key);
                self.search(query);
            }
        }
    }

    /// Put on screen what there is to see.
    fn draw(&mut self) {
        self.view.follow(&self.config);
        let cells = self.view.cells(&self.config, &self.icons);
        self.launcher.show_head(
            &view::page_names(&self.config),
            self.view.page,
            self.view.searching.then_some(self.view.query.as_str()),
            self.pinned,
        );
        self.launcher.show_cells(cells, self.view.first, self.view.total(&self.config));
    }
}
