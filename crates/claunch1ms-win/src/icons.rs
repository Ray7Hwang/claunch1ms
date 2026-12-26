//! Icons, fetched from the shell once and kept as small files of pixels.
//!
//! Fetching loads extensions of other programs, which take memory and may
//! crash: that is done by a helper (`--icons`), gone when it is done. The
//! background program only reads the files.

use std::path::{Path, PathBuf};
use std::{fs, io};

use claunch1ms_core::Config;
use claunch1ms_core::model::{Item, Kind};
use claunch1ms_core::store;
use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW,
    HBITMAP, ReleaseDC,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Shell::{
    ASSOCF_NONE, ASSOCSTR_EXECUTABLE, AssocQueryStringW, IShellItem, IShellItemImageFactory,
    SHCreateItemFromParsingName, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES,
    SHGetFileInfoW, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW,
};
use windows::core::{Interface, PWSTR, Result, w};

use crate::launch::{resolve_path, search_path, shell_target};
use crate::wide::Wide;

/// The folder of icons, beside the config.
pub const FOLDER: &str = "icons";
/// Files of another kind than this are fetched again.
const MAGIC: &[u8; 4] = b"CLI2";

/// A picture: red, green, blue and alpha of each pixel, the colours already
/// multiplied by the alpha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The size the icon under the pointer is drawn from, which is larger.
pub fn larger(size: u32) -> u32 {
    size * 3 / 2
}

/// The file an item's icon is kept in, at a size in pixels.
pub fn file(folder: &Path, item: &Item, size: u32) -> PathBuf {
    let key = format!("{:?}|{}|{}", item.kind, item.target.trim(), item.icon.trim()).to_lowercase();
    // FNV-1a: the same on every run.
    let hash = key
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    folder.join(format!("{hash:016x}-{size}"))
}

pub fn read(path: &Path) -> Option<Picture> {
    let bytes = fs::read(path).ok()?;
    let (head, pixels) = bytes.split_at_checked(8)?;
    let side = |at: usize| u32::from(u16::from_le_bytes([head[at], head[at + 1]]));
    let (width, height) = (side(4), side(6));
    let whole = &head[..4] == MAGIC && width > 0 && pixels.len() == (width * height * 4) as usize;
    whole.then(|| Picture { width, height, pixels: pixels.to_vec() })
}

fn write(path: &Path, picture: &Picture) -> io::Result<()> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend((picture.width as u16).to_le_bytes());
    bytes.extend((picture.height as u16).to_le_bytes());
    bytes.extend(&picture.pixels);
    store::write(path, &bytes)
}

/// Fetch the icons that are missing, and clear away those of items that are
/// gone. For a process of its own: should an extension crash it, the item it
/// was at is passed over the next time.
pub fn fetch(config: &Config, folder: &Path, size: u32, base: &Path) {
    // SAFETY: for this thread, which ends with the process.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let _ = fs::create_dir_all(folder);
    let mut wanted = Vec::new();
    for (_, _, item) in config.items() {
        let path = file(folder, item, size);
        let trying = path.with_extension("try");
        if read(&path).is_none() && !trying.exists() {
            let _ = fs::write(&trying, "");
            if let Ok(picture) = render(item, size, base) {
                let _ = write(&path, &picture);
            }
            let _ = fs::remove_file(&trying);
        }
        wanted.extend([path, trying]);
    }
    // Other sizes stay, for the other screens.
    let hashes: Vec<String> = wanted.iter().map(|path| hash_of(path)).collect();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if !hashes.contains(&hash_of(&entry.path())) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn hash_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.split('-').next().unwrap_or_default().to_string()
}

/// The icon of an item, at a size in pixels. COM must be ready on this
/// thread.
pub fn render(item: &Item, size: u32, base: &Path) -> Result<Picture> {
    let size = size.clamp(16, 256);
    if !item.icon.trim().is_empty()
        && let Ok(picture) = from_file(&item.icon, base, size)
    {
        return Ok(picture);
    }
    let target = match item.kind {
        Kind::Url if is_web(&item.target) => default_browser().unwrap_or_default(),
        Kind::Program if !item.target.contains(['\\', '/']) => {
            search_path(&item.target).unwrap_or_else(|| item.target.clone())
        }
        kind => shell_target(kind, &item.target, base),
    };
    from_shell(&target, size).or_else(|_| {
        // It is not there: what others of its kind look like.
        let like = match item.kind {
            Kind::Folder => "folder",
            Kind::Program => ".exe",
            Kind::Url => ".url",
            _ => target.rfind('.').map_or(".txt", |dot| &target[dot..]),
        };
        generic(like, item.kind == Kind::Folder)
    })
}

fn is_web(target: &str) -> bool {
    let lower = target.trim().to_ascii_lowercase();
    ["http://", "https://", "www."].iter().any(|start| lower.starts_with(start))
}

fn from_shell(name: &str, size: u32) -> Result<Picture> {
    let name = Wide::new(name);
    // SAFETY: COM calls on this thread; the bitmap is deleted once copied.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(name.pcwstr(), None)?;
        let factory: IShellItemImageFactory = item.cast()?;
        let edge = size as i32;
        let bitmap = factory.GetImage(SIZE { cx: edge, cy: edge }, SIIGBF_ICONONLY)?;
        let picture = copy_bitmap(bitmap);
        let _ = DeleteObject(bitmap.into());
        let mut picture = picture?;
        // Without any alpha it is meant to be opaque.
        if picture.pixels.iter().skip(3).step_by(4).all(|&a| a == 0) {
            picture.pixels.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        }
        // Some come with the colours multiplied by the alpha, some without:
        // only then can a colour be more than its alpha.
        if picture.pixels.as_chunks::<4>().0.iter().any(|&[r, g, b, a]| r.max(g).max(b) > a.saturating_add(1))
        {
            multiply(&mut picture);
        }
        Ok(picture)
    }
}

/// The icon of a kind of file, or of folders.
fn generic(name: &str, folder: bool) -> Result<Picture> {
    let name = Wide::new(name);
    let attributes = if folder { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    let mut info = SHFILEINFOW::default();
    // SAFETY: `info` is as large as said; the icon is destroyed.
    unsafe {
        SHGetFileInfoW(
            name.pcwstr(),
            attributes,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
        );
        copy_icon(info.hIcon)
    }
}

/// An icon given as `path` or `path,number`.
fn from_file(spec: &str, base: &Path, size: u32) -> Result<Picture> {
    let (path, index) = split_spec(spec);
    let mut file = [0u16; 260];
    for (slot, unit) in file[..259].iter_mut().zip(resolve_path(path, base).encode_utf16()) {
        *slot = unit;
    }
    let mut icons = [HICON::default()];
    // SAFETY: the name ends with a zero; one icon is written, and destroyed.
    unsafe {
        PrivateExtractIconsW(&file, index, size as i32, size as i32, Some(&mut icons), None, 0);
        copy_icon(icons[0])
    }
}

fn split_spec(spec: &str) -> (&str, i32) {
    let numbered =
        spec.trim().rsplit_once(',').and_then(|(path, n)| Some((path.trim(), n.trim().parse().ok()?)));
    numbered.unwrap_or((spec.trim(), 0))
}

fn default_browser() -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: the buffer goes with its length.
    unsafe {
        let to = Some(PWSTR(buffer.as_mut_ptr()));
        AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, w!("https"), w!("open"), to, &mut len)
            .ok()
            .ok()?;
    }
    Some(String::from_utf16_lossy(&buffer[..(len as usize).saturating_sub(1).min(buffer.len())]))
}

/// Copy an icon, and destroy it.
///
/// # Safety
/// `icon` is ours, or invalid.
unsafe fn copy_icon(icon: HICON) -> Result<Picture> {
    let mut info = ICONINFO::default();
    // SAFETY: the two bitmaps it makes are deleted here.
    unsafe {
        GetIconInfo(icon, &mut info)?;
        let picture = copy_bitmap(info.hbmColor);
        let mask = copy_bitmap(info.hbmMask);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        let _ = DestroyIcon(icon);
        let mut picture = picture?;
        let (pixels, _) = picture.pixels.as_chunks_mut::<4>();
        // An old icon has no alpha, but a mask that is black where it shows.
        if pixels.iter().all(|p| p[3] == 0)
            && let Ok(mask) = mask
        {
            for (pixel, mask) in pixels.iter_mut().zip(mask.pixels.as_chunks::<4>().0) {
                pixel[3] = if mask[0] == 0 { 255 } else { 0 };
            }
        }
        multiply(&mut picture);
        Ok(picture)
    }
}

/// Multiply the colours by the alpha.
fn multiply(picture: &mut Picture) {
    for [r, g, b, a] in picture.pixels.as_chunks_mut::<4>().0 {
        for c in [r, g, b] {
            *c = (u16::from(*c) * u16::from(*a) / 255) as u8;
        }
    }
}

/// # Safety
/// `bitmap` is a bitmap, or invalid.
unsafe fn copy_bitmap(bitmap: HBITMAP) -> Result<Picture> {
    // SAFETY: the structures are as large as said, and the pixels as many as
    // the header asks for.
    unsafe {
        let mut about = BITMAP::default();
        GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut about).cast()));
        let (width, height) = (about.bmWidth, about.bmHeight.abs());
        if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // The top row first.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let screen = GetDC(None::<HWND>);
        let to = Some(pixels.as_mut_ptr().cast());
        let lines = GetDIBits(screen, bitmap, 0, height as u32, to, &mut header, DIB_RGB_COLORS);
        ReleaseDC(None::<HWND>, screen);
        if lines == 0 {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Ok(Picture { width: width as u32, height: height as u32, pixels })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_fetched_and_kept() {
        let windir = std::env::var("windir").unwrap();
        let folder = std::env::temp_dir().join(format!("claunch1ms-icons-{}", std::process::id()));
        let mut config = Config::default();
        config.normalize();
        for (target, kind) in [
            (format!("{windir}\\notepad.exe"), Kind::Program),
            ("notepad.exe".into(), Kind::Program),
            ("shell:RecycleBinFolder".into(), Kind::Shell),
            (windir, Kind::Folder),
            ("C:\\not\\there.xlsx".into(), Kind::Document),
            ("https://example.com".into(), Kind::Url),
        ] {
            config.pages[0].place(Item::new("", kind, target), 8);
        }
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("0000-48"), "old").unwrap();
        fetch(&config, &folder, 48, Path::new("."));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), config.items().count());
        for (_, _, item) in config.items() {
            let picture = read(&file(&folder, item, 48)).unwrap_or_else(|| panic!("{}", item.target));
            assert!(picture.pixels.iter().skip(3).step_by(4).any(|&a| a > 0), "{} is empty", item.target);
        }
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn numbered_icons() {
        assert_eq!(split_spec("C:\\a, b.dll,-12"), ("C:\\a, b.dll", -12));
        assert_eq!(split_spec("C:\\a, b.dll"), ("C:\\a, b.dll", 0));
    }
}
