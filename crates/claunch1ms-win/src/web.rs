//! Asking GitHub for the newest version. Only ever done when the user
//! presses the button.

use std::ffi::c_void;

use claunch1ms_core::release;
use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_HEADER_NOT_FOUND, INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_QUERY_LOCATION,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::Win32::System::Diagnostics::Debug::{
    FORMAT_MESSAGE_FROM_HMODULE, FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS, FormatMessageW,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::core::{Error, HSTRING, PCWSTR, PWSTR, Result, w};

/// A WinHTTP handle, closed on drop.
struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Result<Handle> {
        if raw.is_null() { Err(Error::from_thread()) } else { Ok(Handle(raw)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: our own handle.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// The newest published version, e.g. `1.2.0`, or none while nothing has
/// been published. Asks for the headers of the "latest release" page, which
/// point at the release by its name; nothing about this computer is sent.
pub fn latest_version() -> std::result::Result<Option<String>, String> {
    let address = match latest_release_address() {
        // GitHub answered, but with nowhere to go.
        Err(e) if e.code() == WIN32_ERROR(ERROR_WINHTTP_HEADER_NOT_FOUND).to_hresult() => String::new(),
        answer => answer.map_err(|e| message(&e))?,
    };
    Ok(release::version_in(&address).map(str::to_string))
}

/// What went wrong, in the user's language. The errors of WinHTTP are only
/// described in its own library.
fn message(e: &Error) -> String {
    let mut buf = [0u16; 512];
    // SAFETY: the library is loaded, as we call it, and `buf` takes the text,
    // which needs no arguments.
    let len = unsafe {
        FormatMessageW(
            FORMAT_MESSAGE_FROM_HMODULE | FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
            GetModuleHandleW(w!("winhttp.dll")).ok().map(|module| module.0.cast_const()),
            e.code().0 as u32 & 0xFFFF,
            0,
            PWSTR(buf.as_mut_ptr()),
            buf.len() as u32,
            None,
        )
    };
    match String::from_utf16_lossy(&buf[..len as usize]).trim() {
        "" => format!("{:#x}", e.code().0),
        text => text.to_string(),
    }
}

fn latest_release_address() -> Result<String> {
    let page = release::PAGE.trim_start_matches("https://");
    let (host, path) = page.split_once('/').unwrap_or((page, ""));
    // SAFETY: each handle is checked before it is used and closed after the
    // last use; the strings and buffers outlive the calls.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("claunch1ms"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 8000, 8000, 8000, 8000)?;
        let connection =
            Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("HEAD"),
            &HSTRING::from(format!("/{path}")),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        // The address it redirects to is the answer.
        let no_redirects = WINHTTP_DISABLE_REDIRECTS.to_ne_bytes();
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&no_redirects))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let mut buf = [0u16; 1024];
        let mut size = size_of_val(&buf) as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            Some(buf.as_mut_ptr().cast()),
            &mut size,
            std::ptr::null_mut(),
        )?;
        Ok(String::from_utf16_lossy(&buf[..size as usize / 2]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_put_into_words() {
        // SAFETY: opens a session that is closed at once; it loads the library.
        let _session = Handle::new(unsafe {
            WinHttpOpen(w!("test"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0)
        });
        // "The server name could not be resolved", and "access denied".
        for code in [12007, 5] {
            let text = message(&WIN32_ERROR(code).to_hresult().into());
            assert!(!text.is_empty() && !text.starts_with("0x"), "{code}: {text}");
        }
    }
}
