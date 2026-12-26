//! What is behind a window, blurred.
//!
//! Windows can blur it too, but not where its "Transparency effects" are off:
//! there it gives a plain color, or black. So the screen is copied in the
//! moment before the window appears.

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::core::Result;

use crate::popup::Rect;

/// So many pixels of the screen are one of the picture. Blurred as it is,
/// that takes nothing from it.
const SHRINK: usize = 8;

/// How bright the glass gets at most in the dark, with the tint over it, and
/// how dark in the light, seen from white: so names can always be read, be it
/// before a white page or a black one.
const MOST: (f32, f32) = (88.0, 70.0);
/// About as bright is the tint itself.
const TINT: (f32, f32) = (38.0, 14.0);

/// What the glass is made for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Tone {
    pub dark: bool,
    /// So much the tint covers, 0 to 1.
    pub solid: f32,
}

impl Tone {
    /// Hold back what is too bright, or too dark. What is not is hardly
    /// changed, and no color is.
    fn apply(self, pixel: [u8; 3]) -> [u8; 3] {
        let (most, tint) = if self.dark { (MOST.0, TINT.0) } else { (MOST.1, TINT.1) };
        let room = ((most - self.solid * tint) / (1.0 - self.solid).max(0.01)).clamp(1.0, 255.0);
        let turn = |c: f32| if self.dark { c } else { 255.0 - c };
        let [blue, green, red] = pixel.map(|c| turn(f32::from(c)));
        let bright = 0.07 * blue + 0.72 * green + 0.21 * red;
        let less = room / (room + bright * (255.0 - room) / 255.0);
        [blue, green, red].map(|c| turn(c * less).round() as u8)
    }
}

/// A blurred part of the screen.
pub(crate) struct Frost {
    part: Rect,
    width: usize,
    height: usize,
    /// Blue, green and red of each pixel.
    pixels: Vec<[u8; 3]>,
}

impl Frost {
    /// This part of the screen, as it is now. None if it cannot be had.
    pub fn of(part: Rect, scale: f32) -> Option<Frost> {
        let (w, h) = (part.width(), part.height());
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut frost = copy(part, |pixels| Frost::shrink(part, pixels)).ok()?;
        frost.blur((2.7 * scale).round().max(1.0) as usize);
        Some(frost)
    }

    /// Each pixel is the mean of those it stands for.
    fn shrink(part: Rect, large: &[[u8; 4]]) -> Frost {
        let w = part.width() as usize;
        let mut pixels = Vec::new();
        for lines in large.chunks(w * SHRINK) {
            let mut sums = vec![[0u32; 4]; w.div_ceil(SHRINK)];
            for line in lines.chunks(w) {
                for (sum, block) in sums.iter_mut().zip(line.chunks(SHRINK)) {
                    for [blue, green, red, _] in block {
                        *sum = [
                            sum[0] + u32::from(*blue),
                            sum[1] + u32::from(*green),
                            sum[2] + u32::from(*red),
                            sum[3] + 1,
                        ];
                    }
                }
            }
            pixels.extend(
                sums.iter().map(|&[blue, green, red, many]| [blue, green, red].map(|sum| (sum / many) as u8)),
            );
        }
        let width = w.div_ceil(SHRINK);
        Frost { part, width, height: pixels.len() / width, pixels }
    }

    /// Three times the mean of what is around comes close to a true blur.
    fn blur(&mut self, radius: usize) {
        let (w, h) = (self.width, self.height);
        let mut other = vec![[0; 3]; self.pixels.len()];
        for _ in 0..3 {
            for y in 0..h {
                smear(&self.pixels, &mut other, y * w, 1, w, radius);
            }
            for x in 0..w {
                smear(&other, &mut self.pixels, x, w, h, radius);
            }
        }
    }

    /// The pixels for a window that is here, as large as they are there, one
    /// line below the other. Past an edge its color goes on.
    pub fn show(&self, at: Rect, tone: Tone) -> Vec<u32> {
        let (part, w) = (self.part, self.width);
        let small: Vec<[u8; 3]> = self.pixels.iter().map(|&pixel| tone.apply(pixel)).collect();
        // Between which two small pixels a large one lies, and how far on, of
        // 256 parts.
        let between = |at: i32, large: i32, small: usize| {
            let place =
                ((at as f32 + 0.5) * small as f32 / large as f32 - 0.5).clamp(0.0, small as f32 - 1.0);
            let first = (place as usize).min(small.saturating_sub(2));
            (first, ((place - first as f32) * 256.0) as u32)
        };
        let columns: Vec<(usize, u32)> =
            (at.left..at.right).map(|x| between(x - part.left, part.width(), w)).collect();
        let mut pixels = Vec::with_capacity(columns.len() * at.height().max(0) as usize);
        let mut line = vec![[0u32; 3]; w + 1];
        for y in at.top..at.bottom {
            let (row, down) = between(y - part.top, part.height(), self.height);
            let upper = &small[row * w..];
            let lower = &small[((row + 1) * w).min(small.len() - w)..];
            for ((mixed, upper), lower) in line.iter_mut().zip(upper).zip(lower).take(w) {
                for channel in 0..3 {
                    let (upper, lower) = (u32::from(upper[channel]), u32::from(lower[channel]));
                    mixed[channel] = upper * (256 - down) + lower * down;
                }
            }
            pixels.extend(columns.iter().map(|&(first, across)| {
                let (left, right) = (&line[first], &line[first + 1]);
                let mix = |channel: usize| (left[channel] * (256 - across) + right[channel] * across) >> 16;
                0xff00_0000 | mix(2) << 16 | mix(1) << 8 | mix(0)
            }));
        }
        pixels
    }
}

/// Give each of `len` pixels, `step` apart from `first` on, the mean of those
/// up to `radius` away in the line. Past an end that pixel goes on.
fn smear(from: &[[u8; 3]], to: &mut [[u8; 3]], first: usize, step: usize, len: usize, radius: usize) {
    let span = 2 * radius as u32 + 1;
    let at = |i: isize| first + i.clamp(0, len as isize - 1) as usize * step;
    let radius = radius as isize;
    for channel in 0..3 {
        let mut sum: u32 = (-radius..=radius).map(|i| u32::from(from[at(i)][channel])).sum();
        for i in 0..len as isize {
            to[at(i)][channel] = ((sum + span / 2) / span) as u8;
            sum =
                sum + u32::from(from[at(i + radius + 1)][channel]) - u32::from(from[at(i - radius)][channel]);
        }
    }
}

/// Copy this part of the screen and look at its pixels.
fn copy<T>(part: Rect, look: impl FnOnce(&[[u8; 4]]) -> T) -> Result<T> {
    let (w, h) = (part.width(), part.height());
    let about = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // The top row first.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: all that is made here is freed here, the bitmap after the last
    // look at its pixels, which are as many as asked for.
    unsafe {
        let screen = GetDC(None);
        let to = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(to), &about, DIB_RGB_COLORS, &mut bits, None, 0);
        let seen = bitmap.and_then(|bitmap| {
            let before = SelectObject(to, bitmap.into());
            let copied = BitBlt(to, 0, 0, w, h, Some(screen), part.left, part.top, SRCCOPY);
            let _ = GdiFlush();
            let seen = copied.map(|()| look(std::slice::from_raw_parts(bits.cast(), (w * h) as usize)));
            SelectObject(to, before);
            let _ = DeleteObject(bitmap.into());
            seen
        });
        let _ = DeleteDC(to);
        ReleaseDC(None, screen);
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changes nothing.
    const PLAIN: Tone = Tone { dark: true, solid: 1.0 };

    /// On a screen to the left of the first one; not a multiple of `SHRINK`.
    const PART: Rect = Rect { left: -100, top: -50, right: 55, bottom: 53 };

    /// Dark on the left, light on the right.
    fn halves() -> Frost {
        let line: Vec<[u8; 4]> = (-100..55).map(|x| [if x < -20 { 0 } else { 200 }; 4]).collect();
        Frost::shrink(PART, &line.repeat(103))
    }

    #[test]
    fn it_is_shrunk_and_blurred() {
        let mut frost = halves();
        assert_eq!((frost.width, frost.height, frost.pixels.len()), (20, 13, 260));
        assert_eq!((frost.pixels[9], frost.pixels[10], frost.pixels[259]), ([0; 3], [200; 3], [200; 3]));
        frost.blur(2);
        let line: Vec<u8> = frost.pixels[..20].iter().map(|p| p[0]).collect();
        assert!(line.is_sorted() && line[0] == 0 && line[19] == 200, "{line:?}");
        assert!((1..100).contains(&line[8]) && (100..200).contains(&line[11]), "{line:?}");
    }

    #[test]
    fn it_shows_where_it_was_taken() {
        let frost = halves();
        let pixels = frost.show(PART, PLAIN);
        assert_eq!(pixels.len(), 155 * 103);
        assert_eq!((pixels[0], pixels[154], pixels[155 * 103 - 1]), (0xff00_0000, 0xffc8_c8c8, 0xffc8_c8c8));
    }

    #[test]
    fn names_can_be_read_over_anything() {
        for solid in [0.1, 0.4, 0.75, 1.0] {
            let over = |dark, c: u8| {
                let tint = if dark { TINT.0 } else { 255.0 - TINT.1 };
                let shown = Tone { dark, solid }.apply([c; 3])[0];
                tint * solid + f32::from(shown) * (1.0 - solid)
            };
            let grays = || (0..=255u8).step_by(5);
            assert!(grays().all(|c| over(true, c) <= MOST.0 + 1.0), "white on {solid}");
            assert!(grays().all(|c| over(false, c) >= 254.0 - MOST.1), "black on {solid}");
            // What was brighter still is.
            assert!([true, false].iter().all(|&dark| grays().is_sorted_by_key(|c| over(dark, c) as u32)));
        }
        let [blue, green, red] = Tone { dark: true, solid: 0.4 }.apply([40, 40, 220]);
        assert!(blue == green && red > 4 * blue);
    }

    /// The launcher may be dragged anywhere, to another screen too.
    #[test]
    fn it_shows_anywhere() {
        let frost = halves();
        for (left, top) in (-400..400).step_by(37).flat_map(|x| (-300..300).step_by(41).map(move |y| (x, y)))
        {
            let pixels = frost.show(Rect { left, top, right: left + 60, bottom: top + 30 }, PLAIN);
            assert_eq!(pixels.len(), 60 * 30);
            let color = if left + 60 < -30 { Some(0xff00_0000) } else { (left > -10).then_some(0xffc8_c8c8) };
            assert!(color.is_none_or(|color| pixels.iter().all(|&p| p == color)), "{left}, {top}");
        }
        assert!(frost.show(Rect::default(), PLAIN).is_empty());
        let small = Frost::shrink(Rect { left: 0, top: 0, right: 3, bottom: 2 }, &[[9; 4]; 6]);
        assert_eq!(small.show(Rect { left: -1, top: -1, right: 4, bottom: 3 }, PLAIN), [0xff09_0909; 20]);
    }
}
