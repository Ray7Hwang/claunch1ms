//! What the launcher shows of the config: a page, or what a search found.

use std::path::PathBuf;

use claunch1ms_core::Config;
use claunch1ms_core::search;
use claunch1ms_ui::Cell;
use claunch1ms_ui::launcher::Icons;

/// So much on the wheel is one row; a mouse gives more at a time, a touchpad
/// less.
const NOTCH: f32 = 40.0;

#[derive(Debug, Default)]
pub struct View {
    pub page: usize,
    pub query: String,
    /// There is a line to type into, though perhaps nothing in it yet.
    pub searching: bool,
    /// What was found, by page and place in its list, best first.
    hits: Vec<(usize, usize)>,
    /// So many whole rows and columns are on screen.
    pub grid: (i32, i32),
    /// The first row and column on screen.
    pub first: (i32, i32),
    /// By the wheel: down, across.
    turned: (f32, f32),
}

/// The names of the pages; those without one are numbered.
pub fn page_names(config: &Config) -> Vec<String> {
    let name = |(i, page): (usize, &claunch1ms_core::Page)| {
        if page.name.is_empty() { (i + 1).to_string() } else { page.name.clone() }
    };
    config.pages.iter().enumerate().map(name).collect()
}

impl View {
    /// As it is to be when the launcher is next called: the same page, from
    /// its beginning.
    pub fn rest(&mut self) {
        self.query.clear();
        self.searching = false;
        self.hits.clear();
        self.first = (0, 0);
        self.turned = (0.0, 0.0);
    }

    pub fn go_to(&mut self, page: usize) {
        self.rest();
        self.page = page;
    }

    pub fn search(&mut self, config: &Config, query: String) {
        self.rest();
        self.query = query;
        self.searching = true;
        self.follow(config);
    }

    /// The config may have changed.
    pub fn follow(&mut self, config: &Config) {
        self.page = self.page.min(config.pages.len().saturating_sub(1));
        self.hits =
            search::search(config, &self.query).into_iter().map(|hit| (hit.page, hit.index)).collect();
        self.scroll_by(config, (0, 0));
    }

    pub fn is_empty(&self) -> bool {
        self.hits.is_empty()
    }

    /// The items on show: cell, page and place in its list.
    fn shown(&self, config: &Config) -> Vec<((i32, i32), usize, usize)> {
        if self.query.is_empty() {
            let items = config.pages.get(self.page).map(|page| page.items.as_slice()).unwrap_or_default();
            return items
                .iter()
                .enumerate()
                .map(|(i, item)| ((item.row.into(), item.col.into()), self.page, i))
                .collect();
        }
        let columns = self.grid.1.max(1);
        let cell = |i: usize| (i as i32 / columns, i as i32 % columns);
        self.hits.iter().enumerate().map(|(i, &(page, index))| (cell(i), page, index)).collect()
    }

    /// The item in a cell, as page and place in its list.
    pub fn place_of(&self, config: &Config, cell: (i32, i32)) -> Option<(usize, usize)> {
        self.shown(config).into_iter().find(|(at, ..)| *at == cell).map(|(_, page, index)| (page, index))
    }

    /// What is in each cell on show, and the file of its larger icon.
    pub fn cells(&self, config: &Config, icons: &Icons) -> Vec<(Cell, PathBuf)> {
        let searching = !self.query.is_empty() && config.pages.len() > 1;
        let names = if searching { page_names(config) } else { Vec::new() };
        self.shown(config)
            .into_iter()
            .map(|((row, col), page, index)| {
                let item = &config.pages[page].items[index];
                let page = names.get(page).map(|name| format!("{name}  ·  ")).unwrap_or_default();
                let cell = Cell {
                    row,
                    col,
                    name: item.name.as_str().into(),
                    details: format!("{page}{}", item.details()).into(),
                    icon: icons.get(item).unwrap_or_default(),
                    initial: item.name.chars().next().unwrap_or('?').to_uppercase().to_string().into(),
                    ..Cell::default()
                };
                (cell, icons.larger(item))
            })
            .collect()
    }

    /// How many rows and columns there are, no less than are on screen.
    pub fn total(&self, config: &Config) -> (i32, i32) {
        self.shown(config)
            .iter()
            .fold(self.grid, |(rows, cols), ((row, col), ..)| (rows.max(row + 1), cols.max(col + 1)))
    }

    /// Whether there is more than fits: down, across.
    pub fn can_scroll(&self, config: &Config) -> (bool, bool) {
        let total = self.total(config);
        (total.0 > self.grid.0, total.1 > self.grid.1)
    }

    pub fn scroll_by(&mut self, config: &Config, (rows, cols): (i32, i32)) {
        let total = self.total(config);
        self.first = (
            (self.first.0 + rows).clamp(0, total.0 - self.grid.0),
            (self.first.1 + cols).clamp(0, total.1 - self.grid.1),
        );
    }

    /// Scroll no further than it takes to have this cell on screen.
    pub fn reveal(&mut self, config: &Config, (row, col): (i32, i32)) {
        self.first = (
            self.first.0.clamp((row + 1 - self.grid.0).min(row), row),
            self.first.1.clamp((col + 1 - self.grid.1).min(col), col),
        );
        self.scroll_by(config, (0, 0));
    }

    /// The wheel was turned so far, down and across: whole steps, and the
    /// rest is kept.
    pub fn wheel(&mut self, down: f32, across: f32) -> (i32, i32) {
        let step = |turned: &mut f32, by: f32| {
            if by * *turned < 0.0 {
                *turned = 0.0;
            }
            *turned += by;
            if turned.abs() < NOTCH { 0 } else { std::mem::take(turned).signum() as i32 }
        };
        (step(&mut self.turned.0, down), step(&mut self.turned.1, across))
    }

    /// Where an arrow key leads from this cell; from nowhere, to the first.
    pub fn next(&self, config: &Config, from: Option<(i32, i32)>, key: char) -> Option<(i32, i32)> {
        let mut cells: Vec<(i32, i32)> = self.shown(config).into_iter().map(|(cell, ..)| cell).collect();
        cells.sort_unstable();
        let (first, last) = (*cells.first()?, *cells.last()?);
        let Some(from) = from else { return Some(first) };
        // The nearest column of the next row that has anything.
        let row_like = |row: Option<i32>| {
            let row = row?;
            cells.iter().copied().filter(|cell| cell.0 == row).min_by_key(|cell| (cell.1 - from.1).abs())
        };
        let to = match key {
            '\u{f700}' => row_like(cells.iter().map(|cell| cell.0).filter(|&row| row < from.0).max()),
            '\u{f701}' => row_like(cells.iter().map(|cell| cell.0).filter(|&row| row > from.0).min()),
            '\u{f702}' | '\u{19}' => {
                Some(cells.iter().rev().copied().find(|&cell| cell < from).unwrap_or(last))
            }
            '\u{f703}' | '\t' => Some(cells.iter().copied().find(|&cell| cell > from).unwrap_or(first)),
            '\u{f729}' => Some(first),
            _ => Some(last),
        };
        to.or(Some(from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use claunch1ms_core::model::{Item, Kind, Page};

    fn config() -> Config {
        let mut config = Config { pages: vec![Page::new("")], ..Config::default() };
        for (row, col) in [(0, 0), (0, 3), (2, 2), (9, 0)] {
            config.pages[0].items.push(Item { row, col, ..Item::new(format!("i{row}"), Kind::Program, "x") });
        }
        config
    }

    #[test]
    fn arrows_go_from_item_to_item() {
        let (view, config) = (View::default(), config());
        let go = |from, key| view.next(&config, Some(from), key).unwrap();
        assert_eq!(view.next(&config, None, '\u{f703}'), Some((0, 0)));
        assert_eq!(
            [go((0, 0), '\u{f703}'), go((0, 3), '\u{f703}'), go((9, 0), '\u{f703}')],
            [(0, 3), (2, 2), (0, 0)]
        );
        assert_eq!(
            [go((0, 0), '\u{f701}'), go((2, 2), '\u{f700}'), go((0, 3), '\u{f700}')],
            [(2, 2), (0, 3), (0, 3)]
        );
        assert_eq!([go((0, 3), '\u{f729}'), go((0, 3), '\u{f72b}')], [(0, 0), (9, 0)]);
    }

    #[test]
    fn it_scrolls_no_further_than_it_must() {
        let (mut view, config) = (View { grid: (5, 3), ..View::default() }, config());
        assert_eq!((view.can_scroll(&config), view.total(&config)), ((true, true), (10, 4)));
        view.reveal(&config, (9, 0));
        assert_eq!(view.first, (5, 0));
        view.reveal(&config, (7, 3));
        assert_eq!(view.first, (5, 1));
        view.scroll_by(&config, (100, -100));
        assert_eq!(view.first, (5, 0));
        view.search(&config, "i2".into());
        assert_eq!((view.first, view.can_scroll(&config)), ((0, 0), (false, false)));
        assert_eq!(view.place_of(&config, (0, 0)), Some((0, 2)));
    }

    #[test]
    fn a_touchpad_adds_up() {
        let mut view = View::default();
        let mut wheel = |down| view.wheel(down, 0.0).0;
        assert_eq!([wheel(15.0), wheel(15.0), wheel(15.0)], [0, 0, 1]);
        assert_eq!([wheel(15.0), wheel(-60.0), wheel(60.0)], [0, -1, 1]);
        assert_eq!(view.wheel(0.0, -60.0), (0, -1));
    }
}
