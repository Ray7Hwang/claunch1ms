//! Keeping the background program alive.
//!
//! A launcher that vanishes is worse than none: the hand presses the key and
//! nothing happens. So the program that is started is only this guard: it
//! starts the background program, sleeps, and starts it again should it
//! crash, be killed or hang. It is too simple to fail, and costs about a
//! megabyte.

use std::process::Child;
use std::time::{Duration, Instant};

use claunch1ms_core::i18n::Language;
use claunch1ms_win::{journal, main_window, process};

use crate::{QUITTING, files};

/// How often the background program is asked whether it still answers.
const ASK_EVERY: Duration = Duration::from_secs(60);
/// And how soon again when it did not.
const ASK_AGAIN: Duration = Duration::from_secs(5);
/// So many times without an answer in a row, and it is started again.
const SILENT: u32 = 3;
/// It ran this long: what went wrong before is forgotten.
const STABLE: Duration = Duration::from_secs(120);
/// So many failures in a row, and something is wrong that starting again
/// does not cure.
const GIVE_UP: u32 = 5;

/// The name it holds while it runs.
pub const NAME: &str = "claunch1ms guard";

/// With `show` the launcher is shown at once.
pub fn run(mut show: bool) {
    let Some(_claim) = process::Claim::take(NAME) else { return };
    journal::open(&files::dir());
    let mut failures = 0;
    loop {
        let started = Instant::now();
        let ended = match process::spawn_self(if show { &["--daemon", "--show"] } else { &["--daemon"] }) {
            Ok(mut child) => {
                process::trim_memory();
                watch(&mut child)
            }
            Err(e) => format!("could not be started: {e}"),
        };
        // Only the first time: later it would come out of nowhere.
        show = false;
        if ended.is_empty() || process::is_shutting_down() {
            return;
        }
        failures = if started.elapsed() > STABLE { 1 } else { failures + 1 };
        if failures > GIVE_UP {
            journal::note(&format!("the background program {ended}; giving up"));
            process::message(Language::from_locale(&process::locale()).texts().keeps_crashing, false);
            return;
        }
        let wait = Duration::from_secs(1 << (failures - 1));
        journal::note(&format!("the background program {ended}; starting it again in {} s", wait.as_secs()));
        if told_to_quit(wait) {
            return;
        }
    }
}

/// Wait so long. `true` if meanwhile the program was told to quit, which the
/// background program, not running, cannot hear.
fn told_to_quit(wait: Duration) -> bool {
    let start = Instant::now();
    loop {
        if process::is_claimed(QUITTING) {
            return true;
        }
        let left = wait.saturating_sub(start.elapsed());
        if left.is_zero() {
            return false;
        }
        std::thread::sleep(left.min(Duration::from_millis(250)));
    }
}

/// Wait for the background program to end, and say how it went wrong;
/// nothing if it was told to quit.
fn watch(child: &mut Child) -> String {
    let mut silent = 0;
    while !process::wait(child, if silent == 0 { ASK_EVERY } else { ASK_AGAIN }) {
        silent = if main_window::is_hung() { silent + 1 } else { 0 };
        if silent >= SILENT {
            let _ = child.kill();
            let _ = child.wait();
            return "stopped answering".into();
        }
    }
    match child.wait().ok().and_then(|status| status.code()) {
        Some(0) => String::new(),
        Some(code) => format!("ended unexpectedly (code {:#x})", code as u32),
        None => "ended unexpectedly".into(),
    }
}
