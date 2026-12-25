//! Importer for the configuration of CLaunch 4.x.
//!
//! CLaunch keeps its data in `CLaunch.ini` (items, pages, triggers) and
//! `Design.ini` (grid size, fonts), both UTF-16LE INI files. Section names
//! repeat: every `[PageNNN]` is followed by the `[BtnNNN]` sections of that
//! page, so the file is read in order rather than as a key/value map.
//!
//! What the type code of a button means was worked out from real files:
//!
//! | low 16 bits       | meaning                                        |
//! |-------------------|------------------------------------------------|
//! | `0x0001`          | program                                        |
//! | `0x0002`          | document or shortcut                           |
//! | `0x0003`          | folder                                         |
//! | `0x0007`          | UWP app (`File` is the AppUserModelID)         |
//! | `0x2000 \| CSIDL`  | special folder, e.g. `0x200A` Recycle Bin       |
//! | `0x4000..`        | CLaunch functions (not imported)               |
//!
//! Bit `0x0040_0000` marks "run as administrator".

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::hotkey::Hotkey;
use crate::model::{Config, Corner, Item, Kind, Page, Show, name_of};

/// Result of an import.
#[derive(Debug, Clone)]
pub struct Import {
    pub config: Config,
    /// Number of items taken over.
    pub imported: usize,
    /// The names of what has no equivalent here.
    pub skipped: Vec<String>,
}

/// Decode an INI file: UTF-16LE (with or without BOM) or UTF-8.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |data: &[u8]| {
        let units: Vec<u16> = data.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        utf16(rest)
    } else if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(rest).into_owned()
    } else if bytes.len() >= 2 && bytes[1] == 0 {
        utf16(bytes)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// The CLaunch data folder of the current user, if CLaunch is installed.
pub fn find_data_dir() -> Option<PathBuf> {
    let env = |key: &str| std::env::var_os(key).map(PathBuf::from);
    let user = std::env::var_os("USERNAME").unwrap_or_default();
    let candidates = [
        env("APPDATA").map(|d| d.join("CLaunch")),
        env("ProgramFiles").map(|d| d.join("CLaunch").join("Data").join(&user)),
        env("ProgramFiles(x86)").map(|d| d.join("CLaunch").join("Data").join(&user)),
        env("ProgramData").map(|d| d.join("CLaunch")),
    ];
    candidates.into_iter().flatten().find(|dir| dir.join("CLaunch.ini").is_file())
}

/// Import `CLaunch.ini` (and `Design.ini` if present) from `dir`.
pub fn import_dir(dir: &Path) -> io::Result<Import> {
    let claunch = decode(&fs::read(dir.join("CLaunch.ini"))?);
    let design = fs::read(dir.join("Design.ini")).ok().map(|bytes| decode(&bytes));
    Ok(import(&claunch, design.as_deref()))
}

struct Section<'a> {
    name: &'a str,
    entries: Vec<(&'a str, &'a str)>,
}

impl Section<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        self.entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| *v)
    }

    fn get_u32(&self, key: &str) -> Option<u32> {
        self.get(key)?.trim().parse().ok()
    }

    fn get_hex(&self, key: &str) -> Option<u32> {
        u32::from_str_radix(self.get(key)?.trim(), 16).ok()
    }

    /// `true` for `[Prefix123]`.
    fn is_numbered(&self, prefix: &str) -> bool {
        self.name
            .strip_prefix(prefix)
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
    }
}

fn parse_sections(text: &str) -> Vec<Section<'_>> {
    let mut sections = Vec::new();
    for line in text.lines() {
        let line = line.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            sections.push(Section { name, entries: Vec::new() });
        } else if let (Some(section), Some((key, value))) = (sections.last_mut(), line.split_once('=')) {
            section.entries.push((key.trim(), value));
        }
    }
    sections
}

/// Convert CLaunch's settings into a claunch1ms config.
pub fn import(claunch_ini: &str, design_ini: Option<&str>) -> Import {
    let sections = parse_sections(claunch_ini);
    let mut config = Config::default();
    config.pages.clear();
    let mut skipped = Vec::new();

    if let Some(design) = design_ini {
        apply_design(&mut config, design);
    }
    let columns = config.layout.columns;

    if let Some(general) = sections.iter().find(|s| s.name == "General")
        && let Some(delay) = general.get_u32("HideDelay")
    {
        config.general.hide_delay_ms = delay.min(5000);
    }

    import_triggers(&sections, &mut config);

    // Pages and their buttons, in file order.
    let mut imported = 0;
    let mut page_buttons: Vec<Vec<Option<usize>>> = Vec::new();
    for section in &sections {
        if section.is_numbered("Page") {
            let name = section.get("Name").unwrap_or_default().trim();
            let name = if name.is_empty() { format!("Page {}", config.pages.len() + 1) } else { name.into() };
            config.pages.push(Page::new(name));
            page_buttons.push(Vec::new());
        } else if section.is_numbered("Btn") {
            if config.pages.is_empty() {
                config.pages.push(Page::new("CLaunch"));
                page_buttons.push(Vec::new());
            }
            let page = config.pages.len() - 1;
            let index = match button_to_item(section, columns) {
                Ok(item) => {
                    imported += 1;
                    Some(config.pages[page].place(item, columns))
                }
                Err(name) => {
                    skipped.push(name);
                    None
                }
            };
            page_buttons[page].push(index);
        }
    }

    import_item_hotkeys(&sections, &mut config, &page_buttons);

    config.normalize();
    Import { config, imported, skipped }
}

/// Grid size and fonts of view mode 1 (the icon grid).
fn apply_design(config: &mut Config, design: &str) {
    let sections = parse_sections(design);
    let Some(start) = sections.iter().position(|s| s.name == "ViewMode1") else { return };
    let mode = &sections[start];
    let layout = &mut config.layout;
    if let Some(columns) = mode.get_u32("ButtonNumX") {
        layout.columns = u16::try_from(columns).unwrap_or(layout.columns);
    }
    if let Some(rows) = mode.get_u32("ButtonNumY") {
        layout.rows = u16::try_from(rows).unwrap_or(layout.rows);
    }
    let size = mode.get_u32("ButtonSizeX").max(mode.get_u32("ButtonSizeY"));
    if let Some(size) = size.filter(|s| (24..=256).contains(s)) {
        layout.cell_size = size as f32;
    }
    if let Some(icon) = mode.get_u32("IconSizeDisp").filter(|s| (16..=256).contains(s)) {
        layout.icon_size = icon as f32;
    }
    // The `[Button]` font section that belongs to view mode 1.
    let button_font = sections[start + 1..]
        .iter()
        .take_while(|s| !s.name.starts_with("ViewMode"))
        .find(|s| s.name == "Button");
    if let Some(font) = button_font {
        if let Some(points) = font.get_u32("Size").filter(|p| (6..=36).contains(p)) {
            layout.name_size = (points as f32 * 4.0 / 3.0).round();
        }
        if let Some(face) = font.get("Face").map(str::trim).filter(|f| !f.is_empty()) {
            layout.font = face.to_string();
        }
    }
}

fn import_triggers(sections: &[Section<'_>], config: &mut Config) {
    let triggers = &mut config.triggers;

    // `[HotKey000]` is the slot of the launcher hotkey.
    triggers.hotkey = sections
        .iter()
        .find(|s| s.name == "HotKey000")
        .and_then(|s| s.get_hex("Code"))
        .and_then(|code| Hotkey::from_claunch(code as u16))
        .map(|hotkey| hotkey.to_string())
        .unwrap_or_default();

    // Edge000..Edge003 are the corners (top-left, top-right, bottom-left,
    // bottom-right); 0xFFFFFFFF means "show CLaunch". CLaunch's default is the
    // bottom-right corner while a mouse button is held.
    triggers.corner = Corner::None;
    if let Some(edge) = sections.iter().find(|s| s.name == "Edge") {
        let corners = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];
        for (i, corner) in corners.into_iter().enumerate() {
            if edge.get_hex(&format!("Edge{i:03}")) == Some(0xFFFF_FFFF) {
                triggers.corner = corner;
            }
        }
    }
    triggers.corner_needs_button = true;

    // `[Action025]` is CLaunch's "double-click on the desktop" action.
    triggers.desktop_double_click = sections.iter().any(|s| s.name == "Action025");
}

/// Global hotkeys that launch an item: `[HotKey001]` onwards, `[HotKey] Count`
/// of them (`[HotKey000]` is there even with a count of 0), each with Page=p
/// and Button=n, both 0-based.
fn import_item_hotkeys(sections: &[Section<'_>], config: &mut Config, page_buttons: &[Vec<Option<usize>>]) {
    let count = sections.iter().find(|s| s.name == "HotKey").and_then(|s| s.get_u32("Count")).unwrap_or(0);
    let item_slots = sections.iter().filter(|s| s.is_numbered("HotKey") && s.name != "HotKey000");
    for section in item_slots.take(count as usize) {
        let (Some(button), Some(page)) = (section.get_u32("Button"), section.get_u32("Page")) else {
            continue;
        };
        let Some(hotkey) = section.get_hex("Code").and_then(|c| Hotkey::from_claunch(c as u16)) else {
            continue;
        };
        let index = page_buttons
            .get(page as usize)
            .and_then(|buttons| buttons.get(button as usize))
            .copied()
            .flatten();
        if let Some(index) = index {
            config.pages[page as usize].items[index].hotkey = hotkey.to_string();
        }
    }
}

fn button_to_item(section: &Section<'_>, columns: u16) -> Result<Item, String> {
    let name = section.get("Name").unwrap_or_default().trim().to_string();
    let file = section.get("File").unwrap_or_default().trim().to_string();
    let code = section.get_hex("Type").unwrap_or(0);
    let low = code & 0xFFFF;
    let is_url = file.contains("://");

    let (kind, target) = match low {
        0x0001 if is_url => (Kind::Url, file),
        0x0001 => (Kind::Program, file),
        0x0002 if is_url => (Kind::Url, file),
        0x0002 => (Kind::Document, file),
        0x0003 => (Kind::Folder, file),
        0x0007 => (Kind::App, file),
        0x2000..=0x20FF => match csidl_location(low & 0xFF) {
            Some(location) => (Kind::Shell, location.to_string()),
            None => return Err(name),
        },
        _ if !file.is_empty() => (Kind::guess(&file, false), file),
        _ => return Err(name),
    };
    if target.is_empty() {
        return Err(name);
    }

    let mut item = Item::new(name, kind, target);
    if item.name.is_empty() {
        item.name = name_of(&item.target, kind == Kind::Folder);
    }
    item.args = section.get("Parameter").unwrap_or_default().trim().to_string();
    item.work_dir = section.get("Directory").unwrap_or_default().trim().to_string();
    item.admin = code & 0x0040_0000 != 0;
    item.show = match section.get_u32("WindowStat") {
        Some(3) => Show::Maximized,
        Some(2 | 6 | 7) => Show::Minimized,
        _ => Show::Normal,
    };
    // "Change icon": `IconFile` plus the 0-based `IconIndex` inside it.
    if let Some(file) = section.get("IconFile").map(str::trim).filter(|file| !file.is_empty()) {
        let index = section.get("IconIndex").and_then(|index| index.trim().parse::<i32>().ok()).unwrap_or(0);
        item.icon = if index == 0 { file.to_string() } else { format!("{file},{index}") };
    }

    // New files store `row,col`; old ones a linear `Position`.
    if let Some((row, col)) = section.get("ViewMode1Pos").and_then(|p| p.split_once(',')) {
        item.row = row.trim().parse().unwrap_or(0);
        item.col = col.trim().parse().unwrap_or(0);
    } else if let Some(position) = section.get_u32("Position") {
        let columns = u32::from(columns.max(1));
        item.row = u16::try_from(position / columns).unwrap_or(0);
        item.col = u16::try_from(position % columns).unwrap_or(0);
    }
    Ok(item)
}

/// `shell:` location of a CSIDL special folder.
fn csidl_location(csidl: u32) -> Option<&'static str> {
    Some(match csidl {
        0x00 => "shell:Desktop",
        0x02 => "shell:Programs",
        0x03 => "shell:ControlPanelFolder",
        0x04 => "shell:PrintersFolder",
        0x05 => "shell:Personal",
        0x06 => "shell:Favorites",
        0x07 => "shell:Startup",
        0x08 => "shell:Recent",
        0x09 => "shell:SendTo",
        0x0A => "shell:RecycleBinFolder",
        0x0B => "shell:Start Menu",
        0x0D => "shell:My Music",
        0x0E => "shell:My Video",
        0x11 => "shell:MyComputerFolder",
        0x12 => "shell:NetworkPlacesFolder",
        0x14 => "shell:Fonts",
        0x1A => "shell:AppData",
        0x24 => "shell:Windows",
        0x25 => "shell:System",
        0x26 => "shell:ProgramFiles",
        0x27 => "shell:My Pictures",
        0x28 => "shell:Profile",
        0x2F => "shell:Common Administrative Tools",
        0x30 => "shell:Administrative Tools",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A trimmed-down CLaunch.ini in the same shape CLaunch 4.20 writes.
    const CLAUNCH_INI: &str = "\
[General]
Version=04020000
HideDelay=250

[HotKey]
Count=2

[HotKey000]
Code=0451
Page=0
Button=0

[HotKey001]
Code=0746
Page=1
Button=1

[HotKey002]
Code=0546
Page=0
Button=1

[HotKey003]
Code=0547
Page=0
Button=0

[Edge]
Edge003=ffffffff

[Action025]
Flag=00000400

[Pages]
Count=2

[Page000]
Name=Tools
Count=4

[Btn000]
Type=0000200a
Name=Recycle Bin
File=
WindowStat=1
Tip=Recycle Bin
ViewMode1Pos=1,0

[Btn001]
Type=00400001
Name=Time Sync
File=D:\\Tools\\sync.exe
Parameter=--now
Directory=D:\\Tools
WindowStat=3
ViewMode1Pos=0,3

[Btn002]
Type=00000007
Name=WhatsApp
File=5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App
ViewMode1Pos=0,0

[Btn003]
Type=00404065
Name=Suspend screen saver
File=
Position=19

[Page001]
Name=Web
Count=2

[Btn000]
Type=00200001
Name=Firefox
File=C:\\Program Files\\Mozilla Firefox\\firefox.exe
Parameter=-P \"work\"
Keyboard=0046
Position=0
IconFile=C:\\Program Files\\Mozilla Firefox\\firefox.exe
IconIndex=4

[Btn001]
Type=00000001
Name=Coinglass
File=https://www.coinglass.com/
Position=1
";

    const DESIGN_INI: &str = "\
[Skin]
Name=Solid Black.zip

[ViewMode1]
ButtonSizeX=58
ButtonSizeY=58
IconSizeDisp=32
ButtonNumX=12
ButtonNumY=10

[Font]

[Caption]
Size=10
Face=Meiryo UI

[Button]
Size=9
Face=HarmonyOS Sans SC

[ViewMode2]
ButtonNumX=2

[Button]
Size=9
Face=Meiryo UI
";

    #[test]
    fn imports_pages_items_and_layout() {
        let import = import(CLAUNCH_INI, Some(DESIGN_INI));
        let config = &import.config;
        assert_eq!(import.imported, 5);
        assert_eq!(config.pages.len(), 2);
        assert_eq!(config.pages[0].name, "Tools");
        assert_eq!((config.layout.columns, config.layout.rows), (12, 10));
        assert_eq!(config.layout.cell_size, 58.0);
        assert_eq!(config.layout.name_size, 12.0);
        assert_eq!(config.layout.font, "HarmonyOS Sans SC");
        assert_eq!(config.general.hide_delay_ms, 250);

        let tools = &config.pages[0];
        let bin = &tools.items[tools.item_at(1, 0).unwrap()];
        assert_eq!((bin.kind, bin.target.as_str()), (Kind::Shell, "shell:RecycleBinFolder"));
        let sync = &tools.items[tools.item_at(0, 3).unwrap()];
        assert_eq!((sync.admin, sync.show), (true, Show::Maximized));
        assert_eq!(sync.args, "--now");
        assert_eq!(tools.items[tools.item_at(0, 0).unwrap()].kind, Kind::App);
        assert_eq!(import.skipped, ["Suspend screen saver"]);

        let web = &config.pages[1];
        let firefox = &web.items[web.item_at(0, 0).unwrap()];
        assert!(!firefox.admin);
        assert_eq!(firefox.args, "-P \"work\"");
        assert_eq!(firefox.icon, "C:\\Program Files\\Mozilla Firefox\\firefox.exe,4");
        assert_eq!(web.items[web.item_at(0, 1).unwrap()].kind, Kind::Url);
    }

    #[test]
    fn imports_triggers() {
        let config = import(CLAUNCH_INI, None).config;
        assert_eq!(config.triggers.hotkey, "Alt+Q");
        assert_eq!(config.triggers.corner, Corner::BottomRight);
        assert!(config.triggers.corner_needs_button);
        assert!(config.triggers.desktop_double_click);
        // Page=1 Button=1 is the second button of the second page: Coinglass.
        let web = &config.pages[1];
        assert_eq!(web.items[web.item_at(0, 1).unwrap()].hotkey, "Ctrl+Alt+Shift+F");
        // [HotKey003] lies beyond Count=2 and is a stale slot.
        let hotkeys: Vec<&str> = config
            .items()
            .map(|(_, _, item)| item.hotkey.as_str())
            .filter(|hotkey| !hotkey.is_empty())
            .collect();
        assert_eq!(hotkeys, ["Alt+Shift+F", "Ctrl+Alt+Shift+F"]);
    }

    #[test]
    fn decodes_utf16_with_bom() {
        let mut bytes = vec![0xFF, 0xFE];
        for unit in "[Page000]\r\nName=页面 1\r\n".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let text = decode(&bytes);
        let sections = parse_sections(&text);
        assert_eq!(sections[0].get("Name"), Some("页面 1"));
    }
}
