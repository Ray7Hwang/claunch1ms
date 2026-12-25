//! The properties of an item, old or new.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use claunch1ms_core::i18n::Texts;
use claunch1ms_core::model::{Config, Item, Kind, Show, name_of};
use claunch1ms_core::store::{Opened, Store};
use claunch1ms_win::link::{self, News};
use claunch1ms_win::main_window::{self, Request};
use claunch1ms_win::{drop, icons, launch, process, window};
use slint::{CloseRequestResponse, ComponentHandle, SharedString, Timer, TimerMode};

use crate::{
    ItemValues, ItemWindow, Part, Recorded, Theme, appearance, dress, follow_text_size, font, language,
    put_in_the_middle, record, select_backend, words,
};

/// The preview's size, in pixels: enough for every scale up to 200 %.
const PREVIEW: u32 = 80;

/// The order the window lists them in.
const SHOWS: [Show; 3] = [Show::Normal, Show::Maximized, Show::Minimized];

struct State {
    store: Store,
    /// Relative paths start here.
    base: PathBuf,
    page: usize,
    config: Config,
    /// As it was when the window opened; none for a new one.
    before: Option<Item>,
    item: Item,
    /// The name was not typed: it follows the target.
    unnamed: bool,
    preview: Timer,
}

type Shared = Rc<RefCell<State>>;

/// Edit the item in this cell, or make one there.
pub fn run(store: Store, base: PathBuf, page: usize, row: u16, col: u16) {
    if let Err(e) = open(store, base, page, row, col) {
        process::message(&format!("claunch1ms: {e}"), false);
    }
}

fn open(store: Store, base: PathBuf, page: usize, row: u16, col: u16) -> Result<(), slint::PlatformError> {
    let config = match store.open() {
        Opened::Read(config) | Opened::Damaged(config, _) => config,
        Opened::Missing => return Ok(()),
    };
    let Some(there) = config.pages.get(page) else { return Ok(()) };
    let before = there.item_at(row, col).map(|index| there.items[index].clone());
    let item = before.clone().unwrap_or_else(|| Item { row, col, ..Item::new("", Kind::Program, "") });

    select_backend()?;
    let w = ItemWindow::new()?;
    let t = language(&config).texts();
    w.set_t(words(t));
    w.set_heading(if before.is_some() { t.edit_title } else { t.new_item_title }.into());
    w.set_ui_font(font(language(&config)).into());
    w.set_appearance(appearance(&config));
    w.on_dark_changed(dress);
    let is_new = before.is_none();
    let state = State { store, base, page, config, before, item, unnamed: is_new, preview: Timer::default() };
    let state = Rc::new(RefCell::new(state));
    connect(&w, &state, t);
    show(&w, &state);

    let _ = link::listen(link::Kind::Item, |news| {
        if news == News::Quit {
            let _ = slint::quit_event_loop();
        }
    });
    w.window().on_close_requested(|| {
        let _ = slint::quit_event_loop();
        CloseRequestResponse::HideWindow
    });
    follow_text_size(&w, 560.0, 470.0);
    let scale = w.global::<Theme>().get_scale();
    put_in_the_middle(w.window(), 560.0 * scale, 470.0 * scale);
    w.show()?;
    dress(w.get_is_dark());
    let weak = w.as_weak();
    Timer::single_shot(Duration::ZERO, move || {
        window::without_raw_input();
        if let Some(w) = weak.upgrade() {
            w.invoke_begin(is_new);
        }
    });
    slint::run_event_loop()?;
    main_window::request(Request::Resume);
    Ok(())
}

/// Put the item on screen, and its icon a little later.
fn show(w: &ItemWindow, state: &Shared) {
    let s = state.borrow();
    let item = &s.item;
    let runs = matches!(item.kind, Kind::Program | Kind::Document);
    w.set_v(ItemValues {
        name: item.name.as_str().into(),
        target: item.target.as_str().into(),
        args: item.args.as_str().into(),
        dir: item.work_dir.as_str().into(),
        icon: item.icon.as_str().into(),
        hotkey: item.hotkey.as_str().into(),
        show: SHOWS.iter().position(|&show| show == item.show).unwrap_or(0) as i32,
        admin: item.admin,
        switch_to: item.switch_to,
        has_args: runs || matches!(item.kind, Kind::Url | Kind::App),
        has_dir: runs,
        has_window: runs,
        has_switch: item.kind == Kind::Program,
    });
    w.set_complete(!item.target.trim().is_empty());
    let (weak, shared) = (w.as_weak(), state.clone());
    s.preview.start(TimerMode::SingleShot, Duration::from_millis(150), move || {
        let Some(w) = weak.upgrade() else { return };
        let s = shared.borrow();
        let picture =
            (!s.item.target.trim().is_empty()).then(|| icons::render(&s.item, PREVIEW, &s.base).ok());
        w.set_preview(picture.flatten().map(|p| crate::image(&p)).unwrap_or_default());
    });
}

impl State {
    fn set_target(&mut self, target: &str) {
        self.item.target = target.into();
        let known = self.before.as_ref().filter(|before| before.target == target).map(|before| before.kind);
        self.item.kind = known.unwrap_or_else(|| {
            let path = launch::resolve_path(target, &self.base);
            // A server that is not there would keep the window waiting.
            let is_dir = !path.starts_with(r"\\") && std::path::Path::new(&path).is_dir();
            Kind::guess(target, is_dir)
        });
        if self.unnamed {
            self.item.name = name_of(target, self.item.kind == Kind::Folder);
        }
    }

    /// Take what was picked in a dialog. A shortcut brings its settings.
    fn pick(&mut self, path: &str, is_dir: bool) {
        let found = drop::from_path(path, is_dir);
        let name = if self.unnamed { found.name } else { self.item.name.clone() };
        let old = &self.item;
        self.item = if found.args.is_empty() && self.before.is_some() {
            Item { name, kind: found.kind, target: found.target, ..old.clone() }
        } else {
            Item { name, row: old.row, col: old.col, hotkey: old.hotkey.clone(), ..found }
        };
    }

    fn save(&self) -> std::io::Result<()> {
        let mut item = self.item.clone();
        for text in [&mut item.name, &mut item.target, &mut item.args, &mut item.work_dir, &mut item.icon] {
            *text = text.trim().to_string();
        }
        item.target = item.target.trim_matches('"').to_string();
        if item.name.is_empty() {
            item.name = name_of(&item.target, item.kind == Kind::Folder);
        }
        self.store
            .edit(|config| {
                // It may have been moved meanwhile.
                if let Some((page, index)) = self.before.as_ref().and_then(|old| config.find(self.page, old))
                {
                    let there = &config.pages[page].items[index];
                    (item.row, item.col) = (there.row, there.col);
                    config.pages[page].items[index] = item;
                } else {
                    let (columns, page) =
                        (config.layout.columns, self.page.min(config.pages.len().saturating_sub(1)));
                    if let Some(page) = config.pages.get_mut(page) {
                        page.place(item, columns);
                    }
                }
            })
            .map(|_| ())
    }
}

fn connect(w: &ItemWindow, state: &Shared, t: &'static Texts) {
    macro_rules! on {
        ($on:ident, |$w:ident, $state:ident $(, $arg:ident)*| $do:expr) => {{
            let (weak, $state) = (w.as_weak(), state.clone());
            w.$on(move |$($arg),*| {
                let Some($w) = weak.upgrade() else { return };
                $do
            });
        }};
    }
    on!(on_typed, |w, state, part, text| {
        {
            let mut s = state.borrow_mut();
            let text: String = text.into();
            match part {
                Part::Name => {
                    s.unnamed = text.is_empty();
                    s.item.name = text;
                }
                Part::Target => s.set_target(&text),
                Part::Args => s.item.args = text,
                Part::Dir => s.item.work_dir = text,
                Part::Icon => s.item.icon = text,
            }
        }
        show(&w, &state);
    });
    on!(on_show_picked, |w, state, show_as| {
        state.borrow_mut().item.show = SHOWS[show_as.clamp(0, 2) as usize];
        show(&w, &state);
    });
    on!(on_admin_set, |w, state, on| {
        state.borrow_mut().item.admin = on;
        show(&w, &state);
    });
    on!(on_switch_set, |w, state, on| {
        state.borrow_mut().item.switch_to = on;
        show(&w, &state);
    });
    on!(on_recording, |w, _state, on| {
        main_window::request(if on { Request::Release } else { Request::Resume });
        w.set_hotkey_problem(SharedString::default());
    });
    on!(on_hotkey_recorded, |w, state, key, control, alt, shift, meta| {
        let recorded = {
            let s = state.borrow();
            let own = s.before.as_ref().unwrap_or(&s.item);
            record(&s.config, Some(own), &key, [control, alt, shift, meta], t)
        };
        match recorded {
            Recorded::Nothing => {}
            Recorded::Problem(problem) => w.set_hotkey_problem(problem.into()),
            Recorded::Hotkey(hotkey) => {
                state.borrow_mut().item.hotkey = hotkey;
                show(&w, &state);
                w.set_recorded_count(w.get_recorded_count() + 1);
            }
        }
    });
    on!(on_hotkey_cleared, |w, state| {
        state.borrow_mut().item.hotkey.clear();
        show(&w, &state);
    });
    on!(on_choose_file, |w, state| {
        if let Some(path) = window::ask_open(&[(t.programs, "*.*")]) {
            state.borrow_mut().pick(&path.to_string_lossy(), false);
            show(&w, &state);
        }
    });
    on!(on_choose_folder, |w, state| {
        if let Some(path) = window::ask_open(&[]) {
            state.borrow_mut().pick(&path.to_string_lossy(), true);
            show(&w, &state);
        }
    });
    on!(on_choose_icon, |w, state| {
        if let Some(path) = window::ask_open(&[(t.icon_files, "*.ico;*.exe;*.dll;*.icl")]) {
            state.borrow_mut().item.icon = path.to_string_lossy().into_owned();
            show(&w, &state);
        }
    });
    on!(on_saved, |_w, state| {
        let s = state.borrow();
        if s.item.target.trim().is_empty() {
            return;
        }
        match s.save() {
            Ok(()) => {
                let _ = slint::quit_event_loop();
            }
            Err(e) => {
                process::message(&claunch1ms_core::i18n::fill(t.not_saved, &[&e.to_string()]), false);
            }
        }
    });
    on!(on_cancelled, |_w, _state| {
        let _ = slint::quit_event_loop();
    });
}
