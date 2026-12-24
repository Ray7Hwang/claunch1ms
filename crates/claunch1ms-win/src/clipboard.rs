//! Text on the clipboard.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;

pub fn text() -> Option<String> {
    // SAFETY: the clipboard is closed again; the memory stays its own.
    unsafe {
        OpenClipboard(None).ok()?;
        let text =
            GetClipboardData(CF_UNICODETEXT.0.into()).ok().and_then(|handle| read_text(HGLOBAL(handle.0)));
        let _ = CloseClipboard();
        text
    }
}

pub fn set_text(text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    // SAFETY: fills a block of the size of `units`, which belongs to the
    // clipboard once it took it, and is freed here if not.
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let set = EmptyClipboard().is_ok()
            && GlobalAlloc(GMEM_MOVEABLE, units.len() * 2).is_ok_and(|block| {
                let to = GlobalLock(block).cast::<u16>();
                if !to.is_null() {
                    to.copy_from_nonoverlapping(units.as_ptr(), units.len());
                    let _ = GlobalUnlock(block);
                }
                let taken =
                    !to.is_null() && SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(block.0))).is_ok();
                if !taken {
                    let _ = GlobalFree(Some(block));
                }
                taken
            });
        let _ = CloseClipboard();
        set
    }
}

/// A block of UTF-16 text, up to its zero.
///
/// # Safety
/// `block` is a block of memory from another program, or invalid.
pub(crate) unsafe fn read_text(block: HGLOBAL) -> Option<String> {
    // SAFETY: reads no further than the block is long.
    unsafe {
        let from = GlobalLock(block).cast::<u16>();
        if from.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(from, GlobalSize(block) / 2);
        let len = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..len]);
        let _ = GlobalUnlock(block);
        Some(text)
    }
}
