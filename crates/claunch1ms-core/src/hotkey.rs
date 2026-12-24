//! Key chords such as `Ctrl+Alt+Q`, stored as text in the config and turned
//! into Windows virtual-key codes for `RegisterHotKey`.

use std::fmt;
use std::str::FromStr;

/// A key with modifiers. `vk` is a Windows virtual-key code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    Empty,
    UnknownKey(String),
    /// Modifiers, but no key.
    NoKey,
    TwoKeys(String),
}

/// Named keys besides letters, digits and F-keys: (canonical name, VK code).
const NAMED: &[(&str, u16)] = &[
    ("Space", 0x20),
    ("Tab", 0x09),
    ("Enter", 0x0D),
    ("Esc", 0x1B),
    ("Backspace", 0x08),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Home", 0x24),
    ("End", 0x23),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Pause", 0x13),
    ("PrintScreen", 0x2C),
    ("`", 0xC0),
    ("-", 0xBD),
    ("=", 0xBB),
    ("[", 0xDB),
    ("]", 0xDD),
    ("\\", 0xDC),
    (";", 0xBA),
    ("'", 0xDE),
    (",", 0xBC),
    (".", 0xBE),
    ("/", 0xBF),
];

/// Other spellings accepted when parsing.
const ALIASES: &[(&str, &str)] = &[
    ("return", "Enter"),
    ("escape", "Esc"),
    ("del", "Delete"),
    ("ins", "Insert"),
    ("pgup", "PageUp"),
    ("pgdn", "PageDown"),
    ("pagedn", "PageDown"),
    ("backquote", "`"),
    ("prtsc", "PrintScreen"),
];

fn key_from_name(name: &str) -> Option<u16> {
    let lower = name.to_ascii_lowercase();
    let canonical =
        ALIASES.iter().find(|(alias, _)| *alias == lower).map_or(name, |(_, canonical)| *canonical);
    if let Some((_, vk)) = NAMED.iter().find(|(n, _)| n.eq_ignore_ascii_case(canonical)) {
        return Some(*vk);
    }
    let mut chars = canonical.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_ascii_alphanumeric()
    {
        return Some(c.to_ascii_uppercase() as u16);
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u16>().ok())
        && (1..=24).contains(&n)
    {
        return Some(0x6F + n);
    }
    if let Some(n) = lower.strip_prefix("num").and_then(|n| n.parse::<u16>().ok())
        && n <= 9
    {
        return Some(0x60 + n);
    }
    None
}

fn key_name(vk: u16) -> String {
    if let Some((name, _)) = NAMED.iter().find(|(_, v)| *v == vk) {
        return (*name).to_string();
    }
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from(u8::try_from(vk).unwrap_or(b'?')).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        _ => format!("VK{vk:02X}"),
    }
}

impl FromStr for Hotkey {
    type Err = HotkeyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        if text.is_empty() {
            return Err(HotkeyError::Empty);
        }
        let mut hotkey = Hotkey { ctrl: false, alt: false, shift: false, win: false, vk: 0 };
        // `+` is a separator, except as the last character (`Ctrl++`) where it
        // would be the `=`/`+` key; treat that as `=`.
        let text = text.strip_suffix("++").map_or_else(|| text.to_string(), |t| format!("{t}+="));
        for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => hotkey.ctrl = true,
                "alt" | "option" => hotkey.alt = true,
                "shift" => hotkey.shift = true,
                "win" | "super" | "meta" | "cmd" => hotkey.win = true,
                _ => {
                    let vk = key_from_name(part).ok_or_else(|| HotkeyError::UnknownKey(part.into()))?;
                    if hotkey.vk != 0 {
                        return Err(HotkeyError::TwoKeys(text.clone()));
                    }
                    hotkey.vk = vk;
                }
            }
        }
        if hotkey.vk == 0 {
            return Err(HotkeyError::NoKey);
        }
        Ok(hotkey)
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.win, "Win")] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(&key_name(self.vk))
    }
}

impl Hotkey {
    /// Decode CLaunch's 16-bit hotkey code: low byte VK, high byte modifiers
    /// (1 Shift, 2 Ctrl, 4 Alt, 8 Win).
    pub fn from_claunch(code: u16) -> Option<Hotkey> {
        let vk = code & 0xFF;
        if vk == 0 {
            return None;
        }
        let mods = code >> 8;
        Some(Hotkey { shift: mods & 1 != 0, ctrl: mods & 2 != 0, alt: mods & 4 != 0, win: mods & 8 != 0, vk })
    }

    /// Whether it may work everywhere: F1 to F24 may alone; any other key
    /// needs Ctrl, Alt or Win, or it could not be typed any more.
    pub fn is_usable(&self) -> bool {
        self.ctrl || self.alt || self.win || (0x70..=0x87).contains(&self.vk)
    }

    /// The chord of a key press as the window toolkit tells it: `key` is the
    /// character typed, or a key's name. Shift with a digit or a sign comes as
    /// the shifted character (`!`, `{`); those are turned back into Shift plus
    /// the key of a US layout. `None` for keys that have no name here.
    pub fn from_key_event(key: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<Hotkey> {
        const SHIFTED: &[(&str, &str)] = &[
            ("~", "`"),
            ("!", "1"),
            ("@", "2"),
            ("#", "3"),
            ("$", "4"),
            ("%", "5"),
            ("^", "6"),
            ("&", "7"),
            ("*", "8"),
            ("(", "9"),
            (")", "0"),
            ("_", "-"),
            ("+", "="),
            ("{", "["),
            ("}", "]"),
            ("|", "\\"),
            (":", ";"),
            ("\"", "'"),
            ("<", ","),
            (">", "."),
            ("?", "/"),
        ];
        let (name, shifted) = match SHIFTED.iter().find(|(symbol, _)| *symbol == key) {
            Some((_, base)) => (*base, true),
            None => (key, false),
        };
        let vk = key_from_name(name)?;
        Some(Hotkey { ctrl, alt, shift: shift || shifted, win, vk })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format() {
        let h: Hotkey = "alt+q".parse().unwrap();
        assert_eq!(h, Hotkey { ctrl: false, alt: true, shift: false, win: false, vk: 0x51 });
        assert_eq!(h.to_string(), "Alt+Q");
        let h: Hotkey = "Shift + Ctrl + F5".parse().unwrap();
        assert_eq!(h.to_string(), "Ctrl+Shift+F5");
        assert_eq!("Win+Space".parse::<Hotkey>().unwrap().vk, 0x20);
        assert_eq!("Ctrl+`".parse::<Hotkey>().unwrap().vk, 0xC0);
        assert_eq!("Ctrl++".parse::<Hotkey>().unwrap().vk, 0xBB);
    }

    #[test]
    fn parse_errors() {
        assert_eq!("".parse::<Hotkey>(), Err(HotkeyError::Empty));
        assert_eq!("Ctrl+Alt".parse::<Hotkey>(), Err(HotkeyError::NoKey));
        assert!(matches!("Ctrl+Foo".parse::<Hotkey>(), Err(HotkeyError::UnknownKey(_))));
        assert!(matches!("A+B".parse::<Hotkey>(), Err(HotkeyError::TwoKeys(_))));
    }

    #[test]
    fn key_events() {
        let key = |name: &str, ctrl, alt, shift| Hotkey::from_key_event(name, ctrl, alt, shift, false);
        assert_eq!(key("q", false, true, false).unwrap().to_string(), "Alt+Q");
        assert_eq!(key("F5", true, false, false).unwrap().to_string(), "Ctrl+F5");
        assert_eq!(key("PageUp", false, false, false).unwrap().to_string(), "PageUp");
        assert_eq!(key("!", true, false, true).unwrap().to_string(), "Ctrl+Shift+1");
        assert_eq!(key("+", true, false, false).unwrap().to_string(), "Ctrl+Shift+=");
        assert_eq!(key("中", true, false, false), None);
        assert_eq!(key("", true, false, false), None);
        assert!(key("F12", false, false, false).unwrap().is_usable());
        assert!(!key("a", false, false, true).unwrap().is_usable());
        assert!(key("a", true, false, false).unwrap().is_usable());
    }

    #[test]
    fn claunch_codes() {
        assert_eq!(Hotkey::from_claunch(0x0451).unwrap().to_string(), "Alt+Q");
        assert_eq!(Hotkey::from_claunch(0x0746).unwrap().to_string(), "Ctrl+Alt+Shift+F");
        assert_eq!(Hotkey::from_claunch(0x0000), None);
    }
}
