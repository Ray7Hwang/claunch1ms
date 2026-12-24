//! The journal: `claunch1ms.log` beside the config.
//!
//! The background program has no console, so what it has to say about itself
//! goes here: starts and stops, a hook that had to be put back, a config
//! that would not load, a program that could not be started, a panic. A few
//! lines a day, read afterwards to learn what went wrong.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::Win32::System::SystemInformation::GetLocalTime;

/// Past this size the journal is set aside as `claunch1ms.old.log`.
const MAX_BYTES: u64 = 256 << 10;

static PATH: OnceLock<PathBuf> = OnceLock::new();

/// Keep the journal in `dir`, panics included. Until then nothing is written.
pub fn open(dir: &Path) {
    let _ = PATH.set(dir.join("claunch1ms.log"));
    std::panic::set_hook(Box::new(|info| note(&format!("panic: {info}"))));
}

/// Add a line. Never fails: a journal that cannot be written must not take
/// the program down with it.
pub fn note(text: &str) {
    if let Some(path) = PATH.get() {
        let _ = append(path, &format!("{}  {}\n", local_time(), text.replace(['\r', '\n'], " ")));
    }
}

fn append(path: &Path, line: &str) -> io::Result<()> {
    if fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        fs::rename(path, path.with_file_name("claunch1ms.old.log"))?;
    }
    // One write, so lines of two processes do not mix.
    OpenOptions::new().create(true).append(true).open(path)?.write_all(line.as_bytes())
}

/// Today, e.g. `2026-11-09`.
pub fn today() -> String {
    local_time()[..10].to_string()
}

/// The time on the clock, e.g. `2026-11-09 17:50:12`.
pub fn local_time() -> String {
    // SAFETY: no preconditions.
    let t = unsafe { GetLocalTime() };
    format!("{}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
