//! What is dragged into the launcher, or pasted: files, folders, shortcuts,
//! apps from the Start menu, web addresses.

use std::cell::Cell;
use std::path::Path;

use claunch1ms_core::model::{Item, Kind, Show, name_of};
use windows::Win32::Foundation::{HGLOBAL, HWND, POINTL};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, DVASPECT_CONTENT, FORMATETC, IDataObject,
    IPersistFile, STGM_READ, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget,
    IDropTarget_Impl, OleGetClipboard, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    CFSTR_FILEDESCRIPTORW, CFSTR_INETURLW, FILEGROUPDESCRIPTORW, IShellItem, IShellItemArray, IShellLinkW,
    SHCreateShellItemArrayFromDataObject, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH,
    SIGDN_NORMALDISPLAY, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWMAXIMIZED, SW_SHOWMINNOACTIVE};
use windows::core::{HSTRING, Interface, PCWSTR, Ref, Result, implement};

use crate::main_window::{self, Notice};
use crate::popup::{Popup, to_client};
use crate::wide::expand_env;

/// Something found, as the item it would make, not placed yet.
pub type Found = Item;

/// Hear of what is dragged over the launcher.
pub fn accept(popup: &Popup) -> Result<()> {
    let target: IDropTarget = Target { hwnd: popup.handle(), welcome: Cell::new(false) }.into();
    // SAFETY: a window of this thread, which has a message loop.
    unsafe {
        OleInitialize(None)?;
        let _ = RevokeDragDrop(popup.handle());
        RegisterDragDrop(popup.handle(), &target)
    }
}

/// What can be pasted.
pub fn from_clipboard() -> Vec<Found> {
    // SAFETY: a plain call; the object is released on drop.
    unsafe { OleGetClipboard() }.map(|data| find(&data)).unwrap_or_default()
}

#[implement(IDropTarget)]
struct Target {
    hwnd: HWND,
    /// What is being dragged can be made an item.
    welcome: Cell<bool>,
}

impl Target {
    /// Tell where it is, and the source what would become of it: a link, if
    /// it allows that; never moved, as then it would be deleted there.
    fn over(&self, at: &POINTL, effect: *mut DROPEFFECT) {
        // SAFETY: points at the effects the source allows, for our answer.
        let effect = unsafe { &mut *effect };
        let allowed =
            [DROPEFFECT_LINK, DROPEFFECT_COPY].into_iter().find(|&e| *effect & e != DROPEFFECT_NONE);
        *effect = allowed.filter(|_| self.welcome.get()).unwrap_or(DROPEFFECT_NONE);
        if *effect != DROPEFFECT_NONE {
            main_window::send(Notice::Dragged(Some(to_client(self.hwnd, at.x, at.y))));
        }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.welcome.set(data.as_ref().is_some_and(is_welcome));
        self.over(at, effect);
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.over(at, effect);
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        main_window::send(Notice::Dragged(None));
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.over(at, effect);
        let found = data.as_ref().map(find).unwrap_or_default();
        main_window::send(Notice::Dragged(None));
        main_window::send(Notice::Dropped(to_client(self.hwnd, at.x, at.y), found));
        Ok(())
    }
}

fn format(name: PCWSTR) -> u16 {
    // SAFETY: a constant string.
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

fn wanted(format: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: format,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn is_welcome(data: &IDataObject) -> bool {
    let formats = [format(windows::core::w!("Shell IDList Array")), format(CFSTR_INETURLW), CF_UNICODETEXT.0];
    // SAFETY: a question about a structure made here.
    formats.iter().any(|&format| unsafe { data.QueryGetData(&wanted(format)) }.is_ok())
}

/// Read a block of memory of the given format.
fn block<T>(data: &IDataObject, format: u16, read: impl FnOnce(HGLOBAL) -> Option<T>) -> Option<T> {
    // SAFETY: what is got is released after it was read; the format asked
    // for makes it a block.
    unsafe {
        let mut medium = data.GetData(&wanted(format)).ok()?;
        let got = read(medium.u.hGlobal);
        ReleaseStgMedium(&mut medium);
        got
    }
}

fn find(data: &IDataObject) -> Vec<Found> {
    // SAFETY: the block is of text.
    let text = |format| block(data, format, |block| unsafe { crate::clipboard::read_text(block) });
    // A link from a browser also comes as a file to be made: it is the
    // address that is wanted.
    if let Some(url) = text(format(CFSTR_INETURLW)).filter(|url| Kind::guess(url, false) == Kind::Url) {
        let mut item = Item::from_target(&url, false);
        let title = block(data, format(CFSTR_FILEDESCRIPTORW), first_file_name);
        if let Some(title) =
            title.as_deref().and_then(|name| name.strip_suffix(".url")).filter(|t| !t.is_empty())
        {
            item.name = title.to_string();
        }
        return vec![item];
    }
    let items = shell_items(data);
    if !items.is_empty() {
        return items;
    }
    let text = text(CF_UNICODETEXT.0).unwrap_or_default();
    text.lines().take(100).filter_map(from_text).collect()
}

fn first_file_name(block: HGLOBAL) -> Option<String> {
    // SAFETY: read only if the block is large enough for the structure.
    unsafe {
        if GlobalSize(block) < size_of::<FILEGROUPDESCRIPTORW>() {
            return None;
        }
        let group = GlobalLock(block).cast::<FILEGROUPDESCRIPTORW>();
        if group.is_null() {
            return None;
        }
        let name = (&raw const (*group).fgd[0].cFileName).read_unaligned();
        let _ = GlobalUnlock(block);
        let len = name.iter().position(|&unit| unit == 0).unwrap_or(name.len());
        Some(String::from_utf16_lossy(&name[..len]))
    }
}

/// A path that is there, or a web address.
fn from_text(line: &str) -> Option<Found> {
    let line = line.trim().trim_matches('"');
    if line.is_empty() || line.len() > 2000 {
        return None;
    }
    let lower = line.to_ascii_lowercase();
    if ["https://", "http://", "www."].iter().any(|start| lower.starts_with(start)) && !line.contains(' ') {
        return Some(Item::from_target(line, false));
    }
    let path = expand_env(line);
    let path = Path::new(&path);
    path.is_absolute()
        .then(|| std::fs::metadata(path).ok())
        .flatten()
        .map(|meta| from_path(line, meta.is_dir()))
}

fn shell_items(data: &IDataObject) -> Vec<Found> {
    // SAFETY: COM calls on objects just got.
    unsafe {
        let Ok(items) = SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data) else {
            return Vec::new();
        };
        let count = items.GetCount().unwrap_or(0).min(500);
        (0..count).filter_map(|i| from_shell_item(&items.GetItemAt(i).ok()?)).collect()
    }
}

fn from_shell_item(item: &IShellItem) -> Option<Found> {
    if let Some(path) = name(item, SIGDN_FILESYSPATH) {
        return Some(from_path(&path, Path::new(&path).is_dir()));
    }
    // An app, or a place such as the recycle bin.
    let title = name(item, SIGDN_NORMALDISPLAY)?;
    let parsing = name(item, SIGDN_DESKTOPABSOLUTEPARSING)?;
    const APPS: &str = "::{4234D49B-0245-4DF3-B780-3893943456E1}\\";
    let app = parsing.get(..APPS.len()).filter(|start| start.eq_ignore_ascii_case(APPS));
    Some(match app {
        Some(_) => Item::new(title, Kind::App, &parsing[APPS.len()..]),
        None => Item::new(title, Kind::Shell, parsing),
    })
}

fn name(item: &IShellItem, form: SIGDN) -> Option<String> {
    // SAFETY: the text is freed once copied.
    unsafe {
        let text = item.GetDisplayName(form).ok()?;
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        copy
    }
}

/// An item for a file. A shortcut is replaced with what it points to: it may
/// be deleted from the desktop afterwards.
pub fn from_path(path: &str, is_dir: bool) -> Found {
    let lower = path.to_ascii_lowercase();
    let followed = if is_dir {
        None
    } else if lower.ends_with(".lnk") {
        from_shortcut(path)
    } else if lower.ends_with(".url") {
        from_url_file(path)
    } else {
        None
    };
    followed.unwrap_or_else(|| Item::from_target(path, is_dir))
}

fn from_url_file(path: &str) -> Option<Found> {
    let text = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&text);
    let url = text.lines().find_map(|line| line.trim().strip_prefix("URL="))?;
    Some(Item::new(name_of(path, false), Kind::Url, url))
}

fn from_shortcut(path: &str) -> Option<Found> {
    // SAFETY: COM calls on an object made here; the buffers carry their
    // lengths.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let read = |buffer: &[u16]| {
            let len = buffer.iter().position(|&unit| unit == 0).unwrap_or(0);
            String::from_utf16_lossy(&buffer[..len])
        };
        // As it is written, with its `%NAME%`s.
        const RAW: u32 = 4;
        let mut buffer = vec![0u16; 1024];
        link.GetPath(&mut buffer, std::ptr::null_mut(), RAW).ok()?;
        let target = read(&buffer);
        let there = std::fs::metadata(expand_env(&target)).ok();
        // Without a path it points to an app or a place, or has Windows
        // Installer look first: then the shortcut itself is what works.
        let is_dir = there?.is_dir();
        let mut item = Item::from_target(&target, is_dir);
        item.name = name_of(path, false);
        if item.kind == Kind::Folder {
            return Some(item);
        }
        buffer.resize(32768, 0);
        buffer.fill(0);
        link.GetArguments(&mut buffer).ok()?;
        item.args = read(&buffer);
        buffer.fill(0);
        link.GetWorkingDirectory(&mut buffer).ok()?;
        item.work_dir = read(&buffer);
        if Path::new(&item.work_dir) == Path::new(&target).parent().unwrap_or(Path::new("")) {
            item.work_dir.clear();
        }
        buffer.fill(0);
        let mut index = 0;
        if link.GetIconLocation(&mut buffer, &mut index).is_ok() {
            let icon = read(&buffer);
            if !icon.is_empty() && !(icon.eq_ignore_ascii_case(&target) && index == 0) {
                item.icon = if index == 0 { icon } else { format!("{icon},{index}") };
            }
        }
        item.show = match link.GetShowCmd() {
            Ok(SW_SHOWMAXIMIZED) => Show::Maximized,
            Ok(SW_SHOWMINNOACTIVE) => Show::Minimized,
            _ => Show::Normal,
        };
        Some(item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_makes_items() {
        let windir = std::env::var("windir").unwrap();
        assert_eq!(from_text(&windir).unwrap().kind, Kind::Folder);
        assert_eq!(from_text(&format!("\"{windir}\\notepad.exe\"")).unwrap().name, "notepad");
        assert_eq!(from_text(" https://example.com/a ").unwrap().target, "https://example.com/a");
        for nothing in ["", "hello", "C:\\not there", "http://a b"] {
            assert_eq!(from_text(nothing), None, "{nothing}");
        }
    }
}
