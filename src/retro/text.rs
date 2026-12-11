//! The X11 text renderer of NIRULOCK and NIRUSCREENSAVER: one font at one
//! size, glyph coverage masks rasterised once and blended against the
//! background on upload (`put_image` into the backing pixmap), or blended
//! into an RGB picture ([`TextRenderer::composite`],
//! [`TextRenderer::blend_into`]).
//!
//! It came from the `core.rs` of both programs, which carried copies.

use ab_glyph::{Font, ScaleFont};
use x11rb::{protocol::xproto::*, rust_connection::RustConnection};

/// Text height and glyph cache for one font at one size.
///
/// This is the same technique as NIRUBAR's renderer: rasterise each glyph once
/// into a coverage mask, then blend it against the background on upload. X11
/// has no alpha blending in CopyArea, so pre-blending is the only way to get
/// antialiased text without a compositor.
pub struct TextRenderer {
    font: ab_glyph::FontArc,
    size: f32,
    line_height: i16,
    masks: std::collections::HashMap<char, Mask>,
    image_byte_order: ImageOrder,
}

#[derive(Clone)]
struct Mask {
    width: u16,
    height: u16,
    x: i16,
    y: i16,
    coverage: Vec<u8>,
}

impl TextRenderer {
    pub fn new(
        font_path: &str,
        size: f32,
        setup: &x11rb::protocol::xproto::Setup,
    ) -> super::Result<Self> {
        let bytes = std::fs::read(font_path)?;
        let font =
            ab_glyph::FontArc::try_from_vec(bytes).map_err(|_| "cannot parse the font file")?;
        let line_height = {
            let scaled = font.as_scaled(ab_glyph::PxScale::from(size));
            scaled.height().ceil() as i16
        };
        Ok(Self {
            font,
            size,
            line_height,
            masks: std::collections::HashMap::new(),
            image_byte_order: setup.image_byte_order,
        })
    }

    pub fn line_height(&self) -> i16 {
        self.line_height
    }

    /// A separate glyph cache at another size, sharing the loaded font bytes.
    pub fn at_size(&self, size: f32) -> Self {
        Self {
            font: self.font.clone(),
            size,
            line_height: self
                .font
                .as_scaled(ab_glyph::PxScale::from(size))
                .height()
                .ceil() as i16,
            masks: std::collections::HashMap::new(),
            image_byte_order: self.image_byte_order,
        }
    }

    /// True when the font has a glyph for `ch` (not the missing-glyph box).
    pub fn has_glyph(&self, ch: char) -> bool {
        self.font.glyph_id(ch).0 != 0
    }

    /// Blend `text` in `fg` into a `0xRRGGBB` buffer `width` pixels wide,
    /// pen starting at `left`, baseline at `baseline`. For text over a
    /// picture, where there is no single background colour to blend against.
    pub fn composite(
        &mut self,
        buf: &mut [u32],
        width: usize,
        left: i32,
        baseline: i32,
        text: &str,
        fg: u32,
    ) {
        if width == 0 {
            return;
        }
        let height = buf.len() / width;
        let (fr, fgc, fb) = split(fg);
        for (ch, pen) in self.pens(text) {
            let mask = self.mask(ch);
            let x0 = left + pen + i32::from(mask.x);
            let y0 = baseline + i32::from(mask.y);
            for my in 0..usize::from(mask.height) {
                let y = y0 + my as i32;
                if y < 0 || y as usize >= height {
                    continue;
                }
                for mx in 0..usize::from(mask.width) {
                    let x = x0 + mx as i32;
                    if x < 0 || x as usize >= width {
                        continue;
                    }
                    let a = u32::from(mask.coverage[my * usize::from(mask.width) + mx]);
                    if a == 0 {
                        continue;
                    }
                    let at = y as usize * width + x as usize;
                    let (br, bgc, bb) = split(buf[at]);
                    let mix = |f: u32, b: u32| ((f * a + b * (255 - a)) / 255) & 255;
                    buf[at] = (mix(fr, br) << 16) | (mix(fgc, bgc) << 8) | mix(fb, bb);
                }
            }
        }
    }

    /// Ascent above the baseline, in whole pixels.
    pub fn ascent(&self) -> i16 {
        self.font
            .as_scaled(ab_glyph::PxScale::from(self.size))
            .ascent()
            .ceil() as i16
    }

    /// Descent below the baseline, in whole pixels (positive).
    pub fn descent(&self) -> i16 {
        (-self
            .font
            .as_scaled(ab_glyph::PxScale::from(self.size))
            .descent())
        .ceil() as i16
    }

    /// Where each glyph's pen starts, relative to the start of the line, in
    /// whole pixels. The pen moves by the exact (fractional) advances and
    /// kerning and is rounded per glyph, so the drawn line is exactly as
    /// wide as [`TextRenderer::width`] says; rounding every advance up made
    /// long lines drift right of their measured centre.
    fn pens(&self, text: &str) -> Vec<(char, i32)> {
        text.chars().zip(self.pen_offsets(text)).collect()
    }

    /// Where the pen stands before each character of `text` and after the
    /// last one: `text.chars().count() + 1` positions in whole pixels,
    /// relative to the start of the line. These are exactly the positions
    /// [`TextRenderer::draw_left`] draws at, so one character drawn alone at
    /// `left + pens[i]` lands on the same pixels as when the whole line is
    /// drawn from `left`. Code that types a line one character at a time,
    /// or puts a cursor in a column, must place cells with these, never with
    /// a column times [`TextRenderer::width`] of one character (that rounds
    /// every advance up and drifts right along the line).
    pub fn pen_offsets(&self, text: &str) -> Vec<i32> {
        let scaled = self.font.as_scaled(ab_glyph::PxScale::from(self.size));
        let mut pen = 0.0f32;
        let mut previous = None;
        let mut out = Vec::with_capacity(text.len() + 1);
        for ch in text.chars() {
            let id = self.font.glyph_id(ch);
            if let Some(previous) = previous {
                pen += scaled.kern(previous, id);
            }
            out.push(pen.round() as i32);
            pen += scaled.h_advance(id);
            previous = Some(id);
        }
        out.push(pen.round() as i32);
        out
    }

    /// The pen before character `index` of `text` (after the last one when
    /// `index` is the length or more), as in [`TextRenderer::pen_offsets`].
    pub fn pen_x(&self, text: &str, index: usize) -> i32 {
        let pens = self.pen_offsets(text);
        pens[index.min(pens.len() - 1)]
    }

    /// Width of a string, using the font's advances and kerning.
    pub fn width(&self, text: &str) -> i16 {
        let scaled = self.font.as_scaled(ab_glyph::PxScale::from(self.size));
        let mut total = 0.0f32;
        let mut previous = None;
        for ch in text.chars() {
            let id = self.font.glyph_id(ch);
            if let Some(previous) = previous {
                total += scaled.kern(previous, id);
            }
            total += scaled.h_advance(id);
            previous = Some(id);
        }
        total.ceil().clamp(0.0, f32::from(i16::MAX)) as i16
    }

    /// The inked box of `text` drawn from pen 0 on baseline 0:
    /// `(left, top, right, bottom)` in pixels, top negative above the
    /// baseline. `None` for text without ink (empty or only spaces).
    /// Centring on this box, not on the advance width, keeps lines with a
    /// trailing space ("password: ") or wide side bearings optically centred.
    pub fn ink(&mut self, text: &str) -> Option<(i32, i32, i32, i32)> {
        let mut out: Option<(i32, i32, i32, i32)> = None;
        for (ch, pen) in self.pens(text) {
            let mask = self.mask(ch);
            if mask.width == 0 || mask.height == 0 {
                continue;
            }
            let left = pen + i32::from(mask.x);
            let top = i32::from(mask.y);
            let right = left + i32::from(mask.width);
            let bottom = top + i32::from(mask.height);
            out = Some(match out {
                None => (left, top, right, bottom),
                Some((l, t, r, b)) => (l.min(left), t.min(top), r.max(right), b.max(bottom)),
            });
        }
        out
    }

    /// The left pen position that centres the ink of `text` on `centre_x`.
    pub fn centred_left(&mut self, centre_x: i16, text: &str) -> i16 {
        let offset = match self.ink(text) {
            Some((left, _, right, _)) => (left + right) / 2,
            None => i32::from(self.width(text)) / 2,
        };
        (i32::from(centre_x) - offset).clamp(i16::MIN as i32, i16::MAX as i32) as i16
    }

    /// Draw text with its ink centred on `centre_x`, baseline at `baseline`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_centred(
        &mut self,
        c: &RustConnection,
        gc: Gcontext,
        target: Drawable,
        depth: u8,
        centre_x: i16,
        baseline: i16,
        text: &str,
        fg: u32,
        bg: u32,
    ) -> super::Result<()> {
        let left = self.centred_left(centre_x, text);
        self.draw_left(c, gc, target, depth, left, baseline, text, fg, bg)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_left(
        &mut self,
        c: &RustConnection,
        gc: Gcontext,
        target: Drawable,
        depth: u8,
        left_x: i16,
        baseline: i16,
        text: &str,
        fg: u32,
        bg: u32,
    ) -> super::Result<()> {
        for (ch, pen) in self.pens(text) {
            let mask = self.mask(ch);
            let x = (i32::from(left_x) + pen).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            self.blend(c, gc, target, depth, &mask, x, baseline, fg, bg)?;
        }
        Ok(())
    }

    /// Blend `text` into an RGB picture (`w` pixels wide, row by row) over
    /// what is already there, pen from `left`, baseline at `baseline`, with
    /// `alpha` (0..1) of `fg`. `spacing` pixels go between letters. Pixels
    /// outside the picture are skipped. Returns the pen after the text.
    #[allow(clippy::too_many_arguments)]
    pub fn blend_into(
        &mut self,
        px: &mut [u32],
        w: i32,
        left: f32,
        baseline: i32,
        text: &str,
        fg: u32,
        alpha: f32,
        spacing: f32,
    ) -> f32 {
        let h = if w > 0 { px.len() as i32 / w } else { 0 };
        let mut pen = left;
        for (k, (ch, offset)) in self.pens(text).into_iter().enumerate() {
            let mask = self.mask(ch);
            let x0 = (left + offset as f32 + k as f32 * spacing).round() as i32 + i32::from(mask.x);
            let y0 = baseline + i32::from(mask.y);
            for my in 0..i32::from(mask.height) {
                let y = y0 + my;
                if y < 0 || y >= h {
                    continue;
                }
                for mx in 0..i32::from(mask.width) {
                    let x = x0 + mx;
                    if x < 0 || x >= w {
                        continue;
                    }
                    let a = mask.coverage[(my * i32::from(mask.width) + mx) as usize];
                    if a == 0 {
                        continue;
                    }
                    let at = (y * w + x) as usize;
                    px[at] = mix(px[at], fg, f32::from(a) / 255.0 * alpha);
                }
            }
            pen = left + offset as f32 + k as f32 * spacing;
        }
        if let Some(last) = text.chars().last() {
            let scaled = self.font.as_scaled(ab_glyph::PxScale::from(self.size));
            pen += scaled.h_advance(self.font.glyph_id(last)) + spacing;
        }
        pen
    }

    /// The width of `text` with `spacing` pixels between letters.
    pub fn spaced_width(&self, text: &str, spacing: f32) -> f32 {
        let n = text.chars().count();
        f32::from(self.width(text)) + spacing * n.saturating_sub(1) as f32
    }

    fn mask(&mut self, ch: char) -> Mask {
        if let Some(m) = self.masks.get(&ch) {
            return m.clone();
        }
        let id = self.font.glyph_id(ch);
        let glyph = id.with_scale_and_position(self.size, ab_glyph::point(0.0, 0.0));
        let mut out = Mask {
            width: 0,
            height: 0,
            x: 0,
            y: 0,
            coverage: Vec::new(),
        };
        if let Some(outline) = self.font.outline_glyph(glyph) {
            let b = outline.px_bounds();
            let w = b.width().ceil() as u16;
            let h = b.height().ceil() as u16;
            if w > 0 && h > 0 {
                let mut coverage = vec![0u8; usize::from(w) * usize::from(h)];
                outline.draw(|gx, gy, cov| {
                    let px = gx as usize;
                    let py = gy as usize;
                    if px < usize::from(w) && py < usize::from(h) {
                        coverage[py * usize::from(w) + px] =
                            (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                });
                out = Mask {
                    width: w,
                    height: h,
                    x: b.min.x.floor() as i16,
                    y: b.min.y.floor() as i16,
                    coverage,
                };
            }
        }
        self.masks.insert(ch, out.clone());
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn blend(
        &self,
        c: &RustConnection,
        gc: Gcontext,
        target: Drawable,
        depth: u8,
        mask: &Mask,
        pen: i16,
        baseline: i16,
        fg: u32,
        bg: u32,
    ) -> super::Result<()> {
        if mask.width == 0 || mask.height == 0 {
            return Ok(());
        }
        let (fr, fgc, fb) = split(fg);
        let (br, bgc, bb) = split(bg);
        let pixels: Vec<u32> = mask
            .coverage
            .iter()
            .map(|&a| {
                if a == 0 {
                    return bg;
                }
                let a = u32::from(a);
                let mix = |f: u32, b: u32| ((f * a + b * (255 - a)) / 255) & 255;
                (mix(fr, br) << 16) | (mix(fgc, bgc) << 8) | mix(fb, bb)
            })
            .collect();
        let bytes: Vec<u8> = pixels
            .iter()
            .flat_map(|p| {
                if self.image_byte_order == ImageOrder::MSB_FIRST {
                    p.to_be_bytes()
                } else {
                    p.to_le_bytes()
                }
            })
            .collect();
        // A single glyph is small; one upload is enough.
        c.put_image(
            ImageFormat::Z_PIXMAP,
            target,
            gc,
            mask.width,
            mask.height,
            pen.saturating_add(mask.x),
            baseline.saturating_add(mask.y),
            0,
            depth,
            &bytes,
        )?;
        Ok(())
    }
}

fn split(colour: u32) -> (u32, u32, u32) {
    ((colour >> 16) & 255, (colour >> 8) & 255, colour & 255)
}

/// `a` towards `b` by `t` (0..1), per channel, rounded.
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let f = |c: u32, s: u32| ((c >> s) & 255) as f32;
    let c = |v: f32| v.round().clamp(0.0, 255.0) as u32;
    let ch = |s: u32| c(f(a, s) + (f(b, s) - f(a, s)) * t);
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONO: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf";

    /// A renderer without an X server (the byte order only matters on
    /// upload). None when the test font is not installed.
    fn renderer(size: f32) -> Option<TextRenderer> {
        let bytes = std::fs::read(MONO).ok()?;
        Some(TextRenderer {
            font: ab_glyph::FontArc::try_from_vec(bytes).ok()?,
            size,
            line_height: 0,
            masks: std::collections::HashMap::new(),
            image_byte_order: ImageOrder::LSB_FIRST,
        })
    }

    #[test]
    fn pen_offsets_are_the_positions_a_whole_line_is_drawn_at() {
        let Some(r) = renderer(37.7) else {
            eprintln!("skipped: {MONO} is not installed");
            return;
        };
        let row = "##    ##  ####  #######   ##    ##  ##    ##";
        let pens = r.pen_offsets(row);
        assert_eq!(pens.len(), row.chars().count() + 1);
        let drawn: Vec<i32> = r.pens(row).into_iter().map(|(_, p)| p).collect();
        assert_eq!(&pens[..pens.len() - 1], drawn.as_slice());
        // A prefix has the same pens: typing a row and drawing it agree.
        assert_eq!(r.pen_offsets(&row[..9])[..9], pens[..9]);
        // The end is the measured width, give or take the rounding.
        assert!((i32::from(r.width(row)) - pens[pens.len() - 1]).abs() <= 1);
        // A column times the rounded-up width of one `#` drifts right; the
        // pens do not.
        let ceiled = i32::from(r.width("#")) * 43;
        assert!(ceiled > pens[43], "{ceiled} vs {}", pens[43]);
        assert_eq!(r.pen_x(row, 43), pens[43]);
        assert_eq!(r.pen_x(row, 999), pens[44]);
        assert_eq!(r.pen_offsets(""), vec![0]);
    }

    #[test]
    fn split_channels() {
        assert_eq!(split(0x0f10ff), (0x0f, 0x10, 0xff));
    }

    #[test]
    fn mix_goes_from_a_to_b() {
        assert_eq!(mix(0x000000, 0xffffff, 0.0), 0x000000);
        assert_eq!(mix(0x000000, 0xffffff, 1.0), 0xffffff);
        assert_eq!(mix(0x000000, 0xff8040, 0.5), 0x804020);
        assert_eq!(mix(0x102030, 0xffffff, 2.0), 0xffffff);
    }
}
