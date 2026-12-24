//! Privilege level: whether claunch1ms runs elevated, and starting a
//! program as a standard user from an elevated claunch1ms.
//!
//! A child process inherits the token of its parent, so an elevated
//! claunch1ms cannot simply drop rights for one program. Instead the request
//! is handed to Explorer, which runs as the standard user: the desktop's
//! `IShellDispatch2::ShellExecute` starts the program in Explorer's process
//! context. This needs Explorer to be running as the shell.

use std::mem::ManuallyDrop;
use std::sync::OnceLock;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance, IDispatch, IServiceProvider};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR, VT_I4, VariantClear};
use windows::Win32::UI::Shell::{
    IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, SID_STopLevelBrowser,
    SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
};
use windows::core::{BSTR, Interface};

/// True when this process runs with an elevated (administrator) token.
pub fn is_elevated() -> bool {
    static ELEVATED: OnceLock<bool> = OnceLock::new();
    *ELEVATED.get_or_init(|| {
        // SAFETY: the token handle is closed before returning; the output
        // buffer is a TOKEN_ELEVATION of the size passed.
        unsafe {
            let mut token = HANDLE::default();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
                return false;
            }
            let mut elevation = TOKEN_ELEVATION::default();
            let mut len = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
                u32::try_from(std::mem::size_of::<TOKEN_ELEVATION>()).unwrap_or(0),
                &mut len,
            )
            .is_ok();
            let _ = windows::Win32::Foundation::CloseHandle(token);
            ok && elevation.TokenIsElevated != 0
        }
    })
}

/// Start `file` through Explorer, so it runs as the standard user even when
/// claunch1ms is elevated. Must run on a thread with COM initialized.
pub fn shell_execute_unelevated(file: &str, args: &str, dir: &str, show: i32) -> Result<(), String> {
    let shell = desktop_shell().map_err(|e| format!("{} (Explorer)", e.message()))?;
    let mut vargs = bstr_variant(args);
    let mut vdir = bstr_variant(dir);
    let mut verb = bstr_variant("");
    let mut vshow = i4_variant(show);
    // SAFETY: the variants own their BSTRs and are cleared afterwards.
    let result = unsafe { shell.ShellExecute(&BSTR::from(file), &vargs, &vdir, &verb, &vshow) };
    for variant in [&mut vargs, &mut vdir, &mut verb, &mut vshow] {
        // SAFETY: each variant was initialized by the helpers below.
        let _ = unsafe { VariantClear(variant) };
    }
    result.map_err(|e| format!("{} ({file})", e.message()))
}

/// `IShellDispatch2` of the desktop window that Explorer hosts.
fn desktop_shell() -> windows::core::Result<IShellDispatch2> {
    // SAFETY: COM calls on interfaces returned by COM; the variants are
    // plain integers.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        // CSIDL_DESKTOP (0) as the location.
        let location = i4_variant(0);
        let root = VARIANT::default();
        let mut hwnd = 0i32;
        let dispatch = windows.FindWindowSW(&location, &root, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
        let provider: IServiceProvider = dispatch.cast()?;
        let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
        let view = browser.QueryActiveShellView()?;
        let background: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
        let folder_view: IShellFolderViewDual = background.cast()?;
        folder_view.Application()?.cast()
    }
}

fn bstr_variant(text: &str) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: writes the type tag and its matching union member.
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_BSTR;
        inner.Anonymous.bstrVal = ManuallyDrop::new(BSTR::from(text));
    }
    variant
}

fn i4_variant(value: i32) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: writes the type tag and its matching union member.
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = value;
    }
    variant
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    #[test]
    #[ignore = "starts a hidden cmd.exe through Explorer"]
    fn starts_through_explorer() {
        // SAFETY: per-thread COM initialization for the test thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        println!("elevated: {}", is_elevated());
        shell_execute_unelevated("cmd.exe", "/c exit", "", 0).unwrap();
    }
}
