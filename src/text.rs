//! Text with the suite's monospace font. Glyph coverage masks are cached per
//! (character, size), so each distinct character is rasterised once. The
//! font file is mapped, not read: only the pages of the glyphs in use ever
//! become resident (a Nerd Font is several megabytes).
//!
//! The ways to lay out a string, from the cheapest:
//!
//! | Function | Pen | Glyphs at | Kerning | Returns |
//! | --- | --- | --- | --- | --- |
//! | [`Text::draw`] | whole pixel, top of the line | whole pixels | no | width, rounded up |
//! | [`Text::draw_with`] | as `draw`, into a callback | whole pixels | no | width, rounded up |
//! | [`Text::draw_at`] | fractional, baseline | whole pixels | no | advance, unrounded |
//! | [`Text::draw_subpixel`] | fractional, fractional baseline | sixteenths of a pixel both ways | no | advance, unrounded |
//! | [`Text::draw_subpixel_with`] | as `draw_subpixel`, into a callback | sixteenths of a pixel both ways | no | advance, unrounded |
//! | [`Text::draw_precise`] | fractional, fractional baseline, into a callback | exact, nothing cached | yes | advance, unrounded |
//!
//! The first five take a [`Size`] (whole-pixel metrics, cached masks) and
//! use the symbol fallback font; [`Text::width`] and [`Text::advance`]
//! measure them. [`Text::draw_precise`] and [`Text::width_precise`] take
//! the size in pixels and use the main font only, for the few words of an
//! overlay. [`Text::metrics`] gives the unrounded vertical metrics.
//!
//! An app that blends text itself takes the same cached masks with
//! [`Text::glyph`] and measures ink with [`Text::ink_width`]. Characters the
//! font lacks come from the suite's symbol fonts, another fallback font
//! ([`Text::with_symbols`]) or none ([`Text::without_symbols`]);
//! [`Text::has`] tells whether a character can be drawn, [`Text::covers`]
//! whether the font itself has it.
use crate::canvas::Canvas;
use ab_glyph::{point, Font, FontArc, FontRef, PxScale, ScaleFont};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// A small multiplicative hasher: the keys are (char, size) pairs and
/// SipHash would cost more than the lookups themselves.
#[derive(Default)]
pub struct FastHash(u64);

impl Hasher for FastHash {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(*b as u64);
        }
    }
    fn write_u32(&mut self, v: u32) {
        self.write_u64(v as u64);
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

type Map<K, V> = HashMap<K, V, BuildHasherDefault<FastHash>>;

struct Mask {
    w: i32,
    h: i32,
    x: i32,
    y: i32,
    coverage: Vec<u8>,
}

/// Direct tables for the ASCII characters of one size (no hashing).
struct Ascii {
    px: u32,
    adv: [f32; 128],
    masks: Vec<Option<Option<Mask>>>,
}

pub struct Text {
    ascii: Vec<Ascii>,
    font: FontArc,
    fallback: Option<Option<FontArc>>,
    /// Nirufont Icons, for an icon (Supplementary Private Use Area-B) the
    /// main font lacks: a user's own monospace, or the old fonts when
    /// Nirufont is not installed. Loaded at the first such icon; `Some(None)`
    /// when no installed font has the icons.
    icons: Option<Option<FontArc>>,
    /// The fc-match pattern and files of the fallback font
    /// ([`Text::with_symbols`]); `None` is the suite's symbol fonts.
    symbols: Option<(String, Vec<String>)>,
    masks: Map<(char, u32), Option<Mask>>,
    advances: Map<(char, u32), f32>,
    /// Masks rasterised at a fraction of a pixel ([`Text::draw_subpixel`]):
    /// (character, size, sixteenths of a pixel).
    sub: Map<(char, u32, u8), Option<Mask>>,
}

/// The vertical metrics of one size, unrounded ([`Text::metrics`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    /// Above the baseline (positive).
    pub ascent: f32,
    /// Below the baseline (negative, as `ab_glyph` gives it).
    pub descent: f32,
    /// The extra space between lines.
    pub line_gap: f32,
}

/// A glyph's coverage mask from [`Text::glyph`]: `w` x `h` bytes, row by
/// row, with its top left corner at (`x`, `y`) from the pen on the
/// baseline.
#[derive(Clone, Copy, Debug)]
pub struct Glyph<'a> {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub coverage: &'a [u8],
}

/// One size of the font: metrics in whole pixels.
#[derive(Clone, Copy, Debug)]
pub struct Size {
    pub px: f32,
    pub ascent: i32,
    pub height: i32,
}

impl Text {
    pub fn new(font_path: Option<&str>) -> Result<Self, String> {
        Ok(Self {
            font: load_font(font_path, MONO)?,
            fallback: None,
            icons: None,
            symbols: None,
            ascii: Vec::new(),
            masks: Map::default(),
            advances: Map::default(),
            sub: Map::default(),
        })
    }

    /// Another font than the suite's: the first answer of `fc-match` for
    /// `pattern` (cached like the monospace font's), else the first of
    /// `files` that loads, else DejaVu Sans Mono. NIRUEDITVIEW draws the
    /// text it puts on PDFs in a sans-serif font with Helvetica's measures.
    pub fn matching(pattern: &str, files: &[&str]) -> Result<Self, String> {
        Ok(Self {
            font: load_font_from(None, pattern, files)?,
            fallback: None,
            icons: None,
            symbols: None,
            ascii: Vec::new(),
            masks: Map::default(),
            advances: Map::default(),
            sub: Map::default(),
        })
    }

    /// Another fallback font for the characters the font lacks than the
    /// suite's symbol fonts: the first answer of `fc-match` for `pattern`
    /// (cached like the main font's), else the first of `files` that
    /// loads. It is still loaded only when a character first needs it.
    /// NIRUBAR draws its icons from a Nerd Font symbols package.
    pub fn with_symbols(mut self, pattern: &str, files: &[&str]) -> Self {
        self.symbols = Some((
            pattern.to_string(),
            files.iter().map(|f| f.to_string()).collect(),
        ));
        self.fallback = None;
        self
    }

    /// No fallback font: a character the font lacks is drawn as the font's
    /// own missing-glyph box, [`Text::has`] is false for it and `fc-match`
    /// is never run for one: an app that only ever loaded one font
    /// (NIRUNOTIFY), or must not start other programs (NIRULOGIN).
    pub fn without_symbols(mut self) -> Self {
        self.symbols = None;
        self.fallback = Some(None);
        self.icons = Some(None);
        self
    }

    /// The cached coverage mask of `c` at `size` (rasterised on first use,
    /// from the fallback font when the font lacks `c`), placed relative to
    /// the pen on the baseline; `None` for a glyph without ink such as a
    /// space. For an app that blends text itself, such as NIRUBAR, which
    /// uploads each glyph to an X pixmap over a known background.
    pub fn glyph(&mut self, c: char, size: Size) -> Option<Glyph<'_>> {
        let m = if (c as u32) < 128 {
            let slot = self.slot(size);
            let ci = c as usize;
            if self.ascii[slot].masks[ci].is_none() {
                let m = self.rasterise(c, size.px);
                self.ascii[slot].masks[ci] = Some(m);
            }
            self.ascii[slot].masks[ci].as_ref()?.as_ref()?
        } else {
            let key = (c, size.px.to_bits());
            if !self.masks.contains_key(&key) {
                let m = self.rasterise(c, size.px);
                self.masks.insert(key, m);
            }
            self.masks.get(&key)?.as_ref()?
        };
        Some(Glyph {
            x: m.x,
            y: m.y,
            w: m.w,
            h: m.h,
            coverage: &m.coverage,
        })
    }

    /// The exact width of the ink of `c` at `size` (its outline's bounds,
    /// not rounded), 0 for a glyph without ink: how wide an icon really
    /// is against the advance of a cell.
    pub fn ink_width(&mut self, c: char, size: Size) -> f32 {
        let f = self.font_for(c);
        let glyph = f.glyph_id(c).with_scale(PxScale::from(size.px));
        f.outline_glyph(glyph)
            .map(|o| o.px_bounds().width())
            .unwrap_or(0.0)
    }

    pub fn size(&self, px: f32) -> Size {
        let s = self.font.as_scaled(PxScale::from(px));
        Size {
            px,
            ascent: s.ascent().ceil() as i32,
            height: s.height().ceil() as i32,
        }
    }

    /// True when the font, or the symbol font it falls back to, has a
    /// glyph for `c`: a symbol such as a check mark can fall back to plain
    /// text on a font without it.
    pub fn has(&mut self, c: char) -> bool {
        self.font_for(c).glyph_id(c).0 != 0
    }

    /// `icon` when it can be drawn (from the font, or from Nirufont Icons
    /// when the font lacks it), else `fallback`: an app asks for a Nirufont
    /// icon and keeps its old glyph or letter for a computer without
    /// Nirufont.
    pub fn icon_or(&mut self, icon: char, fallback: char) -> char {
        if self.has(icon) {
            icon
        } else {
            fallback
        }
    }

    /// True when the main font is a Nirufont with the icons merged in
    /// (Nirufont Mono or Sans): icons sit on the text's own grid.
    pub fn is_nirufont(&self) -> bool {
        self.font.glyph_id('\u{100000}').0 != 0
    }

    /// True when the font itself, not its symbol fallback, has a glyph for
    /// `c` (see [`Text::has`]): an app whose text grid is the monospace
    /// font's picks a plain character over a symbol from the wider
    /// fallback (NIRULAUNCHER's recent-row mark).
    pub fn covers(&self, c: char) -> bool {
        self.font.glyph_id(c).0 != 0
    }

    /// The vertical metrics of the main font at `px` pixels, unrounded
    /// ([`Size`] has them rounded up to whole pixels).
    pub fn metrics(&self, px: f32) -> Metrics {
        let s = self.font.as_scaled(PxScale::from(px));
        Metrics {
            ascent: s.ascent(),
            descent: s.descent(),
            line_gap: s.line_gap(),
        }
    }

    /// The width of `s` laid out like [`Text::draw_precise`].
    pub fn width_precise(&self, s: &str, px: f32) -> f32 {
        let scaled = self.font.as_scaled(PxScale::from(px));
        let mut w = 0.0;
        let mut last = None;
        for c in s.chars() {
            let id = scaled.glyph_id(c);
            if let Some(prev) = last {
                w += scaled.kern(prev, id);
            }
            w += scaled.h_advance(id);
            last = Some(id);
        }
        w
    }

    /// Lay out `s` the precise way: with kerning, every glyph outlined at
    /// its exact fractional position and nothing cached, in the main font
    /// only. For the few words of an overlay or a notice; `put(x, y,
    /// coverage)` gets every covered pixel. Returns the width.
    pub fn draw_precise(
        &self,
        x: f32,
        baseline: f32,
        s: &str,
        px: f32,
        mut put: impl FnMut(i32, i32, f32),
    ) -> f32 {
        let scaled = self.font.as_scaled(PxScale::from(px));
        let mut pen = x;
        let mut last = None;
        for c in s.chars() {
            let id = scaled.glyph_id(c);
            if let Some(prev) = last {
                pen += scaled.kern(prev, id);
            }
            let glyph = id.with_scale_and_position(px, point(pen, baseline));
            if let Some(outline) = self.font.outline_glyph(glyph) {
                let b = outline.px_bounds();
                outline.draw(|gx, gy, cov| {
                    put(b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, cov)
                });
            }
            pen += scaled.h_advance(id);
            last = Some(id);
        }
        pen - x
    }

    fn font_for(&mut self, c: char) -> FontArc {
        if self.font.glyph_id(c).0 != 0 || c.is_ascii() {
            return self.font.clone();
        }
        if is_nirufont_icon(c) {
            let icons = self.icons.get_or_insert_with(load_icons).clone();
            if let Some(f) = icons.filter(|f| f.glyph_id(c).0 != 0) {
                return f;
            }
        }
        let fb = self
            .fallback
            .get_or_insert_with(|| match &self.symbols {
                Some((pattern, files)) => {
                    let files: Vec<&str> = files.iter().map(String::as_str).collect();
                    load_font_from(None, pattern, &files).ok()
                }
                None => load_font(None, SYMBOLS).ok(),
            })
            .clone();
        match fb {
            Some(f) if f.glyph_id(c).0 != 0 => f,
            _ => self.font.clone(),
        }
    }

    fn slot(&mut self, size: Size) -> usize {
        let bits = size.px.to_bits();
        if let Some(i) = self.ascii.iter().position(|a| a.px == bits) {
            return i;
        }
        let mut a = Ascii {
            px: bits,
            adv: [0.0; 128],
            masks: (0..128).map(|_| None).collect(),
        };
        let s = self.font.as_scaled(PxScale::from(size.px));
        for (i, v) in a.adv.iter_mut().enumerate() {
            *v = s.h_advance(self.font.glyph_id(i as u8 as char));
        }
        self.ascii.push(a);
        self.ascii.len() - 1
    }

    pub fn advance(&mut self, c: char, size: Size) -> f32 {
        if (c as u32) < 128 {
            let i = self.slot(size);
            return self.ascii[i].adv[c as usize];
        }
        let key = (c, size.px.to_bits());
        if let Some(a) = self.advances.get(&key) {
            return *a;
        }
        let f = self.font_for(c);
        let s = f.as_scaled(PxScale::from(size.px));
        let a = s.h_advance(f.glyph_id(c));
        self.advances.insert(key, a);
        a
    }

    pub fn width(&mut self, s: &str, size: Size) -> i32 {
        let slot = self.slot(size);
        let mut w = 0.0f32;
        for c in s.chars() {
            w += if (c as u32) < 128 {
                self.ascii[slot].adv[c as usize]
            } else {
                self.advance(c, size)
            };
        }
        w.ceil() as i32
    }

    /// The byte offset in `s` nearest to `x` pixels from its start: where
    /// a click in a text field puts the cursor.
    pub fn offset_at(&mut self, s: &str, size: Size, x: i32) -> usize {
        let mut w = 0.0;
        for (i, c) in s.char_indices() {
            let a = self.advance(c, size);
            if x as f32 <= w + a / 2.0 {
                return i;
            }
            w += a;
        }
        s.len()
    }

    /// The byte offset of the character under `x` pixels from the start
    /// of `s` (its length past the end): what a double-click is on.
    pub fn char_at(&mut self, s: &str, size: Size, x: i32) -> usize {
        let mut w = 0.0;
        for (i, c) in s.char_indices() {
            w += self.advance(c, size);
            if (x as f32) < w {
                return i;
            }
        }
        s.len()
    }

    /// The longest prefix of `s` that fits `max` pixels, with "…" when cut.
    pub fn ellipsize(&mut self, s: &str, size: Size, max: i32) -> String {
        if self.width(s, size) <= max {
            return s.to_string();
        }
        let dots = self.advance('…', size);
        let mut out = String::new();
        let mut w = 0.0;
        for c in s.chars() {
            let a = self.advance(c, size);
            if (w + a + dots).ceil() as i32 > max {
                break;
            }
            w += a;
            out.push(c);
        }
        out.push('…');
        out
    }

    /// Break running text into lines of at most `max` pixels: at spaces
    /// when possible, inside a word only when the word alone is too wide.
    /// A newline always starts a new line.
    pub fn wrap(&mut self, s: &str, size: Size, max: i32) -> Vec<String> {
        let mut out = Vec::new();
        for para in s.split('\n') {
            let mut line = String::new();
            let mut w = 0.0f32;
            for word in para.split_inclusive(' ') {
                let ww: f32 = word.chars().map(|c| self.advance(c, size)).sum();
                let trimmed: f32 = word
                    .trim_end_matches(' ')
                    .chars()
                    .map(|c| self.advance(c, size))
                    .sum();
                if (w + trimmed).ceil() as i32 <= max
                    || line.is_empty() && trimmed.ceil() as i32 <= max
                {
                    line.push_str(word);
                    w += ww;
                    continue;
                }
                if !line.is_empty() {
                    out.push(line.trim_end().to_string());
                    line = String::new();
                    w = 0.0;
                }
                if trimmed.ceil() as i32 <= max {
                    line.push_str(word);
                    w = ww;
                    continue;
                }
                // A word longer than the line: cut it by characters.
                for c in word.chars() {
                    let a = self.advance(c, size);
                    if (w + a).ceil() as i32 > max && !line.is_empty() {
                        out.push(std::mem::take(&mut line));
                        w = 0.0;
                    }
                    line.push(c);
                    w += a;
                }
            }
            out.push(line.trim_end().to_string());
        }
        out
    }

    /// Draw `s` with its baseline at `y + size.ascent`. Returns the width.
    pub fn draw(
        &mut self,
        cv: &mut Canvas,
        x: i32,
        y: i32,
        s: &str,
        size: Size,
        color: u32,
    ) -> i32 {
        self.draw_at(cv, x as f32, y + size.ascent, s, size, color)
            .ceil() as i32
    }

    /// Like [`Text::draw`], with the pen starting at a fractional `x` and
    /// the baseline given: text laid out in logical points and scaled by
    /// a HiDPI factor. Returns the advance, unrounded.
    pub fn draw_at(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        base: i32,
        s: &str,
        size: Size,
        color: u32,
    ) -> f32 {
        let mut pen = x;
        let slot = self.slot(size);
        for c in s.chars() {
            if (c as u32) < 128 {
                let ci = c as usize;
                if self.ascii[slot].masks[ci].is_none() {
                    let m = self.rasterise(c, size.px);
                    self.ascii[slot].masks[ci] = Some(m);
                }
                let a = &self.ascii[slot];
                if let Some(Some(m)) = &a.masks[ci] {
                    cv.mask(
                        pen.round() as i32 + m.x,
                        base + m.y,
                        m.w,
                        m.h,
                        &m.coverage,
                        color,
                    );
                }
                pen += a.adv[ci];
                continue;
            }
            let key = (c, size.px.to_bits());
            if !self.masks.contains_key(&key) {
                let m = self.rasterise(c, size.px);
                self.masks.insert(key, m);
            }
            if let Some(Some(m)) = self.masks.get(&key) {
                cv.mask(
                    pen.round() as i32 + m.x,
                    base + m.y,
                    m.w,
                    m.h,
                    &m.coverage,
                    color,
                );
            }
            pen += self.advance(c, size);
        }
        pen - x
    }

    /// Lay out `s` like [`Text::draw`] (baseline at `y + size.ascent`) but
    /// hand every covered pixel to `put(x, y, coverage)` instead of a
    /// canvas: text drawn into a picture of the app's own. Returns the
    /// width.
    pub fn draw_with(
        &mut self,
        x: i32,
        y: i32,
        s: &str,
        size: Size,
        mut put: impl FnMut(i32, i32, u8),
    ) -> i32 {
        let mut pen = x as f32;
        let base = y + size.ascent;
        for c in s.chars() {
            let key = (c, size.px.to_bits());
            if !self.masks.contains_key(&key) {
                let m = self.rasterise(c, size.px);
                self.masks.insert(key, m);
            }
            if let Some(Some(m)) = self.masks.get(&key) {
                let (gx, gy) = (pen.round() as i32 + m.x, base + m.y);
                for my in 0..m.h {
                    for mx in 0..m.w {
                        let cov = m.coverage[(my * m.w + mx) as usize];
                        if cov != 0 {
                            put(gx + mx, gy + my, cov);
                        }
                    }
                }
            }
            pen += self.advance(c, size);
        }
        (pen - x as f32).ceil() as i32
    }

    /// Like [`Text::draw_at`], but the pen at (`x`, `baseline`) and each
    /// glyph on it are placed to a sixteenth of a pixel both ways instead
    /// of whole pixels: the look of a program that rasterised whole
    /// strings with `ab_glyph` (NIRUDISPLAY). The masks are cached per
    /// character, size and sixteenth across and down. Returns the advance,
    /// unrounded (its [`f32::ceil`] is [`Text::width`]).
    pub fn draw_subpixel(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        baseline: f32,
        s: &str,
        size: Size,
        color: u32,
    ) -> f32 {
        self.subpixel(x, baseline, s, size, |gx, gy, m| {
            cv.mask(gx, gy, m.w, m.h, &m.coverage, color)
        })
    }

    /// [`Text::draw_subpixel`] into a callback: every covered pixel goes to
    /// `put(x, y, coverage)` like [`Text::draw_with`], for a program that
    /// puts text on a picture of its own (NIRULOGIN). Returns the advance,
    /// unrounded.
    pub fn draw_subpixel_with(
        &mut self,
        x: f32,
        baseline: f32,
        s: &str,
        size: Size,
        mut put: impl FnMut(i32, i32, u8),
    ) -> f32 {
        self.subpixel(x, baseline, s, size, |gx, gy, m| {
            for my in 0..m.h {
                for mx in 0..m.w {
                    let cov = m.coverage[(my * m.w + mx) as usize];
                    if cov != 0 {
                        put(gx + mx, gy + my, cov);
                    }
                }
            }
        })
    }

    /// The layout of both subpixel functions: each glyph's mask and where
    /// its top left corner goes. The pen counts from the whole pixel at or
    /// left of `x`, so a string looks the same wherever it starts, and a
    /// whole `x` and `baseline` put the first glyph where `draw` would.
    fn subpixel(
        &mut self,
        x: f32,
        baseline: f32,
        s: &str,
        size: Size,
        mut each: impl FnMut(i32, i32, &Mask),
    ) -> f32 {
        let sixteenths = |v: f32| {
            let whole = v.floor();
            let step = ((v - whole) * 16.0).round() as i32;
            if step >= 16 {
                (whole as i32 + 1, 0)
            } else {
                (whole as i32, step)
            }
        };
        let (base, down) = sixteenths(baseline);
        let x0 = x.floor();
        let start = x - x0;
        let x0 = x0 as i32;
        let mut pen = start;
        for c in s.chars() {
            let (at, step) = sixteenths(pen);
            // Steps across in the low four bits, down in the high four.
            let key = (c, size.px.to_bits(), (step | down << 4) as u8);
            if !self.sub.contains_key(&key) {
                if self.sub.len() >= SUB_CACHE {
                    // A bound on memory: odd sizes (an overlay fitted to
                    // a screen) must not grow it without end.
                    self.sub.clear();
                }
                let m = self.rasterise_at(c, size.px, step as f32 / 16.0, down as f32 / 16.0);
                self.sub.insert(key, m);
            }
            if let Some(Some(m)) = self.sub.get(&key) {
                each(x0 + at + m.x, base + m.y, m);
            }
            pen += self.advance(c, size);
        }
        pen - start
    }

    fn rasterise(&mut self, c: char, px: f32) -> Option<Mask> {
        self.rasterise_at(c, px, 0.0, 0.0)
    }

    fn rasterise_at(&mut self, c: char, px: f32, dx: f32, dy: f32) -> Option<Mask> {
        if c == ' ' {
            return None;
        }
        let f = self.font_for(c);
        let glyph = f
            .glyph_id(c)
            .with_scale_and_position(PxScale::from(px), point(dx, dy));
        let outline = f.outline_glyph(glyph)?;
        let b = outline.px_bounds();
        let (w, h) = (b.width().ceil() as i32, b.height().ceil() as i32);
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut coverage = vec![0u8; (w * h) as usize];
        outline.draw(|gx, gy, v| {
            let i = (gy as i32 * w + gx as i32) as usize;
            if i < coverage.len() {
                coverage[i] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        });
        Some(Mask {
            w,
            h,
            x: b.min.x.floor() as i32,
            y: b.min.y.floor() as i32,
            coverage,
        })
    }
}

/// The most subpixel masks kept ([`Text::draw_subpixel`]).
const SUB_CACHE: usize = 8192;

/// The suite's monospace font: Nirufont Mono, else the fonts before it
/// (JetBrains Mono with or without the Nerd Font symbols, DejaVu Sans Mono),
/// so a computer without Nirufont still has a monospace.
pub(crate) const MONO: &str =
    "Nirufont Mono,JetBrainsMono Nerd Font,JetBrains Mono,DejaVu Sans Mono:style=Regular";
const SYMBOLS: &str = "DejaVu Sans,Noto Sans Symbols2,Noto Sans";
/// The icon font of Nirufont, for icons the main font lacks.
pub(crate) const ICONS: &str = "Nirufont Icons:style=Outline";

/// True for a codepoint of Nirufont's icon range: Supplementary Private Use
/// Area-B, Outline from U+100000, Solid at the same codepoint + 0x8000.
pub fn is_nirufont_icon(c: char) -> bool {
    (0x10_0000..=0x10_FFFD).contains(&u32::from(c))
}

/// Nirufont Icons, when fontconfig has it: the font fc-match answers must
/// really hold the icons (its NIRUX logo, U+100000), since fc-match always
/// answers with some font.
fn load_icons() -> Option<FontArc> {
    load_font(None, ICONS)
        .ok()
        .filter(|f| f.glyph_id('\u{100000}').0 != 0)
}

/// Map a font file read-only for the life of the program. A file already
/// mapped (the same device, inode, size and change time) is not mapped
/// again: a program that builds a new [`Text`] at every theme or config
/// reload, such as NIRUBAR, keeps one mapping per font instead of one more
/// at each reload.
fn map_font(p: &str) -> Result<FontArc, String> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;
    type Mapped = Vec<((u64, u64, u64, i64), &'static [u8])>;
    static MAPPED: std::sync::Mutex<Mapped> = std::sync::Mutex::new(Vec::new());
    let f = std::fs::File::open(p).map_err(|e| format!("font {p}: {e}"))?;
    let meta = f.metadata().map_err(|e| format!("font {p}: {e}"))?;
    let len = meta.len() as usize;
    if len == 0 {
        return Err(format!("font {p}: empty"));
    }
    let id = (meta.dev(), meta.ino(), meta.len(), meta.ctime());
    let mut mapped = MAPPED.lock().unwrap_or_else(|e| e.into_inner());
    let bytes = match mapped.iter().find(|(k, _)| *k == id) {
        Some((_, bytes)) => *bytes,
        None => {
            let addr = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    len,
                    libc::PROT_READ,
                    libc::MAP_PRIVATE,
                    f.as_raw_fd(),
                    0,
                )
            };
            if addr == libc::MAP_FAILED {
                return Err(format!("font {p}: cannot map"));
            }
            // SAFETY: the mapping is never unmapped (a theme font change
            // maps the new file and leaves the old pages for the kernel to
            // drop).
            let bytes: &'static [u8] =
                unsafe { std::slice::from_raw_parts(addr as *const u8, len) };
            mapped.push((id, bytes));
            bytes
        }
    };
    drop(mapped);
    let font = FontRef::try_from_slice(bytes).map_err(|e| format!("font {p}: {e}"))?;
    Ok(FontArc::new(font))
}

fn load_font(path: Option<&str>, pattern: &str) -> Result<FontArc, String> {
    load_font_from(path, pattern, &[])
}

/// True when the cached `fc-match` answer at `cache` is newer than every
/// fontconfig cache folder: installing or removing a font (a package's
/// `fc-cache` run, or fontconfig noticing a new font folder) changes one
/// of them, and the next start asks `fc-match` again. Two or three
/// `stat` calls.
fn fresh(cache: &std::path::Path) -> bool {
    let user = match std::env::var_os("XDG_CACHE_HOME") {
        Some(v) if std::path::Path::new(&v).is_absolute() => std::path::PathBuf::from(v),
        _ => crate::theme::home().join(".cache"),
    }
    .join("fontconfig");
    fresh_against(
        cache,
        &[
            user.as_path(),
            std::path::Path::new("/var/cache/fontconfig"),
            std::path::Path::new("/usr/lib/fontconfig/cache"),
        ],
    )
}

fn fresh_against(cache: &std::path::Path, dirs: &[&std::path::Path]) -> bool {
    let mtime = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let Some(own) = mtime(cache) else {
        return false;
    };
    dirs.iter().filter_map(|d| mtime(d)).all(|t| t <= own)
}

fn load_font_from(path: Option<&str>, pattern: &str, files: &[&str]) -> Result<FontArc, String> {
    if let Some(p) = path {
        return map_font(p);
    }
    let mut tried = Vec::new();
    // fc-match costs a few milliseconds at every start; its answer is kept
    // in the cache and used while the file exists and fontconfig has not
    // rebuilt its own caches since (a font installed later is found).
    let cache = crate::app::cache_dir().join(format!(
        "font-{}.txt",
        pattern
            .bytes()
            .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32))
    ));
    if fresh(&cache) {
        if let Ok(p) = std::fs::read_to_string(&cache) {
            if let Ok(f) = map_font(p.trim()) {
                return Ok(f);
            }
        }
    }
    if let Ok(out) = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", pattern])
        .output()
    {
        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && !p.is_empty() {
            if let Ok(f) = map_font(&p) {
                let _ = crate::app::write_atomic(&cache, p.as_bytes());
                return Ok(f);
            }
            tried.push(p);
        }
    }
    for p in files.iter().copied().chain([
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/usr/share/fonts/dejavu/DejaVuSansMono.ttf",
    ]) {
        if let Ok(f) = map_font(p) {
            return Ok(f);
        }
        tried.push(p.to_string());
    }
    Err(format!("no usable font (tried {})", tried.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEJAVU: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf";

    #[test]
    fn subpixel_text_starts_like_whole_pixel_text_and_is_as_wide() {
        if !std::path::Path::new(DEJAVU).exists() {
            return;
        }
        let mut t = Text::new(Some(DEJAVU)).unwrap();
        let size = t.size(13.0);
        assert!(t.has('a') && t.has('\u{2713}'));
        let m = t.metrics(size.px);
        assert!(m.descent < 0.0 && m.ascent.ceil() as i32 == size.ascent);
        let (mut a, mut b) = (Canvas::new(80, 20), Canvas::new(80, 20));
        let wa = t.draw(&mut a, 2, 1, "H", size, 0xffffff);
        let wb = t.draw_subpixel(&mut b, 2.0, (1 + size.ascent) as f32, "H", size, 0xffffff);
        assert_eq!(wa, wb.ceil() as i32);
        // One glyph at the pen's start: the same pixels either way.
        assert_eq!(a.pixels(), b.pixels());
        // A string: the second glyph sits at a fraction of a pixel, so the
        // pictures differ, but both have ink and the same width.
        let (mut a, mut b) = (Canvas::new(80, 20), Canvas::new(80, 20));
        let wa = t.draw(&mut a, 2, 1, "HH", size, 0xffffff);
        let wb = t.draw_subpixel(&mut b, 2.0, (1 + size.ascent) as f32, "HH", size, 0xffffff);
        assert_eq!(wa, wb.ceil() as i32);
        assert!(b.pixels().iter().any(|p| *p != 0));
        assert_ne!(a.pixels(), b.pixels());
        // A fractional start: the same advance, a picture shifted by less
        // than a pixel (not the whole-pixel one, not empty).
        let mut c = Canvas::new(80, 20);
        let wc = t.draw_subpixel(&mut c, 2.5, (1 + size.ascent) as f32, "HH", size, 0xffffff);
        assert_eq!(wb, wc);
        assert_ne!(b.pixels(), c.pixels());
        assert!(c.pixels().iter().any(|p| *p != 0));
        // draw_at from a whole x is draw.
        let mut d = Canvas::new(80, 20);
        let wd = t.draw_at(&mut d, 2.0, 1 + size.ascent, "HH", size, 0xffffff);
        assert_eq!(wa, wd.ceil() as i32);
        assert_eq!(a.pixels(), d.pixels());
    }

    #[test]
    fn glyph_masks_are_the_ones_draw_uses() {
        if !std::path::Path::new(DEJAVU).exists() {
            return;
        }
        let mut t = Text::new(Some(DEJAVU)).unwrap();
        let size = t.size(15.0);
        assert!(t.glyph(' ', size).is_none());
        for c in ['M', 'g', '\u{e9}'] {
            let g = t.glyph(c, size).unwrap();
            assert_eq!(g.coverage.len(), (g.w * g.h) as usize);
            assert!(g.coverage.iter().any(|v| *v != 0));
            // The same pixels draw puts down at the pen.
            let mut cv = Canvas::new(40, 40);
            let (x, y) = (10, 5);
            t.draw(&mut cv, x, y, &c.to_string(), size, 0xffffff);
            let g = t.glyph(c, size).unwrap();
            let gw = g.w;
            let (gx, gy) = (x + g.x, y + size.ascent + g.y);
            let px = cv.pixels();
            let ink = |xx: i32, yy: i32| px[(yy * 40 + xx) as usize] & 0xff;
            for my in 0..g.h {
                for mx in 0..g.w {
                    assert_eq!(
                        ink(gx + mx, gy + my),
                        u32::from(g.coverage[(my * g.w + mx) as usize])
                    );
                }
            }
            let ink = t.ink_width(c, size);
            assert!(ink > 0.0 && ink.ceil() as i32 <= gw + 1);
        }
        assert_eq!(t.ink_width(' ', size), 0.0);
    }

    #[test]
    fn another_symbol_font_is_used_for_what_the_font_lacks() {
        if !std::path::Path::new(DEJAVU).exists() {
            return;
        }
        let sans = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf";
        if !std::path::Path::new(sans).exists() {
            return;
        }
        crate::app::init("nirukit-test");
        let mut t = Text::new(Some(DEJAVU))
            .unwrap()
            .with_symbols("DejaVu Sans", &[sans]);
        // U+4DC0 (a hexagram) is in DejaVu Sans, not in DejaVu Sans Mono.
        assert!(t.has('\u{4dc0}'));
        assert!(t.glyph('\u{4dc0}', t.size(15.0)).is_some());
        let mut t = Text::new(Some(DEJAVU)).unwrap().without_symbols();
        assert!(!t.has('\u{4dc0}') && t.has('a'));
    }

    #[test]
    fn nirufont_icons_fill_in_for_a_font_without_them() {
        assert!(is_nirufont_icon('\u{100000}') && is_nirufont_icon('\u{108100}'));
        assert!(!is_nirufont_icon('\u{f240}') && !is_nirufont_icon('a'));
        if !std::path::Path::new(DEJAVU).exists() {
            return;
        }
        crate::app::init("nirukit-test");
        let mut t = Text::new(Some(DEJAVU)).unwrap();
        assert!(!t.is_nirufont());
        // With Nirufont installed the icon comes from Nirufont Icons; without
        // it the fallback character is chosen.
        let icon = t.icon_or(crate::icons::BATTERY_60, 'B');
        match load_icons() {
            Some(_) => {
                assert_eq!(icon, crate::icons::BATTERY_60);
                let solid = crate::icons::solid(crate::icons::BATTERY_60);
                assert!(t.has(solid) && t.glyph(solid, t.size(15.0)).is_some());
            }
            None => assert_eq!(icon, 'B'),
        }
        let mut t = Text::new(Some(DEJAVU)).unwrap().without_symbols();
        assert_eq!(t.icon_or(crate::icons::BATTERY_60, 'B'), 'B');
    }

    #[test]
    fn a_font_file_is_mapped_once() {
        if !std::path::Path::new(DEJAVU).exists() {
            return;
        }
        let maps = || {
            std::fs::read_to_string("/proc/self/maps")
                .unwrap_or_default()
                .lines()
                .filter(|l| l.ends_with("DejaVuSansMono.ttf"))
                .count()
        };
        let _a = Text::new(Some(DEJAVU)).unwrap();
        let before = maps();
        for _ in 0..5 {
            let _b = Text::new(Some(DEJAVU)).unwrap();
        }
        assert_eq!(maps(), before);
    }

    #[test]
    fn a_cached_font_answer_is_stale_after_fontconfig_changes() {
        let d = std::env::temp_dir().join(format!("nirukit-fresh-{}", std::process::id()));
        let fc = d.join("fontconfig");
        std::fs::create_dir_all(&fc).unwrap();
        let cache = d.join("font.txt");
        assert!(!fresh_against(&cache, &[&fc]));
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&cache, "x").unwrap();
        assert!(fresh_against(&cache, &[&fc, &d.join("missing")]));
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(fc.join("new-cache"), "x").unwrap();
        assert!(!fresh_against(&cache, &[&fc]));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn subpixel_text_both_ways_is_the_exact_outline_at_sixteenths() {
        if !std::path::Path::new(DEJAVU).exists() {
            return;
        }
        let mut t = Text::new(Some(DEJAVU)).unwrap().without_symbols();
        let size = t.size(17.0);
        let m = t.metrics(size.px);
        assert!(m.ascent > 0.0 && m.descent < 0.0 && m.line_gap >= 0.0);
        let collect = |t: &mut Text, x: f32, b: f32, s: &str| {
            let mut v = Vec::new();
            let w = t.draw_subpixel_with(x, b, s, size, |x, y, c| v.push((x, y, c)));
            v.sort();
            (v, w)
        };
        // Whole pixels: what draw_with puts down for one glyph (draw_with
        // rounds the pen of the next one to a whole pixel).
        let (got, _) = collect(&mut t, 3.0, 20.0, "g");
        let mut want = Vec::new();
        t.draw_with(3, 20 - size.ascent, "g", size, |x, y, c| {
            want.push((x, y, c))
        });
        want.sort();
        assert_eq!(got, want);
        let (_, w) = collect(&mut t, 3.5, 20.0, "Hg");
        assert!((w - (t.advance('H', size) + t.advance('g', size))).abs() < 1e-4);
        // A pen at sixteenths each way: each glyph is the outline put
        // exactly there.
        let (got, _) = collect(&mut t, 3.25, 20.5625, "a");
        let font = load_font(Some(DEJAVU), MONO).unwrap();
        let glyph = font
            .glyph_id('a')
            .with_scale_and_position(PxScale::from(17.0), point(3.25, 20.5625));
        let outline = font.outline_glyph(glyph).unwrap();
        let b = outline.px_bounds();
        let mut want = Vec::new();
        outline.draw(|x, y, c| {
            let c = (c * 255.0).round().clamp(0.0, 255.0) as u8;
            if c != 0 {
                want.push((b.min.x as i32 + x as i32, b.min.y as i32 + y as i32, c));
            }
        });
        want.sort();
        assert_eq!(got, want);
        // Without a fallback a missing character is the font's own box.
        assert!(!t.has('\u{1f600}'));
    }

    #[test]
    fn subpixel_into_a_canvas_and_a_callback_agree() {
        if !std::path::Path::new(DEJAVU).exists() {
            return;
        }
        let mut t = Text::new(Some(DEJAVU)).unwrap();
        let size = t.size(13.0);
        for (x, b) in [(2.0, 14.0), (2.25, 14.0), (3.5, 14.4375)] {
            let mut a = Canvas::new(80, 24);
            let wa = t.draw_subpixel(&mut a, x, b, "Hg", size, 0xffffff);
            let mut c = Canvas::new(80, 24);
            let wc = t.draw_subpixel_with(x, b, "Hg", size, |px, py, cov| {
                c.mask(px, py, 1, 1, &[cov], 0xffffff)
            });
            assert_eq!(wa, wc);
            assert_eq!(a.pixels(), c.pixels());
        }
    }

    #[test]
    fn a_glyph_mask_is_what_draw_puts_down() {
        if !std::path::Path::new(DEJAVU).exists() {
            return;
        }
        let mut t = Text::new(Some(DEJAVU)).unwrap();
        let size = t.size(15.0);
        assert!(t.glyph(' ', size).is_none());
        for c in ['H', 'g', '\u{00e5}'] {
            let mut a = Canvas::new(40, 30);
            t.draw(&mut a, 5, 3, &c.to_string(), size, 0xffffff);
            let g = t.glyph(c, size).unwrap();
            let mut b = Canvas::new(40, 30);
            b.mask(
                5 + g.x,
                3 + size.ascent + g.y,
                g.w,
                g.h,
                g.coverage,
                0xffffff,
            );
            assert_eq!(a.pixels(), b.pixels(), "{c}");
        }
        // The font's own glyphs, not the symbol fallback's.
        assert!(t.covers('M') && t.covers('\u{00e5}'));
        assert!(!t.covers('\u{1f600}'));
    }
}
