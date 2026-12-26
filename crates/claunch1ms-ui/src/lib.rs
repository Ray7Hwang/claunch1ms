//! The windows, made with Slint and drawn by the CPU.
//!
//! - [`launcher`]: the grid of icons, in the background program;
//! - [`settings`] and [`item`]: the settings and the properties of an item,
//!   each a process of its own, gone when its window is closed;
//! - `ui/*.slint`: how they look.

#![deny(unsafe_code)]

pub mod item;
mod labels;
pub mod launcher;
pub mod settings;
mod zoom;

#[allow(unsafe_code, clippy::all)]
mod generated {
    slint::include_modules!();
}
use generated::*;

pub use generated::Cell;
pub use slint::{Image, PlatformError, invoke_from_event_loop, quit_event_loop, run_event_loop_until_quit};

use claunch1ms_core::Hotkey;
use claunch1ms_core::i18n::{Language, Texts, fill};
use claunch1ms_core::model::{Config, Item, Theme as Appearance};
use claunch1ms_win::icons::Picture;
use claunch1ms_win::{input, process, text_size, window};
use slint::{ComponentHandle, Global, Rgba8Pixel, SharedPixelBuffer};

/// The language the config asks for, or Windows'.
pub fn language(config: &Config) -> Language {
    config.general.language.unwrap_or_else(|| Language::from_locale(&process::locale()))
}

fn font(language: Language) -> &'static str {
    language.pick(["Segoe UI", "Microsoft JhengHei UI", "Microsoft YaHei UI"])
}

fn appearance(config: &Config) -> i32 {
    match config.general.theme {
        Appearance::System => 0,
        Appearance::Light => 1,
        Appearance::Dark => 2,
    }
}

pub fn image(picture: &Picture) -> Image {
    let pixels =
        SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&picture.pixels, picture.width, picture.height);
    Image::from_rgba8_premultiplied(pixels)
}

fn words(t: &Texts) -> Words {
    macro_rules! words {
        ($($name:ident)*) => { Words { $($name: t.$name.into(),)* } };
    }
    words! {
        settings general triggers look pages about
        language theme as_windows light dark startup
        hide_after_launch hide_after_launch_note hide_on_leave hide_on_leave_note
        claunch_import claunch_import_note import config_folder open_folder icons icons_note refresh
        hotkey hotkey_note press_keys none desktop desktop_note
        corner corner_note corner_button corner_button_note off top_left top_right bottom_left bottom_right
        columns columns_note rows icon_size icon_size_note gap show_names name_size transparency
        glass glass_note motion motion_note font font_note
        page_name move_up move_down delete new_page
        tagline check_updates open_page website
        name target target_hint file folder arguments arguments_hint start_in start_in_hint
        icon icon_hint choose item_hotkey_hint window normal maximized minimized admin switch_to save cancel
    }
}

/// The name of a key as [`claunch1ms_core::Hotkey`] knows it, from what
/// Slint reports: the character typed, or a private one for the others.
fn key_name(text: &str) -> String {
    let mut chars = text.chars();
    let (Some(key), None) = (chars.next(), chars.next()) else { return String::new() };
    let name = match key {
        '\u{8}' => "Backspace",
        '\t' | '\u{19}' => "Tab",
        '\n' | '\r' => "Enter",
        ' ' => "Space",
        '\u{7f}' => "Delete",
        '\u{f700}' => "Up",
        '\u{f701}' => "Down",
        '\u{f702}' => "Left",
        '\u{f703}' => "Right",
        '\u{f704}'..='\u{f71b}' => return format!("F{}", key as u32 - 0xf703),
        '\u{f727}' => "Insert",
        '\u{f729}' => "Home",
        '\u{f72b}' => "End",
        '\u{f72c}' => "PageUp",
        '\u{f72d}' => "PageDown",
        '\u{f730}' => "Pause",
        '\u{f731}' => "PrintScreen",
        '\u{f72f}' => "ScrollLock",
        // Ctrl, Alt and the like on their own.
        '\0'..='\u{1f}' => "",
        _ => return key.to_string(),
    };
    name.to_string()
}

/// What came of recording a hotkey.
enum Recorded {
    /// Only Ctrl or the like so far.
    Nothing,
    Problem(String),
    Hotkey(String),
}

/// See whether a key pressed while recording makes a hotkey for the
/// launcher, or for the item `own`. The background program has let go of its
/// hotkeys meanwhile.
fn record(config: &Config, own: Option<&Item>, key: &str, held: [bool; 4], t: &Texts) -> Recorded {
    let [control, alt, shift, win] = held;
    let Some(hotkey) = Hotkey::from_key_event(&key_name(key), control, alt, shift, win) else {
        return Recorded::Nothing;
    };
    if !hotkey.is_usable() {
        return Recorded::Problem(t.needs_modifier.into());
    }
    let is_it = |text: &str| text.parse() == Ok(hotkey);
    if own.is_some() && is_it(&config.triggers.hotkey) {
        return Recorded::Problem(fill(t.in_use, &[t.launcher]));
    }
    if let Some((_, _, item)) = config.items().find(|(_, _, item)| is_it(&item.hotkey) && Some(*item) != own)
    {
        return Recorded::Problem(fill(t.in_use, &[&item.name]));
    }
    if !input::is_free(hotkey) {
        return Recorded::Problem(t.taken.into());
    }
    Recorded::Hotkey(hotkey.to_string())
}

/// How much larger the text in a window is to be, as Windows' "Text size"
/// says, as long as the screen has room for the window, which needs this
/// much at the usual size.
fn text_scale(width: f32, height: f32) -> f32 {
    let room = window::room();
    text_size::scale().min(room.0 / width).min(room.1 / height).max(1.0)
}

/// Have the text of a window as large as Windows' "Text size" says, now and
/// whenever that is changed. The window needs this much room at the usual
/// size.
fn follow_text_size<W>(window: &W, width: f32, height: f32)
where
    W: ComponentHandle + 'static,
    for<'a> Theme<'a>: Global<'a, W>,
{
    window.global::<Theme>().set_scale(text_scale(width, height));
    let weak = window.as_weak();
    text_size::watch(move || {
        let _ = weak.upgrade_in_event_loop(move |window| {
            window.global::<Theme>().set_scale(text_scale(width, height));
        });
    });
}

/// Have a window appear in the middle of the screen, given its size.
fn put_in_the_middle(window: &slint::Window, width: f32, height: f32) {
    let (x, y) = window::middle(width, height);
    window.set_position(slint::PhysicalPosition::new(x, y));
}

/// Give this process's window its title bar, as soon as there is one.
fn dress(dark: bool) {
    let back = if dark { (0x12, 0x14, 0x17) } else { (0xf3, 0xf4, 0xf7) };
    if !window::dress(back, dark) {
        slint::Timer::single_shot(std::time::Duration::from_millis(15), move || dress(dark));
    }
}

fn select_backend() -> Result<(), PlatformError> {
    slint::BackendSelector::new().backend_name("winit".into()).renderer_name("software".into()).select()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_their_names() {
        for (text, name) in
            [("q", "q"), ("\u{f704}", "F1"), ("\u{f71b}", "F24"), ("\u{11}", ""), (" ", "Space")]
        {
            assert_eq!(key_name(text), name);
        }
    }
}
