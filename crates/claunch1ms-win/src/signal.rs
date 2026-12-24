//! A flag one thread raises and another sleeps on.

use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};

/// An auto-reset event: waiting for it lowers it again.
pub struct Signal(HANDLE);

// SAFETY: an event handle may be used from any thread.
unsafe impl Send for Signal {}
// SAFETY: as above; the kernel serializes the calls.
unsafe impl Sync for Signal {}

impl Signal {
    pub fn new() -> windows::core::Result<Signal> {
        // SAFETY: an unnamed event, closed on drop.
        unsafe { CreateEventW(None, false, false, None) }.map(Signal)
    }

    pub fn raise(&self) {
        // SAFETY: our own event, open as long as `self`.
        let _ = unsafe { SetEvent(self.0) };
    }

    /// Wait until it is raised, or for so long.
    pub fn wait(&self, timeout: Option<Duration>) {
        // SAFETY: as in `raise`.
        unsafe { WaitForSingleObject(self.0, millis(timeout)) };
    }

    pub(crate) fn handle(&self) -> HANDLE {
        self.0
    }
}

impl Drop for Signal {
    fn drop(&mut self) {
        // SAFETY: our own event, not used after this.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// A timeout as Windows takes it, rounded up so a wait never ends early.
pub(crate) fn millis(timeout: Option<Duration>) -> u32 {
    let whole = |t: Duration| t.as_nanos().div_ceil(1_000_000).min(u128::from(INFINITE - 1)) as u32;
    timeout.map_or(INFINITE, whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeouts_round_up() {
        assert_eq!(millis(None), INFINITE);
        assert_eq!(millis(Some(Duration::ZERO)), 0);
        assert_eq!(millis(Some(Duration::from_micros(1))), 1);
        assert_eq!(millis(Some(Duration::MAX)), INFINITE - 1);
    }
}
