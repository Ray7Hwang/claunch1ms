//! UTF-16 helpers for Win32 strings.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::core::PCWSTR;

/// A NUL-terminated UTF-16 copy of `text`, kept alive while its pointer is used.
pub(crate) struct Wide(Vec<u16>);

impl Wide {
    pub(crate) fn new(text: impl AsRef<OsStr>) -> Wide {
        Wide(text.as_ref().encode_wide().chain(std::iter::once(0)).collect())
    }

    pub(crate) fn pcwstr(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

/// Expand `%VAR%` references using the environment of this process.
pub fn expand_env(text: &str) -> String {
    if !text.contains('%') {
        return text.to_string();
    }
    let source = Wide::new(text);
    // SAFETY: `source` is NUL-terminated; the first call only measures.
    let needed = unsafe { ExpandEnvironmentStringsW(source.pcwstr(), None) };
    if needed == 0 {
        return text.to_string();
    }
    let mut buffer = vec![0u16; needed as usize];
    // SAFETY: `buffer` has the length the first call asked for.
    let written = unsafe { ExpandEnvironmentStringsW(source.pcwstr(), Some(&mut buffer)) };
    if written == 0 || written as usize > buffer.len() {
        return text.to_string();
    }
    String::from_utf16_lossy(&buffer[..written as usize - 1])
}

/// Read a class name or other fixed-size UTF-16 buffer into a `String`.
pub(crate) fn from_buffer(buffer: &[u16], len: i32) -> String {
    let len = usize::try_from(len).unwrap_or(0).min(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}
