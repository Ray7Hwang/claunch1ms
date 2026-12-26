//! The configuration: pages of items placed on a grid, and the settings.
//!
//! Plain data, kept as TOML by [`crate::store`]. A key that is missing takes
//! its default, so that a config can be a few lines written by hand.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::i18n::Language;

pub const MAX_PAGES: usize = 100;
/// The grid may be set to this many cells either way.
pub const MAX_SIDE: u16 = 30;
/// The smallest the window can be, in units of 1/96 inch.
pub const MIN_WINDOW: (f32, f32) = (200.0, 110.0);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub layout: Layout,
    pub triggers: Triggers,
    #[serde(rename = "page")]
    pub pages: Vec<Page>,
}

impl Config {
    /// Repair what a hand-edited or imported file may get wrong: no pages,
    /// two items in one cell, sizes out of bounds.
    pub fn normalize(&mut self) {
        let layout = &mut self.layout;
        layout.columns = layout.columns.clamp(3, MAX_SIDE);
        layout.rows = layout.rows.clamp(1, MAX_SIDE);
        let within = |value: f32, low: f32, high: f32, default: f32| {
            if value.is_finite() { value.clamp(low, high) } else { default }
        };
        layout.icon_size = within(layout.icon_size, 16.0, 128.0, 32.0);
        layout.gap = within(layout.gap, 0.0, 60.0, 6.0);
        layout.name_size = within(layout.name_size, 8.0, 24.0, 12.0);
        layout.transparency = layout.transparency.min(90);
        let side = |side: Option<f32>, least: f32| {
            side.filter(|side| side.is_finite()).map(|side| side.clamp(least, 10_000.0))
        };
        layout.width = side(layout.width, MIN_WINDOW.0);
        layout.height = side(layout.height, MIN_WINDOW.1);
        if self.pages.is_empty() {
            self.pages.push(Page::default());
        }
        self.pages.truncate(MAX_PAGES);
        for page in &mut self.pages {
            page.normalize(self.layout.columns);
        }
    }

    /// All items with their page and their place in its list.
    pub fn items(&self) -> impl Iterator<Item = (usize, usize, &Item)> {
        self.pages
            .iter()
            .enumerate()
            .flat_map(|(p, page)| page.items.iter().enumerate().map(move |(i, item)| (p, i, item)))
    }

    /// Where `item` is now: at its old place, or wherever it was moved to.
    pub fn find(&self, page: usize, item: &Item) -> Option<(usize, usize)> {
        let index = |p: usize| self.pages.get(p)?.items.iter().position(|i| i == item).map(|i| (p, i));
        index(page).or_else(|| {
            self.items()
                .find(|(_, _, other)| Item { row: item.row, col: item.col, ..(*other).clone() } == *item)
                .map(|(p, i, _)| (p, i))
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// How the launcher behaves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// None: the one Windows is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    pub theme: Theme,
    /// Hide the launcher once an item was started.
    pub hide_after_launch: bool,
    /// Called with the mouse, it hides when the pointer leaves it.
    pub hide_on_leave: bool,
    /// So long after the pointer left, in milliseconds.
    pub hide_delay_ms: u32,
}

impl Default for General {
    fn default() -> Self {
        General {
            language: None,
            theme: Theme::System,
            hide_after_launch: true,
            hide_on_leave: true,
            hide_delay_ms: 300,
        }
    }
}

/// The grid, in units of 1/96 inch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// The window is as large as it takes for so many cells, unless it was
    /// given a size of its own. Never do they move an item: what does not
    /// fit is out of sight, where it was put.
    pub columns: u16,
    pub rows: u16,
    /// The size the user gave the window by dragging its edges.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    pub icon_size: f32,
    /// Between one icon with its name and the next.
    pub gap: f32,
    pub show_names: bool,
    pub name_size: f32,
    /// How much of what is behind shows through the background, in percent.
    /// Icons and names stay solid.
    pub transparency: u8,
    /// What is behind is blurred.
    pub glass: bool,
    /// A light follows the pointer, and the icon under it grows.
    pub motion: bool,
    /// Empty: the font of Windows.
    pub font: String,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            columns: 8,
            rows: 5,
            width: None,
            height: None,
            icon_size: 40.0,
            gap: 6.0,
            show_names: true,
            name_size: 12.0,
            transparency: 60,
            glass: true,
            motion: true,
            font: String::new(),
        }
    }
}

/// How the launcher is called.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Triggers {
    /// Empty: none.
    pub hotkey: String,
    /// Double-clicking an empty spot of the desktop.
    pub desktop_double_click: bool,
    /// Pushing the pointer into this corner of a screen.
    pub corner: Corner,
    /// Only with a mouse button held, as when dragging a file there.
    pub corner_needs_button: bool,
}

impl Default for Triggers {
    fn default() -> Self {
        Triggers {
            hotkey: "Alt+Q".into(),
            desktop_double_click: true,
            corner: Corner::None,
            corner_needs_button: true,
        }
    }
}

/// A corner of a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    #[default]
    None,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 5] =
        [Corner::None, Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "item", skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Item>,
}

impl Page {
    pub fn new(name: impl Into<String>) -> Self {
        Page { name: name.into(), items: Vec::new() }
    }

    pub fn item_at(&self, row: u16, col: u16) -> Option<usize> {
        self.items.iter().position(|item| item.row == row && item.col == col)
    }

    /// The last row that holds an item, plus one.
    pub fn used_rows(&self) -> u16 {
        self.items.iter().map(|item| item.row.saturating_add(1)).max().unwrap_or(0)
    }

    /// The last column that holds an item, plus one.
    pub fn used_columns(&self) -> u16 {
        self.items.iter().map(|item| item.col.saturating_add(1)).max().unwrap_or(0)
    }

    /// The first empty cell from this one on, in reading order. A cell beyond
    /// the `columns` is as good as any other.
    pub fn free_cell(&self, row: u16, col: u16, columns: u16) -> (u16, u16) {
        let columns = columns.max(col.saturating_add(1));
        let (mut row, mut col) = (row, col);
        while self.item_at(row, col).is_some() && row < u16::MAX {
            col += 1;
            if col == columns {
                (row, col) = (row + 1, 0);
            }
        }
        (row, col)
    }

    /// Add an item at its own cell, or the next one that is free. Returns
    /// its place in the list.
    pub fn place(&mut self, mut item: Item, columns: u16) -> usize {
        (item.row, item.col) = self.free_cell(item.row, item.col, columns);
        self.items.push(item);
        self.items.len() - 1
    }

    /// Move an item to a cell; one that is there already takes its old one.
    pub fn move_item(&mut self, index: usize, row: u16, col: u16) {
        let Some(item) = self.items.get(index) else { return };
        let old = (item.row, item.col);
        if let Some(other) = self.item_at(row, col) {
            (self.items[other].row, self.items[other].col) = old;
        }
        (self.items[index].row, self.items[index].col) = (row, col);
    }

    /// Give every item a cell of its own, in reading order. Items that
    /// already have one stay where they are, also beyond the `columns`.
    pub fn normalize(&mut self, columns: u16) {
        self.items.sort_by_key(|item| (item.row, item.col));
        for item in &mut self.items {
            // Nobody finds an item farther out than this.
            (item.row, item.col) = (item.row.min(1000), item.col.min(1000));
        }
        let mut taken = HashSet::new();
        let (alone, others): (Vec<Item>, Vec<Item>) =
            std::mem::take(&mut self.items).into_iter().partition(|item| taken.insert((item.row, item.col)));
        self.items = alone;
        for item in others {
            self.place(item, columns);
        }
        self.items.sort_by_key(|item| (item.row, item.col));
    }
}

/// Something that can be started.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub row: u16,
    pub col: u16,
    pub name: String,
    pub kind: Kind,
    /// A path, an address, a `shell:` place or an app's ID. `%NAME%` stands
    /// for an environment variable.
    pub target: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    /// Empty: the folder of the target.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub work_dir: String,
    /// Another icon: `path` or `path,number` of an .ico, .exe or .dll.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// Starts it from anywhere, without the launcher.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hotkey: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub show: Show,
    /// Run as administrator.
    #[serde(default, skip_serializing_if = "is_default")]
    pub admin: bool,
    /// Go to its window if it has one open, instead of starting another.
    #[serde(default, skip_serializing_if = "is_default")]
    pub switch_to: bool,
}

impl Item {
    pub fn new(name: impl Into<String>, kind: Kind, target: impl Into<String>) -> Self {
        Item {
            row: 0,
            col: 0,
            name: name.into(),
            kind,
            target: target.into(),
            args: String::new(),
            work_dir: String::new(),
            icon: String::new(),
            hotkey: String::new(),
            show: Show::Normal,
            admin: false,
            switch_to: false,
        }
    }

    /// An item for a file, folder or address, named after it.
    pub fn from_target(target: &str, is_dir: bool) -> Self {
        Item::new(name_of(target, is_dir), Kind::guess(target, is_dir), target)
    }

    /// What its target says: the path, with the arguments.
    pub fn details(&self) -> String {
        if self.args.is_empty() { self.target.clone() } else { format!("{} {}", self.target, self.args) }
    }
}

/// What to call something, from its path or address.
pub fn name_of(target: &str, is_dir: bool) -> String {
    let trimmed = target.trim().trim_end_matches(['\\', '/']);
    if let Some((_, rest)) = trimmed.split_once("://") {
        return rest.trim_start_matches("www.").split('/').next().unwrap_or(rest).to_string();
    }
    let file = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    let stem = match file.rsplit_once('.') {
        Some((stem, _)) if !is_dir && !stem.is_empty() => stem,
        _ => file,
    };
    // The root of a drive keeps its full name.
    if stem.is_empty() || stem.ends_with(':') { target.trim().to_string() } else { stem.to_string() }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// What an item points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Program,
    /// Any other file, shortcuts included; its own program opens it.
    Document,
    Folder,
    Url,
    /// An installed app, by its ID (AppUserModelID).
    App,
    /// A place such as `shell:RecycleBinFolder` or `::{…}`.
    Shell,
}

impl Kind {
    pub fn guess(target: &str, is_dir: bool) -> Kind {
        let lower = target.trim().to_ascii_lowercase();
        if lower.contains("://")
            || lower.starts_with("www.")
            || ["mailto:", "ms-settings:"].iter().any(|scheme| lower.starts_with(scheme))
        {
            return Kind::Url;
        }
        if lower.starts_with("shell:") || lower.starts_with("::{") {
            return Kind::Shell;
        }
        if is_dir || lower.ends_with(['\\', '/']) {
            return Kind::Folder;
        }
        // The ID of a packaged app: `Family_publisher!App`.
        if is_app_id(&lower) {
            return Kind::App;
        }
        const PROGRAMS: [&str; 5] = [".exe", ".com", ".bat", ".cmd", ".scr"];
        if PROGRAMS.iter().any(|ext| lower.ends_with(ext)) { Kind::Program } else { Kind::Document }
    }

    /// Whether the target is a path.
    pub fn is_file(self) -> bool {
        matches!(self, Kind::Program | Kind::Document | Kind::Folder)
    }
}

fn is_app_id(text: &str) -> bool {
    // The publisher is always 13 characters.
    text.split_once('!').and_then(|(family, _)| family.rsplit_once('_')).is_some_and(|(name, publisher)| {
        !name.contains(['\\', '/', ':'])
            && publisher.len() == 13
            && publisher.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

/// How the window of a program opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Show {
    #[default]
    Normal,
    Maximized,
    Minimized,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, row: u16, col: u16) -> Item {
        Item { row, col, ..Item::new(name, Kind::Program, format!("C:\\{name}.exe")) }
    }

    fn cells(page: &Page) -> Vec<(&str, u16, u16)> {
        page.items.iter().map(|i| (i.name.as_str(), i.row, i.col)).collect()
    }

    #[test]
    fn a_taken_cell_is_passed_over() {
        let mut page = Page::new("p");
        page.place(item("a", 0, 2), 3);
        page.place(item("b", 0, 2), 3);
        assert_eq!(cells(&page), [("a", 0, 2), ("b", 1, 0)]);
    }

    #[test]
    fn moving_onto_an_item_swaps_them() {
        let mut page = Page::new("p");
        page.place(item("a", 0, 0), 4);
        page.place(item("b", 0, 1), 4);
        page.move_item(0, 0, 1);
        assert_eq!(cells(&page), [("a", 0, 1), ("b", 0, 0)]);
        page.move_item(0, 0, 1);
        assert_eq!(cells(&page), [("a", 0, 1), ("b", 0, 0)]);
    }

    #[test]
    fn fewer_columns_move_nothing() {
        let mut page = Page::new("p");
        page.items = vec![item("a", 0, 0), item("b", 0, 0), item("c", 0, 5), item("d", 1, 0)];
        page.normalize(4);
        assert_eq!(cells(&page), [("a", 0, 0), ("b", 0, 1), ("c", 0, 5), ("d", 1, 0)]);
        assert_eq!((page.used_rows(), page.used_columns()), (2, 6));
    }

    #[test]
    fn an_item_is_found_after_it_moved() {
        let mut config = Config { pages: vec![Page::new("1"), Page::new("2")], ..Config::default() };
        config.pages[0].place(item("a", 0, 0), 8);
        let a = config.pages[0].items[0].clone();
        assert_eq!(config.find(0, &a), Some((0, 0)));
        config.pages[0].items.clear();
        config.pages[1].place(item("b", 0, 0), 8);
        config.pages[1].place(Item { row: 0, ..a.clone() }, 8);
        assert_eq!(config.find(0, &a), Some((1, 1)));
        config.pages[1].items.pop();
        assert_eq!(config.find(0, &a), None);
    }

    #[test]
    fn kinds_and_names_are_guessed() {
        assert_eq!(Kind::guess("https://example.com", false), Kind::Url);
        assert_eq!(Kind::guess("C:\\Tools\\x.EXE", false), Kind::Program);
        assert_eq!(Kind::guess("C:\\Docs\\a.xlsx", false), Kind::Document);
        assert_eq!(Kind::guess("D:\\", true), Kind::Folder);
        assert_eq!(Kind::guess("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", false), Kind::App);
        assert_eq!(Kind::guess("C:\\a_b!c.txt", false), Kind::Document);
        assert_eq!(Kind::guess("shell:RecycleBinFolder", false), Kind::Shell);
        assert_eq!(name_of("C:\\Tools\\Everything.exe", false), "Everything");
        assert_eq!(name_of("D:\\v1.2", true), "v1.2");
        assert_eq!(name_of("D:\\", true), "D:\\");
        assert_eq!(name_of("https://www.example.com/a/b", false), "example.com");
    }

    #[test]
    fn toml_round_trip_leaves_out_defaults() {
        let mut config = Config::default();
        config.normalize();
        config.pages[0].place(item("a", 0, 0), 8);
        config.pages[0].place(Item { admin: true, show: Show::Maximized, ..item("b", 0, 1) }, 8);
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(text.matches("admin").count(), 1);
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), config);
        assert!(toml::from_str::<Config>("").is_ok());
    }
}
