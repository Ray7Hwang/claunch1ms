//! Find items by a typed query across all pages.
//!
//! Ranking follows CLaunch: a match nearer the start of the name ranks higher.
//! A match at a word start beats one inside a word. Chinese names also match
//! their pinyin, typed as initials (`wddn` for 我的电脑), in full
//! (`huishouzhan` for 回收站) or mixed (`huisz`); every reading of a
//! polyphonic character counts. Matches in the target path only count when
//! the name does not match.

use pinyin::{ToPinyin, ToPinyinMulti};

use crate::model::{Config, Kind};

/// One search result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub page: usize,
    pub index: usize,
    /// Lower is better.
    pub score: u32,
}

/// All items matching `query`, best first. An empty query matches nothing.
pub fn search(config: &Config, query: &str) -> Vec<Hit> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let latin = query.chars().all(|c| c.is_ascii_alphanumeric());
    let mut hits: Vec<Hit> = config
        .items()
        .filter_map(|(page, index, item)| {
            let name = item.name.to_lowercase();
            let score = if let Some(pos) = name.find(&query) {
                rank(&name, pos)
            } else if let Some(start) = latin.then(|| pinyin_match(&name, &query)).flatten() {
                500 + start
            } else {
                let target = item.target.to_lowercase();
                let name = target_name(item.kind, &target);
                name.find(&query).map(|pos| 1000 + rank(name, pos))?
            };
            Some(Hit { page, index, score })
        })
        .collect();
    hits.sort_by_key(|hit| (hit.score, hit.page, hit.index));
    hits
}

/// The part of a target (in lower case) people know it by. What all of them
/// have in common, such as `.exe`, is not: it would match everything.
fn target_name(kind: Kind, target: &str) -> &str {
    match kind {
        Kind::Url => target.split_once("://").map_or(target, |(_, rest)| rest.trim_start_matches("www.")),
        // `Microsoft.WindowsTerminal_8wekyb3d8bbwe!App`
        Kind::App => target.split(['_', '!']).next().unwrap_or(target),
        Kind::Shell => target.trim_start_matches("shell:"),
        _ => {
            let file = target.trim_end_matches(['\\', '/']);
            let file = file.rsplit(['\\', '/']).next().unwrap_or(file);
            [".exe", ".lnk", ".url"].iter().find_map(|end| file.strip_suffix(end)).unwrap_or(file)
        }
    }
}

/// Score of a match at byte offset `pos` of `text`.
fn rank(text: &str, pos: usize) -> u32 {
    let at_word_start = pos == 0 || text[..pos].chars().next_back().is_some_and(|c| !c.is_alphanumeric());
    let chars_before = u32::try_from(text[..pos].chars().count()).unwrap_or(u32::MAX / 2);
    if at_word_start { chars_before } else { 100 + chars_before }
}

/// Where in `name` (counted in characters) a pinyin spelling of `query`
/// starts, if the name has Chinese characters and one matches.
fn pinyin_match(name: &str, query: &str) -> Option<u32> {
    if !name.chars().any(|c| c.to_pinyin().is_some()) {
        return None;
    }
    let units: Vec<Vec<String>> = name.chars().filter(|c| c.is_alphanumeric()).map(spellings).collect();
    (0..units.len())
        .find(|&start| matches_from(&units[start..], query))
        .and_then(|start| u32::try_from(start).ok())
}

/// Every way to type one character: all plain pinyin readings of a Chinese
/// character, or the character itself.
fn spellings(c: char) -> Vec<String> {
    match c.to_pinyin_multi() {
        Some(readings) => {
            let mut all: Vec<String> = readings.into_iter().map(|p| p.plain().to_string()).collect();
            all.dedup();
            all
        }
        None => vec![c.to_string()],
    }
}

/// Whether `query` spells a run of `units` from the first one: each unit is
/// typed in full or by its first letter, and the query may end inside one.
fn matches_from(units: &[Vec<String>], query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let Some((unit, rest)) = units.split_first() else { return false };
    unit.iter().any(|spelling| {
        if let Some(remaining) = query.strip_prefix(spelling.as_str()) {
            if matches_from(rest, remaining) {
                return true;
            }
        } else if spelling.starts_with(query) {
            return true;
        }
        // Initial only: "w" for "wo".
        spelling.len() > 1 && query.as_bytes()[0] == spelling.as_bytes()[0] && matches_from(rest, &query[1..])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Item, Page};

    fn config(names: &[&str]) -> Config {
        let mut page = Page::new("p");
        for name in names {
            page.place(Item::new(*name, Kind::Program, format!("C:\\bin\\{name}.exe")), 8);
        }
        Config { pages: vec![page], ..Config::default() }
    }

    fn names(config: &Config, query: &str) -> Vec<String> {
        search(config, query).iter().map(|h| config.pages[h.page].items[h.index].name.clone()).collect()
    }

    #[test]
    fn prefix_beats_inner_match() {
        let config = config(&["Firefox", "Visual Studio Code", "Code"]);
        assert_eq!(names(&config, "code"), ["Code", "Visual Studio Code"]);
    }

    #[test]
    fn falls_back_to_target_and_handles_cjk() {
        let mut config = config(&["任务管理器"]);
        config.pages[0].items[0].target = "C:\\Windows\\System32\\Taskmgr.exe".into();
        assert_eq!(search(&config, "管理").len(), 1);
        assert_eq!(search(&config, "taskmgr").len(), 1);
        assert!(search(&config, "  ").is_empty());
        assert!(search(&config, "exe").is_empty() && search(&config, "system32").is_empty());
    }

    #[test]
    fn targets_match_by_what_they_are_known_by() {
        for (kind, target, name) in [
            (Kind::Program, "c:\\x\\code.exe", "code"),
            (Kind::Document, "c:\\x\\plan.pdf", "plan.pdf"),
            (Kind::Folder, "d:\\work\\", "work"),
            (Kind::Url, "https://www.example.com/a", "example.com/a"),
            (Kind::App, "microsoft.windowsterminal_8wekyb3d8bbwe!app", "microsoft.windowsterminal"),
            (Kind::Shell, "shell:recyclebinfolder", "recyclebinfolder"),
        ] {
            assert_eq!(target_name(kind, target), name);
        }
    }

    #[test]
    fn pinyin_initials_full_and_mixed() {
        let config = config(&["我的电脑", "回收站", "汽水音乐", "Win11设置", "Weixin"]);
        assert_eq!(names(&config, "wddn"), ["我的电脑"]);
        assert_eq!(names(&config, "huishouzhan"), ["回收站"]);
        assert_eq!(names(&config, "huisz"), ["回收站"]);
        assert_eq!(names(&config, "diann"), ["我的电脑"]);
        // 乐 is read both "le" and "yue".
        assert_eq!(names(&config, "qsyy"), ["汽水音乐"]);
        assert_eq!(names(&config, "yinyue"), ["汽水音乐"]);
        assert_eq!(names(&config, "shezhi"), ["Win11设置"]);
        // 收站 is "shou zhan", so "sz" finds both.
        assert_eq!(names(&config, "sz"), ["回收站", "Win11设置"]);
        // A plain name match ranks before a pinyin match.
        assert_eq!(names(&config, "w"), ["Win11设置", "Weixin", "我的电脑"]);
        assert!(names(&config, "xyz").is_empty());
    }
}
