//! The names under the icons, as pictures.
//!
//! Laying out a hundred names takes a good part of the time the launcher needs
//! to appear. But they hardly ever change: so each is drawn once, into a
//! window that is never shown, and kept.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use claunch1ms_win::icons::Picture;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, Image, PhysicalSize, SharedString, VecModel};

use crate::{NameSheet, Theme};

/// So many are kept at the most.
const KEPT: usize = 2000;
/// So many are drawn side by side.
const ACROSS: usize = 8;

/// How the names look: when that changes, all are drawn anew.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Style {
    pub scale: f32,
    /// A cell's width, and the height of the line, in units of 1/96 inch.
    pub cell: f32,
    pub line: f32,
    /// So much of the cell stays free of the name.
    pub free: f32,
    pub size: f32,
    pub font: SharedString,
    pub dark: bool,
}

#[derive(Default)]
pub struct Labels {
    style: RefCell<Style>,
    drawn: RefCell<HashMap<SharedString, Image>>,
}

impl Labels {
    /// The pictures of these names, in this order. An error if the toolkit
    /// cannot draw them: they are then to be written as text.
    pub fn get(&self, names: &[SharedString], style: Style) -> Result<Vec<Image>, slint::PlatformError> {
        let mut drawn = self.drawn.borrow_mut();
        if *self.style.borrow() != style || drawn.len() > KEPT {
            drawn.clear();
            self.style.replace(style);
        }
        let mut wanted: Vec<SharedString> =
            names.iter().filter(|name| !drawn.contains_key(*name)).cloned().collect();
        wanted.sort_unstable();
        wanted.dedup();
        if !wanted.is_empty() {
            for (name, picture) in wanted.iter().zip(self.draw(&wanted)?) {
                drawn.insert(name.clone(), crate::image(&picture));
            }
        }
        Ok(names.iter().map(|name| drawn[name].clone()).collect())
    }

    fn draw(&self, names: &[SharedString]) -> Result<Vec<Picture>, slint::PlatformError> {
        // Not kept: with the fonts it takes megabytes, and is seldom needed.
        let sheet = NameSheet::new()?;
        let style = self.style.borrow();
        let (width, height) = style.picture();
        let size = PhysicalSize::new(width * ACROSS as u32, height * names.len().div_ceil(ACROSS) as u32);
        let window = sheet.window();
        window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: style.scale });
        window.set_size(size);
        sheet.global::<Theme>().set_dark(style.dark);
        sheet.set_font(style.font.clone());
        sheet.set_across(ACROSS as i32);
        sheet.set_label_width(width as f32 / style.scale);
        sheet.set_label_height(height as f32 / style.scale);
        sheet.set_free(style.free);
        sheet.set_name_size(style.size);
        sheet.set_names(Rc::new(VecModel::from(names.to_vec())).into());
        let whole = window.take_snapshot()?;
        if (whole.width(), whole.height()) != (size.width, size.height) {
            return Err("the names were drawn in another size".into());
        }
        let cut = |i: usize| {
            let (left, top) = (i % ACROSS * width as usize, i / ACROSS * height as usize);
            let lines = (top..top + height as usize).flat_map(|y| {
                let from = y * size.width as usize + left;
                &whole.as_slice()[from..from + width as usize]
            });
            let multiplied = |c: u8, a: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
            let pixels = lines
                .flat_map(|p| [multiplied(p.r, p.a), multiplied(p.g, p.a), multiplied(p.b, p.a), p.a])
                .collect();
            Picture { width, height, pixels }
        };
        Ok((0..names.len()).map(cut).collect())
    }
}

impl Style {
    /// How large the picture of a name is: the line, and a pixel above and
    /// below for letters that reach out of it.
    fn picture(&self) -> (u32, u32) {
        ((self.cell * self.scale).round().max(1.0) as u32, (self.line * self.scale).ceil() as u32 + 2)
    }
}
