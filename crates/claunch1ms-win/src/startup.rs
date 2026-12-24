//! Start with Windows through the per-user `Run` key (no admin rights needed).

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

use crate::wide::Wide;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "claunch1ms";

/// The command line registered for autostart, if any.
fn registered() -> Option<String> {
    let key = Wide::new(RUN_KEY);
    let value = Wide::new(VALUE);
    let mut buffer = vec![0u16; 1024];
    let mut bytes = u32::try_from(buffer.len() * 2).unwrap_or(0);
    // SAFETY: the buffer and its size in bytes describe valid writable memory.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.pcwstr(),
            value.pcwstr(),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = (bytes as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buffer[..len.min(buffer.len())]))
}

/// What the program is started with then: it stays in the background.
pub const FLAG: &str = "--startup";

fn command() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    format!("\"{}\" {FLAG}", exe.display())
}

/// Whether this program is started with Windows.
pub fn is_enabled() -> bool {
    registered().is_some_and(|registered| registered.eq_ignore_ascii_case(&command()))
}

/// Start this program with Windows from now on, or no longer.
pub fn set(enabled: bool) -> Result<(), String> {
    let (key, value) = (Wide::new(RUN_KEY), Wide::new(VALUE));
    let status = if enabled {
        let data: Vec<u16> = command().encode_utf16().chain(Some(0)).collect();
        let bytes = (data.len() * 2) as u32;
        // SAFETY: `data` is a text of that many bytes, its zero included.
        unsafe {
            let data = Some(data.as_ptr().cast());
            RegSetKeyValueW(HKEY_CURRENT_USER, key.pcwstr(), value.pcwstr(), REG_SZ.0, data, bytes)
        }
    } else {
        // SAFETY: a plain call with valid texts.
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.pcwstr(), value.pcwstr()) } {
            ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
            status => status,
        }
    };
    status.ok().map_err(|e| e.message())
}
