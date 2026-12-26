//! The settings window. Every change is written at once; the background
//! program notices and follows.

use std::cell::RefCell;
use std::rc::Rc;

use claunch1ms_core::i18n::{Language, Texts, fill};
use claunch1ms_core::model::{Config, Corner, Page, Theme as Appearance};
use claunch1ms_core::store::{Opened, Store};
use claunch1ms_core::{claunch, release};
use claunch1ms_win::link::{self, Kind, News};
use claunch1ms_win::main_window::{self, Request};
use claunch1ms_win::{process, startup, web, window};
use slint::{CloseRequestResponse, ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    PageRow, Question, Recorded, Setting, SettingsWindow, Values, appearance, dress, follow_text_size, font,
    language, put_in_the_middle, record, select_backend, words,
};

/// The section with the pages, for opening the window there.
pub const PAGES: i32 = 3;

/// What the dialog on screen asks.
enum Asked {
    Import(Box<Config>),
    DeletePage(usize),
    /// Only to be read.
    Nothing,
}

struct State {
    store: Store,
    config: Config,
    asked: Asked,
}

type Shared = Rc<RefCell<State>>;

/// Show the window until the user closes it.
pub fn run(store: Store, section: i32) {
    if let Err(e) = open(store, section) {
        process::message(&format!("claunch1ms: {e}"), false);
    }
}

fn load(store: &Store) -> Config {
    match store.open() {
        Opened::Read(config) | Opened::Damaged(config, _) => config,
        Opened::Missing => {
            let mut config = Config::default();
            config.normalize();
            config
        }
    }
}

fn open(store: Store, section: i32) -> Result<(), slint::PlatformError> {
    select_backend()?;
    let w = SettingsWindow::new()?;
    let state: Shared = Rc::new(RefCell::new(State { config: load(&store), store, asked: Asked::Nothing }));
    w.set_section(section);
    w.set_version(env!("CARGO_PKG_VERSION").into());
    w.set_claunch_found(claunch::find_data_dir().is_some());
    w.on_dark_changed(dress);
    connect(&w, &state);
    show(&w, &state.borrow().config);

    let (weak, shared) = (w.as_weak(), state.clone());
    let _ = link::listen(Kind::Settings, move |news| match news {
        News::Changed => {
            let Some(w) = weak.upgrade() else { return };
            let mut state = shared.borrow_mut();
            state.config = load(&state.store);
            show(&w, &state.config);
        }
        News::Show => window::come_forward(),
        News::Quit => {
            let _ = slint::quit_event_loop();
        }
    });
    w.window().on_close_requested(|| {
        let _ = slint::quit_event_loop();
        CloseRequestResponse::HideWindow
    });
    let room = window::room();
    w.set_room_width(room.0);
    w.set_room_height(room.1);
    follow_text_size(&w, 660.0, 420.0);
    put_in_the_middle(w.window(), w.get_wanted_width(), w.get_wanted_height());
    w.show()?;
    dress(w.get_is_dark());
    slint::Timer::single_shot(std::time::Duration::ZERO, window::without_raw_input);
    slint::run_event_loop()?;
    main_window::request(Request::Resume);
    Ok(())
}

fn texts(config: &Config) -> &'static Texts {
    language(config).texts()
}

/// Put what the config says on screen.
fn show(w: &SettingsWindow, config: &Config) {
    let t = texts(config);
    w.set_t(words(t));
    w.set_ui_font(font(language(config)).into());
    w.set_appearance(appearance(config));
    let mut languages: Vec<SharedString> = vec![t.as_windows.into()];
    languages.extend(Language::ALL.map(|language| language.name().into()));
    w.set_languages(ModelRc::new(VecModel::from(languages)));
    let (general, layout, triggers) = (&config.general, &config.layout, &config.triggers);
    let place = |place: Option<usize>| place.map_or(0, |i| i as i32);
    w.set_v(Values {
        language: place(
            general.language.and_then(|l| Language::ALL.iter().position(|&o| o == l)).map(|i| i + 1),
        ),
        theme: appearance(config),
        startup: startup::is_enabled(),
        hide_after_launch: general.hide_after_launch,
        hide_on_leave: general.hide_on_leave,
        hotkey: triggers.hotkey.as_str().into(),
        desktop: triggers.desktop_double_click,
        corner: place(Corner::ALL.iter().position(|&c| c == triggers.corner)),
        corner_button: triggers.corner_needs_button,
        columns: layout.columns.into(),
        rows: layout.rows.into(),
        icon_size: layout.icon_size.round() as i32,
        gap: layout.gap.round() as i32,
        show_names: layout.show_names,
        name_size: layout.name_size.round() as i32,
        transparency: layout.transparency.into(),
        glass: layout.glass,
        motion: layout.motion,
        font: layout.font.as_str().into(),
    });
    let rows: Vec<PageRow> = config
        .pages
        .iter()
        .map(|page| PageRow {
            name: page.name.as_str().into(),
            note: fill(t.items, &[&page.items.len().to_string()]).into(),
        })
        .collect();
    w.set_page_rows(ModelRc::new(VecModel::from(rows)));
}

fn edit(w: &SettingsWindow, state: &Shared, change: impl FnOnce(&mut Config)) {
    let mut state = state.borrow_mut();
    match state.store.edit(change) {
        Ok(config) => state.config = config,
        Err(e) => {
            state.asked = Asked::Nothing;
            let t = texts(&state.config);
            ask(w, &fill(t.not_saved, &[&e.to_string()]), "", "OK", "", false);
        }
    }
    show(w, &state.config);
}

fn ask(w: &SettingsWindow, title: &str, text: &str, yes: &str, no: &str, danger: bool) {
    w.set_question(Question {
        title: title.into(),
        text: text.into(),
        yes: yes.into(),
        no: no.into(),
        danger,
    });
}

fn connect(w: &SettingsWindow, state: &Shared) {
    macro_rules! on {
        ($on:ident, |$w:ident, $state:ident $(, $arg:ident)*| $do:expr) => {{
            let (weak, $state) = (w.as_weak(), state.clone());
            w.$on(move |$($arg),*| {
                let Some($w) = weak.upgrade() else { return };
                $do
            });
        }};
    }
    on!(on_set, |w, state, setting, value| set(&w, &state, setting, value));
    on!(on_set_font, |w, state, name| {
        if name.trim() != state.borrow().config.layout.font {
            edit(&w, &state, |config| config.layout.font = name.trim().into());
        }
    });
    on!(on_recording, |w, _state, on| {
        main_window::request(if on { Request::Release } else { Request::Resume });
        w.set_hotkey_problem("".into());
    });
    on!(on_hotkey_recorded, |w, state, key, control, alt, shift, meta| {
        let config = state.borrow().config.clone();
        match record(&config, None, &key, [control, alt, shift, meta], texts(&config)) {
            Recorded::Nothing => {}
            Recorded::Problem(problem) => w.set_hotkey_problem(problem.into()),
            Recorded::Hotkey(hotkey) => {
                edit(&w, &state, |config| config.triggers.hotkey = hotkey);
                w.set_recorded_count(w.get_recorded_count() + 1);
            }
        }
    });
    on!(on_hotkey_cleared, |w, state| edit(&w, &state, |config| config.triggers.hotkey.clear()));
    on!(on_folder_clicked, |_w, state| {
        window::open(&state.borrow().store.dir().to_string_lossy());
    });
    on!(on_icons_clicked, |_w, _state| {
        main_window::request(Request::Icons);
    });
    on!(on_import_clicked, |w, state| {
        let Some(Ok(import)) = claunch::find_data_dir().map(|dir| claunch::import_dir(&dir)) else { return };
        let mut state = state.borrow_mut();
        let t = texts(&state.config);
        let mut text = fill(t.import_text, &[&import.imported.to_string()]);
        if !import.skipped.is_empty() {
            text = format!("{text}\n{}", fill(t.import_skipped, &[&import.skipped.join(", ")]));
        }
        state.asked = Asked::Import(Box::new(import.config));
        ask(&w, t.import_ask, &text, t.replace, t.cancel, false);
    });
    on!(on_answered, |w, state, yes| {
        w.set_question(Question::default());
        let asked = std::mem::replace(&mut state.borrow_mut().asked, Asked::Nothing);
        match asked {
            Asked::Import(new) if yes => edit(&w, &state, |config| {
                // How the window looks and speaks is not CLaunch's.
                let general = config.general.clone();
                *config = *new;
                config.general.language = general.language;
                config.general.theme = general.theme;
            }),
            Asked::DeletePage(index) if yes => edit(&w, &state, |config| {
                if index < config.pages.len() {
                    config.pages.remove(index);
                }
            }),
            _ => {}
        }
    });
    on!(on_page_renamed, |w, state, index, name| {
        let index = index as usize;
        let name = name.trim();
        if state.borrow().config.pages.get(index).is_some_and(|page| page.name != name) {
            edit(&w, &state, |config| {
                if let Some(page) = config.pages.get_mut(index) {
                    page.name = name.into();
                }
            });
        }
    });
    on!(on_page_moved, |w, state, index, by| edit(&w, &state, |config| {
        let (from, to) = (index as usize, (index + by) as usize);
        if from < config.pages.len() && to < config.pages.len() {
            config.pages.swap(from, to);
        }
    }));
    on!(on_page_deleted, |w, state, index| {
        let index = index as usize;
        let Some(page) = state.borrow().config.pages.get(index).cloned() else { return };
        if page.items.is_empty() {
            return edit(&w, &state, |config| {
                if config.pages.get(index).is_some_and(|page| page.items.is_empty()) {
                    config.pages.remove(index);
                }
            });
        }
        let mut state = state.borrow_mut();
        state.asked = Asked::DeletePage(index);
        let t = texts(&state.config);
        let name = if page.name.is_empty() { (index + 1).to_string() } else { page.name };
        let text = fill(t.delete_page_text, &[&page.items.len().to_string()]);
        ask(&w, &fill(t.delete_page_ask, &[&name]), &text, t.delete, t.cancel, true);
    });
    on!(on_page_added, |w, state| edit(&w, &state, |config| {
        let name = fill(texts(config).page_number, &[&(config.pages.len() + 1).to_string()]);
        config.pages.push(Page::new(name));
    }));
    on!(on_open_page, |_w, _state| {
        window::open(release::PAGE);
    });
    on!(on_check_updates, |w, state| check_updates(&w, texts(&state.borrow().config)));
}

fn set(w: &SettingsWindow, state: &Shared, setting: Setting, value: i32) {
    let on = value != 0;
    if setting == Setting::Startup {
        if let Err(e) = startup::set(on) {
            ask(w, &e, "", "OK", "", false);
        }
        return show(w, &state.borrow().config);
    }
    edit(w, state, |config| {
        let (general, layout, triggers) = (&mut config.general, &mut config.layout, &mut config.triggers);
        match setting {
            Setting::Language => {
                general.language =
                    (value as usize).checked_sub(1).and_then(|i| Language::ALL.get(i)).copied();
            }
            Setting::Theme => {
                general.theme =
                    [Appearance::System, Appearance::Light, Appearance::Dark][value.clamp(0, 2) as usize];
            }
            Setting::Startup => {}
            Setting::HideAfterLaunch => general.hide_after_launch = on,
            Setting::HideOnLeave => general.hide_on_leave = on,
            Setting::Desktop => triggers.desktop_double_click = on,
            Setting::Corner => triggers.corner = Corner::ALL[value.clamp(0, 4) as usize],
            Setting::CornerButton => triggers.corner_needs_button = on,
            // Asked for in cells, the window no longer has a size of its own.
            Setting::Columns => (layout.columns, layout.width) = (value as u16, None),
            Setting::Rows => (layout.rows, layout.height) = (value as u16, None),
            Setting::IconSize => layout.icon_size = value as f32,
            Setting::Gap => layout.gap = value as f32,
            Setting::ShowNames => layout.show_names = on,
            Setting::NameSize => layout.name_size = value as f32,
            Setting::Glass => layout.glass = on,
            Setting::Motion => layout.motion = on,
            Setting::Transparency => layout.transparency = value.clamp(0, 90) as u8,
        }
    });
}

fn check_updates(w: &SettingsWindow, t: &'static Texts) {
    w.set_checking(true);
    w.set_update_note(t.checking.into());
    let weak = w.as_weak();
    std::thread::spawn(move || {
        let latest = web::latest_version();
        let _ = weak.upgrade_in_event_loop(move |w| {
            let own = release::Version::parse(env!("CARGO_PKG_VERSION"));
            let (note, found) = match &latest {
                Ok(Some(latest)) if release::Version::parse(latest) > own => {
                    (fill(t.update_found, &[latest]), true)
                }
                Ok(_) => (t.up_to_date.into(), false),
                Err(e) => (fill(t.update_failed, &[e]), false),
            };
            w.set_checking(false);
            w.set_update_note(note.into());
            w.set_update_found(found);
        });
    });
}
