//! The launcher's window, as the background program works with it.
//!
//! What the user does there becomes an [`Act`], to be fetched when the
//! background program is next called ([`Notice::Wake`]): never in the middle
//! of a callback.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use claunch1ms_core::i18n::Texts;
use claunch1ms_core::model::{Config, Item, MIN_WINDOW};
use claunch1ms_win::icons;
use claunch1ms_win::main_window::{self, Notice};
use claunch1ms_win::popup::Popup;
use slint::winit_030::winit::dpi::PhysicalPosition;
use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::{WinitWindowAccessor, winit};
use slint::{ComponentHandle, Image, Model, VecModel};

use crate::{Cell, LauncherTexts, LauncherWindow, Theme, appearance, font, language};

/// Something done to the launcher. Cells are given as row and column of the
/// page, or of the results of a search.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Open {
        row: i32,
        col: i32,
        control: bool,
        shift: bool,
    },
    Menu {
        row: i32,
        col: i32,
    },
    /// It began to be dragged, and was let go of over a cell.
    Lift {
        row: i32,
        col: i32,
    },
    Move {
        row: i32,
        col: i32,
    },
    /// So far, positive up and to the left; over the head or the grid.
    Wheel {
        down: f32,
        across: f32,
        over_head: bool,
        control: bool,
    },
    Key {
        text: String,
        control: bool,
        alt: bool,
        shift: bool,
    },
    Page(usize),
    PageMenu(usize),
    Pin,
    Settings,
    Undo,
    /// The head was taken hold of.
    Grab,
}

/// The icons on screen, read from their files once.
pub struct Icons {
    folder: PathBuf,
    size: u32,
    /// The size they had before.
    before: u32,
    images: HashMap<PathBuf, Image>,
    /// Those of them that are still of the size before.
    lent: HashSet<PathBuf>,
    missing: HashSet<PathBuf>,
}

impl Icons {
    pub fn new(folder: PathBuf) -> Icons {
        Icons {
            folder,
            size: 0,
            before: 0,
            images: HashMap::new(),
            lent: HashSet::new(),
            missing: HashSet::new(),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// In pixels; `true` if that is another than before.
    pub fn set_size(&mut self, size: u32) -> bool {
        if size == self.size {
            return false;
        }
        self.before = std::mem::replace(&mut self.size, size);
        true
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    /// Read what the config needs and is not read yet, and forget the rest.
    pub fn load(&mut self, config: &Config) {
        let mut old = std::mem::take(&mut self.images);
        let lent = std::mem::take(&mut self.lent);
        self.missing.clear();
        for (_, _, item) in config.items() {
            let file = icons::file(&self.folder, item, self.size);
            // Of two items alike the first took it.
            if self.images.contains_key(&file) {
                continue;
            }
            let own = if lent.contains(&file) { None } else { old.remove(&file) };
            match own.or_else(|| icons::read(&file).map(|p| crate::image(&p))) {
                Some(image) => {
                    self.images.insert(file, image);
                }
                None => {
                    // Until it is fetched, the one of the size before stands
                    // in, drawn larger or smaller.
                    let before = icons::file(&self.folder, item, self.before);
                    if let Some(image) = old.remove(&file).or_else(|| old.get(&before).cloned()) {
                        self.images.insert(file.clone(), image);
                        self.lent.insert(file.clone());
                    }
                    self.missing.insert(file);
                }
            }
        }
    }

    /// The files of those there are none of yet.
    pub fn missing(&self) -> &HashSet<PathBuf> {
        &self.missing
    }

    pub fn get(&self, item: &Item) -> Option<Image> {
        self.images.get(&icons::file(&self.folder, item, self.size)).cloned()
    }

    /// Have all of them fetched again.
    pub fn clear(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
        self.images.clear();
        self.lent.clear();
    }
}

pub struct Launcher {
    window: LauncherWindow,
    cells: Rc<VecModel<Cell>>,
    acts: Rc<RefCell<VecDeque<Act>>>,
    popup: Rc<std::cell::Cell<Option<Popup>>>,
}

impl Launcher {
    /// Make the window, hidden. A [`Notice::Wake`] follows when it can be
    /// shown, with [`Launcher::popup`].
    pub fn new() -> Result<Launcher, slint::PlatformError> {
        slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("software".into())
            .with_winit_window_attributes_hook(|attributes: winit::window::WindowAttributes| {
                attributes
                    .with_active(false)
                    // Far off, until it has been taken charge of.
                    .with_position(PhysicalPosition::new(-32000, -32000))
                    .with_skip_taskbar(true)
                    .with_drag_and_drop(false)
            })
            .select()?;
        let window = LauncherWindow::new()?;
        let launcher = Launcher { window, cells: Rc::default(), acts: Rc::default(), popup: Rc::default() };
        launcher.window.set_cells(launcher.cells.clone().into());
        launcher.connect();
        launcher.window.show()?;
        let (weak, popup) = (launcher.window.as_weak(), launcher.popup.clone());
        slint::spawn_local(async move {
            let Some(window) = weak.upgrade() else { return };
            let Ok(window) = window.window().winit_window().await else { return };
            if let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|handle| handle.as_raw()) {
                popup.set(Some(Popup::adopt(handle.hwnd.get())));
                main_window::send(Notice::Wake);
            }
        })
        .map_err(|e| slint::PlatformError::Other(e.to_string()))?;
        Ok(launcher)
    }

    fn connect(&self) {
        let w = &self.window;
        let acts = self.acts.clone();
        let act = Rc::new(move |act: Act| {
            acts.borrow_mut().push_back(act);
            main_window::send(Notice::Wake);
        });
        macro_rules! on {
            ($on:ident($($arg:ident),*) => $act:expr) => {
                let send = act.clone();
                w.$on(move |$($arg),*| send($act));
            };
        }
        on!(on_opened(row, col, control, shift) => Act::Open { row, col, control, shift });
        on!(on_menu(row, col) => Act::Menu { row, col });
        on!(on_moved(row, col) => Act::Move { row, col });
        on!(on_wheel(down, across, over_head, control) => Act::Wheel { down, across, over_head, control });
        on!(on_key(text, control, alt, shift) => Act::Key { text: text.into(), control, alt, shift });
        on!(on_page_picked(page) => Act::Page(page as usize));
        on!(on_page_menu(page) => Act::PageMenu(page as usize));
        on!(on_pin_clicked() => Act::Pin);
        on!(on_settings_clicked() => Act::Settings);
        on!(on_undo_clicked() => Act::Undo);
        on!(on_head_grabbed() => Act::Grab);

        let at =
            |cells: &VecModel<Cell>, row, col| cells.iter().find(|cell| cell.row == row && cell.col == col);
        let (weak, cells, send) = (w.as_weak(), self.cells.clone(), act.clone());
        w.on_lifted(move |row, col| {
            let (Some(window), Some(cell)) = (weak.upgrade(), at(&cells, row, col)) else { return false };
            window.set_drag_icon(cell.icon);
            send(Act::Lift { row, col });
            true
        });
        let (weak, cells) = (w.as_weak(), self.cells.clone());
        w.on_hovered(move |row, col| {
            let Some(window) = weak.upgrade() else { return };
            let cell = at(&cells, row, col).unwrap_or_default();
            window.set_tip_name(cell.name);
        });
    }

    /// The window to show and hide, once it is there.
    pub fn popup(&self) -> Option<Popup> {
        self.popup.get()
    }

    /// Whether the toolkit thinks that something in it is still moving.
    pub fn is_moving(&self) -> bool {
        self.window.window().has_active_animations()
    }

    pub fn next_act(&self) -> Option<Act> {
        self.acts.borrow_mut().pop_front()
    }

    /// Take over what the config says about its looks.
    pub fn dress(&self, config: &Config, t: &Texts) {
        let (w, layout) = (&self.window, &config.layout);
        w.set_t(LauncherTexts {
            search: t.type_to_search.into(),
            empty: t.empty_page.into(),
            nothing: t.nothing_found.into(),
            pin: t.pin.into(),
            settings: t.settings.into(),
            undo: t.undo.into(),
        });
        w.set_columns(layout.columns.into());
        w.set_rows(layout.rows.into());
        w.set_own_width(layout.width.unwrap_or(0.0));
        w.set_own_height(layout.height.unwrap_or(0.0));
        w.set_icon_size(layout.icon_size);
        w.set_gap(layout.gap);
        w.set_names(layout.show_names);
        w.set_name_size(layout.name_size);
        w.set_solid(1.0 - f32::from(layout.transparency) / 100.0);
        let own = layout.font.trim();
        w.set_font(if own.is_empty() { font(language(config)) } else { own }.into());
        w.set_appearance(appearance(config));
    }

    /// The size text is to have, as Windows' "Text size" says.
    pub fn set_text_scale(&self, scale: f32) {
        self.window.global::<Theme>().set_scale(scale);
    }

    /// How large it is to be, in units of 1/96 inch.
    pub fn size(&self) -> (f32, f32) {
        let w = &self.window;
        (w.get_wanted_width().max(MIN_WINDOW.0), w.get_wanted_height().max(MIN_WINDOW.1))
    }

    /// So many whole rows and columns are seen in a window of this size.
    pub fn grid(&self, (width, height): (f32, f32)) -> (i32, i32) {
        let w = &self.window;
        // A cell is not to be lost to rounding.
        let whole = |room: f32, cell: f32| ((room / cell + 0.01) as i32).max(1);
        (
            whole(height - w.get_around_height(), w.get_cell()),
            whole(width - w.get_around_width(), w.get_cell()),
        )
    }

    /// `total` is how many rows and columns there are, `first` the ones to
    /// begin with.
    pub fn show_cells(&self, cells: Vec<Cell>, first: (i32, i32), total: (i32, i32)) {
        self.cells.set_vec(cells);
        self.window.set_total_rows(total.0);
        self.window.set_total_columns(total.1);
        self.scroll(first);
    }

    pub fn scroll(&self, (top, left): (i32, i32)) {
        self.window.set_top(top);
        self.window.set_left(left);
    }

    pub fn show_head(&self, pages: &[String], page: usize, query: &str, pinned: bool) {
        let pages: Vec<slint::SharedString> = pages.iter().map(Into::into).collect();
        self.window.set_pages(Rc::new(VecModel::from(pages)).into());
        self.window.set_page(page as i32);
        self.window.set_query(query.into());
        self.window.set_pinned(pinned);
    }

    pub fn show_toast(&self, text: &str, undo: bool) {
        self.window.set_toast(text.into());
        self.window.set_toast_undo(undo);
    }

    /// The cell that is lit.
    pub fn hot(&self) -> Option<(i32, i32)> {
        let hot = (self.window.get_hot_row(), self.window.get_hot_col());
        (hot.0 >= 0).then_some(hot)
    }

    pub fn light(&self, cell: Option<(i32, i32)>) {
        let (row, col) = cell.unwrap_or((-1, -1));
        self.window.set_hot_row(row);
        self.window.set_hot_col(col);
        self.window.set_tip_name("".into());
    }

    /// Light the cell under the pointer: the wheel moved the cells, not it.
    pub fn point(&self) {
        self.window.invoke_point();
    }

    /// Ready to be shown anew.
    pub fn rest(&self) {
        self.window.invoke_rest();
    }

    /// Something from outside is at this pixel of the window, or nowhere.
    /// The cell there.
    pub fn drag(&self, at: Option<(i32, i32)>) -> Option<(i32, i32)> {
        let w = &self.window;
        w.set_outside(at.is_some());
        let (x, y) = at?;
        let scale = w.window().scale_factor();
        w.set_drag_x(x as f32 / scale);
        w.set_drag_y(y as f32 / scale);
        let row = w.get_drag_row();
        (row >= 0).then_some((row, w.get_drag_col()))
    }
}
