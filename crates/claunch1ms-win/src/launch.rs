//! Opening an item, in a process of its own (`--open`).
//!
//! The shell takes its time (a network path, the question for administrator
//! rights) and loads its extensions into whoever asks it, which stay there.
//! So a helper asks, and is gone right after: the background program, which
//! runs for weeks, stays as small and steady as on its first day. The helper
//! also starts from the environment variables as they are now, not as they
//! were when the background program was started.

use std::path::Path;

use claunch1ms_core::i18n::Texts;
use claunch1ms_core::model::{Item, Kind, Show};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE};
use windows::Win32::Security::{TOKEN_DUPLICATE, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::SearchPathW;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWMAXIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNORMAL};
use windows::core::PCWSTR;

use crate::clipboard;
use crate::elevation::{is_elevated, shell_execute_unelevated};
use crate::running;
use crate::wide::{Wide, expand_env};

/// How to open an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    /// As its settings say.
    Plain,
    Admin,
    /// Show it in its folder.
    Location,
    /// Give it these files.
    With(Vec<String>),
}

/// Open an item and wait until Windows has taken it on. Relative paths start
/// at `base`.
pub fn open(item: &Item, how: &How, base: &Path, texts: &Texts) -> Result<(), String> {
    refresh_environment();
    // SAFETY: for this thread, which ends with the process.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let target = shell_target(item.kind, &item.target, base);
    if target.is_empty() {
        return Err(texts.no_target.into());
    }
    if *how == How::Location {
        let path = target.trim_end_matches('\\');
        // The root of a drive keeps its backslash.
        let path = if path.ends_with(':') { format!("{path}\\") } else { path.to_string() };
        return execute(None, "explorer.exe", &format!("/select,\"{path}\""), "", SW_SHOWNORMAL.0);
    }
    if item.switch_to
        && item.kind == Kind::Program
        && *how == How::Plain
        && let Some(window) = running::find_window(&target)
    {
        running::activate(window);
        return Ok(());
    }

    let mut args = expand_env(&item.args);
    if args.contains("<clipboard>") {
        let text = clipboard::text().unwrap_or_default();
        let text = if item.kind == Kind::Url { percent_encode(text.trim()) } else { text };
        args = args.replace("<clipboard>", &text);
    }
    if let How::With(files) = how {
        for file in files {
            args = format!("{args} \"{file}\"").trim_start().to_string();
        }
    }
    // An address takes them at its end: `https://example.com/?q=` and
    // `<clipboard>`.
    let (file, args) = if item.kind == Kind::Url { (target + &args, String::new()) } else { (target, args) };

    let mut dir = resolve_path(&item.work_dir, base);
    if dir.is_empty() && matches!(item.kind, Kind::Program | Kind::Document) {
        dir = Path::new(&file).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    }
    let show = match item.show {
        Show::Normal => SW_SHOWNORMAL.0,
        Show::Maximized => SW_SHOWMAXIMIZED.0,
        Show::Minimized => SW_SHOWMINNOACTIVE.0,
    };
    let admin = (item.admin || *how == How::Admin) && matches!(item.kind, Kind::Program | Kind::Document);
    match (admin, is_elevated()) {
        (true, false) => execute(Some("runas"), &file, &args, &dir, show),
        // What this program has, what it starts gets too: hand it to the
        // desktop, which has ordinary rights.
        (false, true) => shell_execute_unelevated(&file, &args, &dir, show)
            .or_else(|_| execute(None, &file, &args, &dir, show)),
        _ => execute(None, &file, &args, &dir, show),
    }
}

/// Take over the variables a program started from the desktop would get now.
fn refresh_environment() {
    // SAFETY: the block is a list of texts that ends with an empty one; it
    // is destroyed after it was read. No other thread runs yet.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE, &mut token).is_err() {
            return;
        }
        let mut block = std::ptr::null_mut();
        if CreateEnvironmentBlock(&mut block, Some(token), false).is_ok() {
            let mut at = block.cast::<u16>().cast_const();
            while *at != 0 {
                let line = PCWSTR(at);
                at = at.add(line.len() + 1);
                let line = String::from_utf16_lossy(line.as_wide());
                // `=C:=C:\…` are not variables.
                if let Some((name, value)) = line.split_once('=').filter(|(name, _)| !name.is_empty()) {
                    std::env::set_var(name, value);
                }
            }
            let _ = DestroyEnvironmentBlock(block);
        }
        let _ = CloseHandle(token);
    }
}

/// A path as it is in the config: variables filled in, from `base` on if it
/// is relative.
pub fn resolve_path(text: &str, base: &Path) -> String {
    let text = expand_env(text.trim().trim_matches('"'));
    let is_path = text.contains(['\\', '/']) && !text.starts_with("::") && !text.starts_with("shell:");
    if is_path && Path::new(&text).is_relative() && !text.contains("://") {
        return base.join(text).to_string_lossy().into_owned();
    }
    text
}

/// What the shell calls the target of an item.
pub fn shell_target(kind: Kind, target: &str, base: &Path) -> String {
    let target = target.trim();
    match kind {
        _ if target.is_empty() => String::new(),
        Kind::App => format!("shell:AppsFolder\\{target}"),
        Kind::Url if target.to_ascii_lowercase().starts_with("www.") => format!("https://{target}"),
        Kind::Url => target.to_string(),
        _ => resolve_path(target, base),
    }
}

fn execute(verb: Option<&str>, file: &str, args: &str, dir: &str, show: i32) -> Result<(), String> {
    let (verb, file_w, args_w, dir_w) =
        (verb.map(Wide::new), Wide::new(file), Wide::new(args), Wide::new(dir));
    let given = |text: &str, wide: &Wide| if text.is_empty() { PCWSTR::null() } else { wide.pcwstr() };
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.as_ref().map_or(PCWSTR::null(), Wide::pcwstr),
        lpFile: file_w.pcwstr(),
        lpParameters: given(args, &args_w),
        lpDirectory: given(dir, &dir_w),
        nShow: show,
        ..Default::default()
    };
    // SAFETY: every text outlives the call.
    match unsafe { ShellExecuteExW(&mut info) } {
        // "No" to the question for administrator rights is an answer.
        Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => Err(format!("{}\n{file}", e.message().trim())),
        _ => Ok(()),
    }
}

/// Text for use inside an address: all but the plain characters as `%XX`.
fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// Where a program given by its name alone is.
pub(crate) fn search_path(name: &str) -> Option<String> {
    let file = Wide::new(name);
    let mut buffer = [0u16; 1024];
    // SAFETY: the buffer carries its length.
    let len = unsafe { SearchPathW(PCWSTR::null(), file.pcwstr(), PCWSTR::null(), Some(&mut buffer), None) };
    let len = usize::try_from(len).ok().filter(|&len| len > 0 && len < buffer.len())?;
    Some(String::from_utf16_lossy(&buffer[..len]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        let base = Path::new("D:\\claunch1ms");
        let target = |kind, text| shell_target(kind, text, base);
        assert_eq!(target(Kind::App, "App!Id"), "shell:AppsFolder\\App!Id");
        assert_eq!(target(Kind::Url, "www.rust-lang.org"), "https://www.rust-lang.org");
        assert_eq!(target(Kind::Program, "tools\\x.exe"), "D:\\claunch1ms\\tools\\x.exe");
        assert_eq!(target(Kind::Program, "notepad.exe"), "notepad.exe");
        assert_eq!(target(Kind::Program, " "), "");
        let windir = std::env::var("windir").unwrap();
        assert_eq!(target(Kind::Program, "\"%windir%\\x.exe\""), format!("{windir}\\x.exe"));
    }

    #[test]
    fn text_in_addresses_is_encoded() {
        assert_eq!(percent_encode("a&b c~"), "a%26b%20c~");
        assert_eq!(percent_encode("拼音"), "%E6%8B%BC%E9%9F%B3");
    }
}
