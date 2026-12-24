//! What the launcher shows of the config: a page, or what a search found.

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
    /// What was found, by page and place in its list, best first.
    hits: Vec<(usize, usize)>,
    /// The first row on screen.
    pub top: i32,
    turned: f32,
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
    /// its top.
    pub fn rest(&mut self) {
        self.query.clear();
        self.hits.clear();
        self.top = 0;
        self.turned = 0.0;
    }

    pub fn go_to(&mut self, page: usize) {
        self.rest();
        self.page = page;
    }

    pub fn search(&mut self, config: &Config, query: String) {
        self.rest();
        self.query = query;
        self.follow(config);
    }

    /// The config may have changed.
    pub fn follow(&mut self, config: &Config) {
        self.page = self.page.min(config.pages.len().saturating_sub(1));
        self.hits =
            search::search(config, &self.query).into_iter().map(|hit| (hit.page, hit.index)).collect();
        self.scroll_by(config, 0);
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
        let columns = i32::from(config.layout.columns);
        let cell = |i: usize| (i as i32 / columns, i as i32 % columns);
        self.hits.iter().enumerate().map(|(i, &(page, index))| (cell(i), page, index)).collect()
    }

    /// The item in a cell, as page and place in its list.
    pub fn place_of(&self, config: &Config, cell: (i32, i32)) -> Option<(usize, usize)> {
        self.shown(config).into_iter().find(|(at, ..)| *at == cell).map(|(_, page, index)| (page, index))
    }

    pub fn cells(&self, config: &Config, icons: &Icons) -> Vec<Cell> {
        let searching = !self.query.is_empty() && config.pages.len() > 1;
        let names = if searching { page_names(config) } else { Vec::new() };
        self.shown(config)
            .into_iter()
            .map(|((row, col), page, index)| {
                let item = &config.pages[page].items[index];
                let page = names.get(page).map(|name| format!("{name}  ·  ")).unwrap_or_default();
                Cell {
                    row,
                    col,
                    name: item.name.as_str().into(),
                    details: format!("{page}{}", item.details()).into(),
                    icon: icons.get(item).unwrap_or_default(),
                    initial: item.name.chars().next().unwrap_or('?').to_uppercase().to_string().into(),
                }
            })
            .collect()
    }

    pub fn total_rows(&self, config: &Config) -> i32 {
        let used = self.shown(config).iter().map(|((row, _), ..)| row + 1).max().unwrap_or(0);
        used.max(config.layout.rows.into())
    }

    pub fn can_scroll(&self, config: &Config) -> bool {
        self.total_rows(config) > config.layout.rows.into()
    }

    pub fn scroll_by(&mut self, config: &Config, rows: i32) {
        self.top = (self.top + rows).clamp(0, self.total_rows(config) - i32::from(config.layout.rows));
    }

    /// Scroll no further than it takes to have this row on screen.
    pub fn reveal(&mut self, config: &Config, row: i32) {
        self.top = self.top.clamp(row + 1 - i32::from(config.layout.rows), row);
        self.scroll_by(config, 0);
    }

    /// The wheel was turned so far: whole steps, and the rest is kept.
    pub fn wheel(&mut self, by: f32) -> i32 {
        if by * self.turned < 0.0 {
            self.turned = 0.0;
        }
        self.turned += by;
        if self.turned.abs() < NOTCH {
            return 0;
        }
        std::mem::take(&mut self.turned).signum() as i32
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
        let (mut view, config) = (View::default(), config());
        assert!(view.can_scroll(&config));
        view.reveal(&config, 9);
        assert_eq!(view.top, 5);
        view.reveal(&config, 7);
        assert_eq!(view.top, 5);
        view.scroll_by(&config, 100);
        assert_eq!(view.top, 5);
        view.search(&config, "i2".into());
        assert_eq!((view.top, view.can_scroll(&config)), (0, false));
        assert_eq!(view.place_of(&config, (0, 0)), Some((0, 2)));
    }

    #[test]
    fn a_touchpad_adds_up() {
        let mut view = View::default();
        assert_eq!([view.wheel(15.0), view.wheel(15.0), view.wheel(15.0)], [0, 0, 1]);
        assert_eq!([view.wheel(15.0), view.wheel(-60.0), view.wheel(60.0)], [0, -1, 1]);
    }
}
