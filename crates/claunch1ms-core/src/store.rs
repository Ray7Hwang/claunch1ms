//! Keeping the config: written so that a crash or power cut never leaves
//! half of it, and so that a mistake can be taken back.
//!
//! Two processes change it: the launcher (moving, adding and deleting items)
//! and the settings window. Each change goes through [`Store::edit`], which
//! reads the file, changes it and writes it back while holding a lock file,
//! so neither can undo what the other just did.
//!
//! Beside `config.toml` there are `config.bak.toml`, the version before the
//! last change, and `backup/`, the first version of each of the last days
//! something was changed on.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::model::Config;

pub const FILE_NAME: &str = "config.toml";
const PREVIOUS: &str = "config.bak.toml";
const DAMAGED: &str = "config.damaged.toml";
const BACKUPS: &str = "backup";
/// So many days are kept.
const DAYS: usize = 15;

const HEADER: &str = "\
# claunch1ms. You can change this file while the program runs; it is read
# again as soon as it is saved. What the settings mean: see the README.

";

/// What came of opening the config.
#[derive(Debug, Clone, PartialEq)]
pub enum Opened {
    Read(Config),
    /// There is none yet.
    Missing,
    /// It cannot be read, and why. The last good version is used instead, or
    /// an empty config if there is none.
    Damaged(Config, String),
}

/// The folder the config is kept in.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
    /// Today, as `2026-12-24`.
    today: fn() -> String,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>, today: fn() -> String) -> Store {
        Store { dir: dir.into(), today }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn file(&self) -> PathBuf {
        self.dir.join(FILE_NAME)
    }

    pub fn open(&self) -> Opened {
        match read(&self.file()) {
            Ok(Some(config)) => Opened::Read(config),
            Ok(None) => Opened::Missing,
            Err(why) => {
                let mut last = read(&self.dir.join(PREVIOUS)).ok().flatten().unwrap_or_default();
                last.normalize();
                Opened::Damaged(last, why)
            }
        }
    }

    /// Change the config: `change` gets it as it is on the disk now. Returns
    /// what was written. A config that cannot be read is put aside, not
    /// written over, and the change is made to the last good one.
    pub fn edit(&self, change: impl FnOnce(&mut Config)) -> io::Result<Config> {
        fs::create_dir_all(&self.dir)?;
        let lock = File::create(self.dir.join(".lock"))?;
        lock.lock()?;
        let (before, damaged) = match self.open() {
            Opened::Read(config) => (Some(config), false),
            Opened::Missing => (None, false),
            Opened::Damaged(config, _) => (Some(config), true),
        };
        let mut config = before.clone().unwrap_or_default();
        change(&mut config);
        config.normalize();
        if before.as_ref() == Some(&config) && !damaged {
            return Ok(config);
        }
        if damaged {
            replace(&self.file(), &self.dir.join(DAMAGED))?;
        } else if before.is_some() {
            self.keep_previous();
        }
        let text = toml::to_string_pretty(&config).map_err(io::Error::other)?;
        write(&self.file(), format!("{HEADER}{text}").as_bytes())?;
        Ok(config)
    }

    /// Copy the config that is about to be replaced. That this may fail does
    /// not stop the change.
    fn keep_previous(&self) {
        let file = self.file();
        let _ = fs::copy(&file, self.dir.join(PREVIOUS));
        let folder = self.dir.join(BACKUPS);
        let today = folder.join(format!("config-{}.toml", (self.today)()));
        if today.exists() || fs::create_dir_all(&folder).is_err() {
            return;
        }
        let _ = fs::copy(&file, today);
        let mut days: Vec<PathBuf> = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                name.starts_with("config-") && name.ends_with(".toml")
            })
            .collect();
        days.sort();
        for old in days.iter().rev().skip(DAYS) {
            let _ = fs::remove_file(old);
        }
    }
}

/// Read a config; `None` if there is no file, or an empty one.
fn read(path: &Path) -> Result<Option<Config>, String> {
    let text = loop_while_in_use(|| fs::read_to_string(path));
    let text = match text {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other.map_err(|e| e.to_string())?,
    };
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(None);
    }
    let mut config: Config = toml::from_str(text).map_err(|e| {
        // One line of it is enough: where, and what.
        let line = e.span().map_or(0, |span| text[..span.start.min(text.len())].lines().count().max(1));
        format!("line {line}: {}", e.message())
    })?;
    config.normalize();
    Ok(Some(config))
}

/// Replace the file at `path`: written to a sibling, put on the disk, and
/// only then renamed over the old one.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    let written = File::create(&tmp).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    let replaced = written.and_then(|()| replace(&tmp, path));
    if replaced.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    replaced
}

fn replace(from: &Path, to: &Path) -> io::Result<()> {
    loop_while_in_use(|| fs::rename(from, to))
}

/// A virus scanner, backup or sync program may have a file open for a
/// moment: try again a few times.
fn loop_while_in_use<T>(mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut wait_ms = 10;
    loop {
        match act() {
            // Rust has no name for the second, `ERROR_SHARING_VIOLATION`.
            Err(e)
                if wait_ms <= 320
                    && (e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32)) =>
            {
                std::thread::sleep(Duration::from_millis(wait_ms));
                wait_ms *= 2;
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Page;

    fn store(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("claunch1ms-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Store::new(dir, || "2026-12-24".into())
    }

    #[test]
    fn a_change_is_kept_with_the_version_before() {
        let store = store("edit");
        assert_eq!(store.open(), Opened::Missing);
        store.edit(|c| c.pages = vec![Page::new("one")]).unwrap();
        let two = store.edit(|c| c.pages.push(Page::new("two"))).unwrap();
        assert_eq!(two.pages.len(), 2);
        assert_eq!(store.open(), Opened::Read(two));
        let before = read(&store.dir().join(PREVIOUS)).unwrap().unwrap();
        assert_eq!(before.pages.len(), 1);
        assert!(store.dir().join("backup/config-2026-12-24.toml").exists());
        fs::remove_dir_all(store.dir()).unwrap();
    }

    #[test]
    fn a_damaged_config_is_put_aside() {
        let store = store("damaged");
        store.edit(|c| c.pages = vec![Page::new("one")]).unwrap();
        store.edit(|c| c.pages.push(Page::new("two"))).unwrap();
        fs::write(store.file(), "[general]\nhide_delay_ms = \"soon\"\n").unwrap();
        let Opened::Damaged(last, why) = store.open() else { panic!("read") };
        assert_eq!(last.pages.len(), 1);
        assert!(why.starts_with("line 2"), "{why}");
        store.edit(|c| c.general.hide_on_leave = false).unwrap();
        assert!(fs::read_to_string(store.dir().join(DAMAGED)).unwrap().contains("soon"));
        assert!(matches!(store.open(), Opened::Read(_)));
        fs::remove_dir_all(store.dir()).unwrap();
    }

    #[test]
    fn two_at_once_do_not_undo_each_other() {
        let store = store("both");
        std::thread::scope(|s| {
            for n in 0..4 {
                let store = &store;
                s.spawn(move || {
                    for i in 0..5 {
                        store.edit(|c| c.pages.push(Page::new(format!("{n}-{i}")))).unwrap();
                    }
                });
            }
        });
        let Opened::Read(config) = store.open() else { panic!("not read") };
        assert_eq!(config.pages.iter().filter(|p| p.name.contains('-')).count(), 20);
        fs::remove_dir_all(store.dir()).unwrap();
    }
}
