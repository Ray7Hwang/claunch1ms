//! The icon under the pointer grows.
//!
//! Icons fill their square more or less: grown by the same factor, some would
//! run over the edge of the cell and others not. So all grow until what is
//! seen of them has the same size, just inside the cell. Each step is worked
//! out beforehand and drawn pixel by pixel; the renderer itself would only
//! repeat or skip pixels.

use claunch1ms_win::icons::Picture;

/// No icon grows by more than this, however small it is in its square.
const MOST: f32 = 1.5;
/// Pixels fainter than this are a shadow or a glow, not the icon.
const FAINT: u8 = 48;
const STEPS: i32 = 6;

/// A cell, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stage {
    pub cell: f32,
    /// The icon at rest: how large, and how far down.
    pub icon: f32,
    pub icon_y: f32,
    /// The line of the name below it, 0 without names.
    pub name: f32,
    pub scale: f32,
}

/// One step: where the picture lies in the cell, in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub x: i32,
    pub y: i32,
    pub picture: Picture,
}

impl Stage {
    /// How large what is seen of an icon becomes, how far down, and how far
    /// its name gives way.
    fn grown(&self) -> (f32, f32, f32) {
        let margin = 1.5 * self.scale;
        // The letters do not reach the top of their line.
        let lap = if self.name > 0.0 { self.scale } else { 0.0 };
        let room = self.cell - self.name - 2.0 * margin + lap;
        let size = room.min(1.25 * self.icon).max(self.icon).floor();
        let top = (margin + (room - size) / 2.0).max(0.0).round();
        let name = if self.name > 0.0 { top + size - lap - (self.icon_y + self.icon) } else { 0.0 };
        (size, top, name.max(0.0).round())
    }

    /// The steps from the icon at rest, which is not among them, to the one
    /// fully grown, and how far down the name goes meanwhile. `large` is a
    /// larger picture of the same icon.
    pub fn grow(&self, large: &Picture) -> (Vec<Step>, f32) {
        let (left, top, right, bottom) = seen(large);
        let (width, height) = ((right - left) as f32, (bottom - top) as f32);
        let side = large.width.max(large.height) as f32;
        let (size, down, name) = self.grown();
        let from = self.icon / side;
        let to = (size / width.max(height)).clamp(from, MOST * from);
        // The middle of what is seen, at rest and grown.
        let corner = ((self.cell - large.width as f32 * from) / 2.0, self.icon_y);
        let middle = ((left + right) as f32 / 2.0, (top + bottom) as f32 / 2.0);
        let start = (corner.0 + middle.0 * from, corner.1 + middle.1 * from);
        let end = (self.cell / 2.0, down + size / 2.0);
        let count = ((to - from) * side).ceil().clamp(1.0, STEPS as f32) as i32;
        let step = |i: i32| {
            let part = i as f32 / count as f32;
            let between = |from: f32, to: f32| from + (to - from) * part;
            let factor = between(from, to);
            let picture = resize(large, factor);
            // As the picture came out in whole pixels.
            let real =
                (picture.width as f32 / large.width as f32, picture.height as f32 / large.height as f32);
            Step {
                x: (between(start.0, end.0) - middle.0 * real.0).round() as i32,
                y: (between(start.1, end.1) - middle.1 * real.1).round() as i32,
                picture,
            }
        };
        ((1..=count).map(step).collect(), name)
    }
}

/// What is seen of a picture: left, top, right, bottom.
fn seen(picture: &Picture) -> (u32, u32, u32, u32) {
    let (w, h) = (picture.width, picture.height);
    let mut found = (w, h, 0, 0);
    for (i, pixel) in picture.pixels.as_chunks::<4>().0.iter().enumerate() {
        if pixel[3] >= FAINT {
            let (x, y) = (i as u32 % w, i as u32 / w);
            found = (found.0.min(x), found.1.min(y), found.2.max(x + 1), found.3.max(y + 1));
        }
    }
    if found.2 == 0 { (0, 0, w, h) } else { found }
}

/// Larger or smaller, and sharp still.
fn resize(picture: &Picture, factor: f32) -> Picture {
    let side = |side: u32| ((side as f32 * factor).round() as u32).max(1);
    let (width, height) = (side(picture.width), side(picture.height));
    let source: Vec<f32> = picture.pixels.iter().map(|&value| value.into()).collect();
    let (w, h) = (picture.width as usize, picture.height as usize);
    // Each line across, then each column.
    let mut across = vec![0.0; width as usize * h * 4];
    for (x, taps) in taps(picture.width, width).iter().enumerate() {
        for y in 0..h {
            for &(from, weight) in taps {
                for channel in 0..4 {
                    across[(y * width as usize + x) * 4 + channel] +=
                        weight * source[(y * w + from) * 4 + channel];
                }
            }
        }
    }
    let line = width as usize * 4;
    let mut pixels = Vec::with_capacity(line * height as usize);
    for taps in taps(picture.height, height) {
        for x in 0..line {
            let value: f32 = taps.iter().map(|&(from, weight)| weight * across[from * line + x]).sum();
            pixels.push(value.round().clamp(0.0, 255.0) as u8);
        }
    }
    // No colour is more than its alpha.
    for [r, g, b, a] in pixels.as_chunks_mut::<4>().0 {
        (*r, *g, *b) = ((*r).min(*a), (*g).min(*a), (*b).min(*a));
    }
    Picture { width, height, pixels }
}

/// Which old pixels make each new one, and how much of each (Catmull-Rom).
fn taps(old: u32, new: u32) -> Vec<Vec<(usize, f32)>> {
    let step = old as f32 / new as f32;
    let spread = step.max(1.0);
    let weight = |distance: f32| match distance.abs() {
        d if d < 1.0 => (1.5 * d - 2.5) * d * d + 1.0,
        d if d < 2.0 => ((-0.5 * d + 2.5) * d - 4.0) * d + 2.0,
        _ => 0.0,
    };
    let of = |i: u32| {
        let middle = (i as f32 + 0.5) * step - 0.5;
        let near = (middle - 2.0 * spread).ceil() as i32..=(middle + 2.0 * spread).floor() as i32;
        let taps: Vec<(usize, f32)> = near
            .map(|at| (at.clamp(0, old as i32 - 1) as usize, weight((at as f32 - middle) / spread)))
            .collect();
        let sum: f32 = taps.iter().map(|tap| tap.1).sum();
        taps.into_iter().map(|(at, weight)| (at, weight / sum)).collect()
    };
    (0..new).map(of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An opaque block in an empty picture of 72 pixels.
    fn block(left: u32, top: u32, width: u32, height: u32) -> Picture {
        let inside = |x, y| (left..left + width).contains(&x) && (top..top + height).contains(&y);
        let pixels =
            (0..72 * 72).flat_map(|i| if inside(i % 72, i / 72) { [90, 160, 250, 255] } else { [0; 4] });
        Picture { width: 72, height: 72, pixels: pixels.collect() }
    }

    const STAGE: Stage = Stage { cell: 81.0, icon: 48.0, icon_y: 5.25, name: 22.5, scale: 1.5 };

    /// What is seen in the cell at the end.
    fn end(picture: &Picture) -> (i32, i32, i32, i32) {
        let (steps, _) = STAGE.grow(picture);
        let last = steps.last().unwrap();
        let (left, top, right, bottom) = seen(&last.picture);
        (last.x + left as i32, last.y + top as i32, last.x + right as i32, last.y + bottom as i32)
    }

    #[test]
    fn all_grow_to_the_same_size_inside_the_cell() {
        let full = end(&block(0, 0, 72, 72));
        for other in [block(3, 3, 66, 66), block(6, 8, 60, 60), block(10, 6, 56, 56)] {
            let other = end(&other);
            for (a, b) in [(full.0, other.0), (full.1, other.1), (full.2, other.2), (full.3, other.3)] {
                assert!((a - b).abs() <= 1, "{full:?} {other:?}");
            }
        }
        assert!(full.0 > 0 && full.1 > 0 && full.2 < 81, "{full:?}");
        assert!(full.3 - full.1 >= 54, "{full:?}");
    }

    #[test]
    fn a_small_one_grows_no_more_than_it_can() {
        let (left, top, right, bottom) = end(&block(28, 28, 16, 16));
        assert_eq!((right - left, bottom - top), (16, 16));
    }

    #[test]
    fn it_grows_step_by_step() {
        let (steps, name) = STAGE.grow(&block(0, 0, 72, 72));
        assert!(steps.is_sorted_by_key(|step| step.picture.width) && steps.len() as i32 == STEPS);
        assert!(steps[0].picture.width > 48 && (1.0..5.0).contains(&name));
        assert!(name + STAGE.icon_y + STAGE.icon + STAGE.name < STAGE.cell);
        for pixel in steps[2].picture.pixels.as_chunks::<4>().0 {
            assert!(pixel[0].max(pixel[1]).max(pixel[2]) <= pixel[3]);
        }
    }
}
