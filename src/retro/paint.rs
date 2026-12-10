//! A small antialiased rasteriser for the drawn scenes ([`super::hifi`],
//! [`super::board`], [`super::noir`]): an RGB picture, shapes given by
//! their signed distance, colour helpers, and the upload of changed
//! rectangles to a [`Surface`]'s backing pixmap.
//!
//! Everything is CPU work on plain `u32` pixels (0x00RRGGBB), so a scene
//! can be drawn and checked in a test without an X server.

use super::Surface;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat, ImageOrder};

/// A rectangle in a scene's pixels: x, y, width, height.
pub type Rect = (i32, i32, i32, i32);

/// At most this many image bytes in one PutImage request.
const MAX_IMAGE_BYTES: usize = 200_000;

/// `a` to `b` by `t` (0..1), per channel.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| -> u32 {
        let x = ((a >> shift) & 255) as f32;
        let y = ((b >> shift) & 255) as f32;
        ((x + (y - x) * t).round() as u32).min(255) << shift
    };
    ch(16) | ch(8) | ch(0)
}

/// Every channel times `k` (0..), clamped.
pub fn scale(c: u32, k: f32) -> u32 {
    let ch = |shift: u32| -> u32 {
        ((((c >> shift) & 255) as f32 * k).round().clamp(0.0, 255.0) as u32) << shift
    };
    ch(16) | ch(8) | ch(0)
}

/// Relative luminance in 0..255 (sRGB weights, no gamma).
pub fn luma(c: u32) -> f32 {
    let (r, g, b) = (
        ((c >> 16) & 255) as f32,
        ((c >> 8) & 255) as f32,
        (c & 255) as f32,
    );
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// A grey of brightness `v` (0..255).
pub fn grey(v: u8) -> u32 {
    let v = u32::from(v);
    (v << 16) | (v << 8) | v
}

/// WCAG contrast ratio of two colours.
pub fn contrast(a: u32, b: u32) -> f32 {
    fn lin(c: u32) -> f32 {
        let f = |v: u32| {
            let s = v as f32 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f((c >> 16) & 255) + 0.7152 * f((c >> 8) & 255) + 0.0722 * f(c & 255)
    }
    let (x, y) = (lin(a), lin(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The theme's accent when it reads on `background` (contrast 4.5 or
/// more), else the foreground: Niru Noir's grey focus is too dim on black.
pub fn accent(focus: u32, foreground: u32, background: u32) -> u32 {
    if contrast(focus, background) >= 4.5 {
        focus
    } else {
        foreground
    }
}

/// Smoothstep of `x` between 0 and 1.
pub fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A small deterministic hash: the same input gives the same noise, so a
/// still scene is the same picture every time (golden images).
pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// [`hash`] as 0..1.
pub fn hash01(x: u32) -> f32 {
    (hash(x) >> 8) as f32 / (1u32 << 24) as f32
}

/// Signed distance to a rounded rectangle `(x0, y0, x1, y1)`.
pub fn sd_rrect(x: f32, y: f32, r: (f32, f32, f32, f32), radius: f32) -> f32 {
    let (cx, cy) = ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
    let (hw, hh) = ((r.2 - r.0) / 2.0 - radius, (r.3 - r.1) / 2.0 - radius);
    let (qx, qy) = ((x - cx).abs() - hw, (y - cy).abs() - hh);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - radius
}

/// Signed distance to a circle.
pub fn sd_circle(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r
}

/// Signed distance to a segment of width `width`.
pub fn sd_segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32), width: f32) -> f32 {
    let (px, py) = (x - a.0, y - a.1);
    let (bx, by) = (b.0 - a.0, b.1 - a.1);
    let h = ((px * bx + py * by) / (bx * bx + by * by).max(1e-6)).clamp(0.0, 1.0);
    ((px - bx * h).powi(2) + (py - by * h).powi(2)).sqrt() - width / 2.0
}

/// Signed distance to a segment that narrows from `wa` at `a` to `wb` at
/// `b` (a needle).
pub fn sd_taper(x: f32, y: f32, a: (f32, f32), b: (f32, f32), wa: f32, wb: f32) -> f32 {
    let (px, py) = (x - a.0, y - a.1);
    let (bx, by) = (b.0 - a.0, b.1 - a.1);
    let h = ((px * bx + py * by) / (bx * bx + by * by).max(1e-6)).clamp(0.0, 1.0);
    ((px - bx * h).powi(2) + (py - by * h).powi(2)).sqrt() - (wa + (wb - wa) * h) / 2.0
}

/// An RGB picture, row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Img {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Img {
    pub fn new(w: i32, h: i32, colour: u32) -> Self {
        Self {
            w: w.max(0),
            h: h.max(0),
            px: vec![colour; (w.max(0) * h.max(0)) as usize],
        }
    }

    pub fn get(&self, x: i32, y: i32) -> u32 {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return 0;
        }
        self.px[(y * self.w + x) as usize]
    }

    pub fn set(&mut self, x: i32, y: i32, colour: u32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = colour;
        }
    }

    pub fn blend(&mut self, x: i32, y: i32, colour: u32, a: f32) {
        if a <= 0.0 || x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let at = (y * self.w + x) as usize;
        self.px[at] = if a >= 1.0 {
            colour
        } else {
            mix(self.px[at], colour, a)
        };
    }

    /// A shape given by its signed distance in pixels (negative inside)
    /// over the box `(x0, y0, x1, y1)`, in `colour(x, y)` at `alpha`.
    pub fn shape(
        &mut self,
        bbox: (f32, f32, f32, f32),
        sd: impl Fn(f32, f32) -> f32,
        colour: impl Fn(f32, f32) -> u32,
        alpha: f32,
    ) {
        let x0 = (bbox.0.floor() as i32 - 1).max(0);
        let y0 = (bbox.1.floor() as i32 - 1).max(0);
        let x1 = (bbox.2.ceil() as i32 + 1).min(self.w);
        let y1 = (bbox.3.ceil() as i32 + 1).min(self.h);
        for y in y0..y1 {
            for x in x0..x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let a = (0.5 - sd(fx, fy)).clamp(0.0, 1.0) * alpha;
                if a > 0.0 {
                    self.blend(x, y, colour(fx, fy), a);
                }
            }
        }
    }

    /// A soft glow: `colour` at `alpha` where the distance is negative,
    /// fading out over `soft` pixels outside.
    pub fn glow(
        &mut self,
        bbox: (f32, f32, f32, f32),
        sd: impl Fn(f32, f32) -> f32,
        colour: u32,
        alpha: f32,
        soft: f32,
    ) {
        let soft = soft.max(0.5);
        let x0 = ((bbox.0 - soft).floor() as i32).max(0);
        let y0 = ((bbox.1 - soft).floor() as i32).max(0);
        let x1 = ((bbox.2 + soft).ceil() as i32).min(self.w);
        let y1 = ((bbox.3 + soft).ceil() as i32).min(self.h);
        for y in y0..y1 {
            for x in x0..x1 {
                let d = sd(x as f32 + 0.5, y as f32 + 0.5);
                let a = (1.0 - d.max(0.0) / soft).clamp(0.0, 1.0);
                if a > 0.0 {
                    self.blend(x, y, colour, a * a * alpha);
                }
            }
        }
    }

    /// Fill a rectangle with `colour(x, y)`.
    pub fn fill(&mut self, r: Rect, colour: impl Fn(i32, i32) -> u32) {
        let (x0, y0) = (r.0.max(0), r.1.max(0));
        let (x1, y1) = ((r.0 + r.2).min(self.w), (r.1 + r.3).min(self.h));
        for y in y0..y1 {
            for x in x0..x1 {
                self.px[(y * self.w + x) as usize] = colour(x, y);
            }
        }
    }

    /// The pixels of `r`, row by row (outside the picture: 0).
    pub fn crop(&self, r: Rect) -> Vec<u32> {
        let (x0, y0, w, h) = r;
        let mut out = Vec::with_capacity((w.max(0) * h.max(0)) as usize);
        for y in y0..y0 + h {
            if y < 0 || y >= self.h || x0 < 0 || x0 + w > self.w {
                for x in x0..x0 + w {
                    out.push(self.get(x, y));
                }
                continue;
            }
            let at = (y * self.w + x0) as usize;
            out.extend_from_slice(&self.px[at..at + w as usize]);
        }
        out
    }

    /// Copy `src` (`r`'s size, row by row) into `r`.
    pub fn paste(&mut self, r: Rect, src: &[u32]) {
        let (x0, y0, w, h) = r;
        for row in 0..h {
            let y = y0 + row;
            if y < 0 || y >= self.h {
                continue;
            }
            for col in 0..w {
                let x = x0 + col;
                if x >= 0 && x < self.w {
                    self.px[(y * self.w + x) as usize] = src[(row * w + col) as usize];
                }
            }
        }
    }

    /// The picture as a binary PPM (for previews and tests).
    pub fn ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.w, self.h).into_bytes();
        for p in &self.px {
            out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
        }
        out
    }
}

/// The union of two rectangles (an empty one counts as nothing).
pub fn union(a: Rect, b: Rect) -> Rect {
    if a.2 <= 0 || a.3 <= 0 {
        return b;
    }
    if b.2 <= 0 || b.3 <= 0 {
        return a;
    }
    let x0 = a.0.min(b.0);
    let y0 = a.1.min(b.1);
    let x1 = (a.0 + a.2).max(b.0 + b.2);
    let y1 = (a.1 + a.3).max(b.1 + b.3);
    (x0, y0, x1 - x0, y1 - y0)
}

/// `r` clipped to a `w` x `h` picture.
pub fn clip(r: Rect, w: i32, h: i32) -> Rect {
    let x0 = r.0.clamp(0, w);
    let y0 = r.1.clamp(0, h);
    let x1 = (r.0 + r.2).clamp(0, w);
    let y1 = (r.1 + r.3).clamp(0, h);
    (x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
}

/// Put the rectangles `rects` of `img` on the surface's backing pixmap,
/// the picture's top left at `(x, y)`. Returns the screen rectangles put.
pub fn put<S: Surface>(
    s: &S,
    x: i32,
    y: i32,
    img: &Img,
    rects: &[Rect],
) -> super::Result<Vec<Rect>> {
    let c = s.conn();
    let big_endian = c.setup().image_byte_order == ImageOrder::MSB_FIRST;
    let mut drawn = Vec::new();
    for &r in rects {
        let (rx, ry, rw, rh) = clip(r, img.w, img.h);
        if rw <= 0 || rh <= 0 {
            continue;
        }
        let step = (MAX_IMAGE_BYTES / (rw as usize * 4)).max(1) as i32;
        let mut row = ry;
        let mut bytes = Vec::with_capacity(rw as usize * step as usize * 4);
        while row < ry + rh {
            let end = (row + step).min(ry + rh);
            bytes.clear();
            for yy in row..end {
                let at = (yy * img.w + rx) as usize;
                for p in &img.px[at..at + rw as usize] {
                    bytes.extend_from_slice(&if big_endian {
                        p.to_be_bytes()
                    } else {
                        p.to_le_bytes()
                    });
                }
            }
            c.put_image(
                ImageFormat::Z_PIXMAP,
                s.back(),
                s.gc(),
                rw.clamp(0, i32::from(u16::MAX)) as u16,
                (end - row).clamp(0, i32::from(u16::MAX)) as u16,
                clamp16(x + rx),
                clamp16(y + row),
                0,
                s.depth(),
                &bytes,
            )?;
            row = end;
        }
        drawn.push((x + rx, y + ry, rw, rh));
    }
    Ok(drawn)
}

/// An `i32` as an X coordinate.
pub fn clamp16(v: i32) -> i16 {
    v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

/// Where a scene of `uw` x `uh` units goes on one monitor `(x, y, w, h)`
/// with room for a prompt block of `block` pixels under it (none for 0):
/// top left and pixels per unit (at most `max_scale`), and the top and
/// bottom of the room for the prompt. `None` for a monitor too small.
pub fn arrange(
    area: (i32, i32, i32, i32),
    uw: f32,
    uh: f32,
    block: i32,
    max_scale: f32,
) -> (Option<(i32, i32, f32)>, i32, i32) {
    let (x, y, w, h) = (area.0, area.1, area.2.max(1), area.3.max(1));
    let margin = (h * 3 / 100).max(4);
    let room_h = if block > 0 {
        h - block - 3 * margin
    } else {
        h - 2 * margin
    };
    let room_w = w * 94 / 100;
    let s = (room_w as f32 / uw).min(room_h as f32 / uh).min(max_scale);
    let sh = (uh * s).ceil() as i32;
    let sw = (uw * s).ceil() as i32;
    if s < 0.18 {
        return (None, y + margin, y + h - margin);
    }
    let top = if block > 0 {
        let total = sh + margin + block;
        y + ((h - total) / 2).max(margin)
    } else {
        y + (h - sh) / 2
    };
    (
        Some((x + (w - sw) / 2, top, s)),
        top + sh + margin,
        y + h - margin,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_and_scale() {
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 0x808080);
        assert_eq!(mix(0x102030, 0x405060, 0.0), 0x102030);
        assert_eq!(mix(0x102030, 0x405060, 1.0), 0x405060);
        assert_eq!(scale(0x808080, 2.0), 0xffffff);
        assert_eq!(grey(0x12), 0x121212);
    }

    #[test]
    fn accent_falls_back_on_a_dim_focus() {
        assert_eq!(accent(0x5a5a60, 0xe5e5e5, 0), 0xe5e5e5);
        assert_eq!(accent(0x88c0d0, 0xeceff4, 0x000000), 0x88c0d0);
    }

    #[test]
    fn shapes_are_antialiased_and_clipped() {
        let mut img = Img::new(20, 20, 0);
        img.shape(
            (-5.0, -5.0, 30.0, 30.0),
            |x, y| sd_circle(x, y, 10.0, 10.0, 5.0),
            |_, _| 0xffffff,
            1.0,
        );
        assert_eq!(img.get(10, 10), 0xffffff);
        assert_eq!(img.get(0, 0), 0);
        // An edge pixel is in between.
        let edge = (0..20).map(|x| img.get(x, 10)).find(|p| *p != 0).unwrap();
        assert!(edge != 0xffffff || img.get(4, 10) == 0);
    }

    #[test]
    fn crop_and_paste_round_trip() {
        let mut img = Img::new(8, 6, 0);
        img.fill((2, 1, 3, 2), |x, y| (x * 16 + y) as u32);
        let part = img.crop((1, 0, 5, 4));
        let mut other = Img::new(8, 6, 0);
        other.paste((1, 0, 5, 4), &part);
        assert_eq!(img, other);
        assert_eq!(union((0, 0, 2, 2), (3, 3, 1, 1)), (0, 0, 4, 4));
        assert_eq!(clip((-2, -2, 5, 5), 4, 4), (0, 0, 3, 3));
    }

    #[test]
    fn arrange_keeps_room_for_the_prompt() {
        for (w, h) in [(1920, 1080), (1366, 768), (3840, 2160), (1280, 1024)] {
            let block = h / 4;
            let (place, top, bottom) = arrange((0, 0, w, h), 1000.0, 700.0, block, 1.4);
            let (x, y, s) = place.unwrap();
            assert!(x >= 0 && y >= 0);
            assert!(y + (700.0 * s).ceil() as i32 <= top);
            assert!(bottom - top >= block);
            assert!(s <= 1.4);
        }
        assert!(arrange((0, 0, 120, 90), 1000.0, 700.0, 60, 1.4).0.is_none());
    }
}
