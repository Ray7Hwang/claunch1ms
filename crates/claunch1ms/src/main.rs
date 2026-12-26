//! claunch1ms: press a key, click an icon.
//!
//! One executable, several roles:
//!
//! - started plainly it is the [`guard`], which does nothing but keep the
//!   background program alive;
//! - `--daemon`, started by the guard, is the [background program](daemon):
//!   the launcher, hotkeys, the tray icon;
//! - `--settings` and `--item` are windows with a process of their own, so
//!   that their memory is gone when they close;
//! - `--open` opens an item and `--icons` fetches icons: a moment's work
//!   with the shell and whatever it loads, kept out of the background
//!   program.
//!
//! Started again while it runs, the program shows the launcher. `--quit`
//! ends the running one and waits until it is gone, for putting a new
//! version in its place.

#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod daemon;
mod files;
mod guard;

use std::path::Path;
use std::time::{Duration, Instant};

use claunch1ms_core::i18n::fill;
use claunch1ms_core::model::Item;
use claunch1ms_core::store::{Opened, Store};
use claunch1ms_ui::{item, settings};
use claunch1ms_win::launch::{self, How};
use claunch1ms_win::link::{self, News};
use claunch1ms_win::main_window::{self, Request};
use claunch1ms_win::{icons, journal, process, startup};

/// The name the settings window holds while it is open.
const SETTINGS: &str = "claunch1ms settings";
/// The name `--quit` holds while it waits; the guard starts nothing then.
const QUITTING: &str = "claunch1ms quitting";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    process::use_physical_pixels();
    match args[..] {
        ["--quit"] => std::process::exit(i32::from(!quit())),
        ["--daemon", ref rest @ ..] => daemon::run(rest.contains(&"--show")),
        ["--settings", ref rest @ ..] => {
            let Some(_claim) = process::Claim::take(SETTINGS) else {
                link::tell(News::Show);
                return;
            };
            settings::run(store(), if rest == ["pages"] { settings::PAGES } else { 0 });
        }
        ["--item", page, row, col] => {
            if let (Ok(page), Ok(row), Ok(col)) = (page.parse(), row.parse(), col.parse()) {
                item::run(store(), files::base(), page, row, col);
            }
        }
        ["--open", how, item, ref files @ ..] => open(how, item, files),
        ["--icons", size] => {
            if let (Ok(size), Opened::Read(config) | Opened::Damaged(config, _)) =
                (size.parse(), store().open())
            {
                for size in [size, icons::larger(size)] {
                    icons::fetch(&config, &files::dir().join(icons::FOLDER), size, &files::base());
                }
            }
        }
        _ => {
            // Already running: show the launcher, unless Windows did this.
            let by_hand = !args.contains(&startup::FLAG);
            if main_window::is_there() {
                if by_hand {
                    main_window::request(Request::Open);
                }
                return;
            }
            guard::run(by_hand);
        }
    }
}

fn store() -> Store {
    Store::new(files::dir(), journal::today)
}

/// Open an item, and say so if that fails.
fn open(how: &str, item: &str, files: &[&str]) {
    let Ok(item) =
        item.parse::<toml::Table>().map_err(|_| ()).and_then(|t| t.try_into::<Item>().map_err(|_| ()))
    else {
        return;
    };
    let how = match how {
        "admin" => How::Admin,
        "location" => How::Location,
        "with" => How::With(files.iter().map(ToString::to_string).collect()),
        _ => How::Plain,
    };
    let config = match store().open() {
        Opened::Read(config) | Opened::Damaged(config, _) => config,
        Opened::Missing => Default::default(),
    };
    let texts = claunch1ms_ui::language(&config).texts();
    if let Err(why) = launch::open(&item, &how, Path::new(&files::base()), texts) {
        journal::open(&files::dir());
        journal::note(&format!("could not open {}: {why}", item.target));
        process::message(&fill(texts.cannot_open, &[&item.name, &why]), false);
    }
}

/// End the running program, all of it, and wait until it is gone.
fn quit() -> bool {
    let _quitting = process::Claim::take(QUITTING);
    let start = Instant::now();
    let mut asked = false;
    link::tell(News::Quit);
    while process::is_claimed(guard::NAME) || link::is_open() || main_window::is_there() {
        if start.elapsed() > Duration::from_secs(10) {
            return false;
        }
        // It may be starting just now.
        asked = asked || main_window::request(Request::Quit);
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}
