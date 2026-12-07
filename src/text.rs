//! Text with the suite's monospace font. Glyph coverage masks are cached per
//! (character, size), so each distinct character is rasterised once. The
//! font file is mapped, not read: only the pages of the glyphs in use ever
//! become resident (a Nerd Font is several megabytes).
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
    masks: Map<(char, u32), Option<Mask>>,
    advances: Map<(char, u32), f32>,
    /// Masks rasterised at a fraction of a pixel ([`Text::draw_subpixel`]):
    /// (character, size, sixteenths of a pixel).
    sub: Map<(char, u32, u8), Option<Mask>>,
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
            ascii: Vec::new(),
            masks: Map::default(),
            advances: Map::default(),
            sub: Map::default(),
        })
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

    /// True when the font itself, not its symbol fallback, has a glyph for
    /// `c` (see [`Text::has`]): an app whose text grid is the monospace
    /// font's picks a plain character over a symbol from the wider
    /// fallback (NIRULAUNCHER's recent-row mark).
    pub fn covers(&self, c: char) -> bool {
        self.font.glyph_id(c).0 != 0
    }

    pub fn size(&self, px: f32) -> Size {
        let s = self.font.as_scaled(PxScale::from(px));
        Size {
            px,
            ascent: s.ascent().ceil() as i32,
            height: s.height().ceil() as i32,
        }
    }

    /// How far the font reaches below the baseline at `size`, in pixels
    /// (negative, as `ab_glyph` gives it).
    pub fn descent(&self, size: Size) -> f32 {
        self.font.as_scaled(PxScale::from(size.px)).descent()
    }

    /// The font's vertical metrics at `size`, unrounded: ascent, descent
    /// (negative) and line gap, as `ab_glyph` gives them. For an app that
    /// lays out in fractions of a pixel (NIRULOGIN's banner cells).
    pub fn v_metrics(&self, size: Size) -> (f32, f32, f32) {
        let s = self.font.as_scaled(PxScale::from(size.px));
        (s.ascent(), s.descent(), s.line_gap())
    }

    /// No symbol fallback: a character the font lacks is drawn as the
    /// font's own missing-glyph box, and `fc-match` is never run for one.
    /// For a program that must not start other programs, such as the
    /// login greeter, and draws only the font it was given.
    pub fn without_fallback(mut self) -> Self {
        self.fallback = Some(None);
        self
    }

    /// True when the font, or the symbol font it falls back to, has a
    /// glyph for `c`: a symbol such as a check mark can fall back to plain
    /// text on a font without it.
    pub fn has(&mut self, c: char) -> bool {
        self.font_for(c).glyph_id(c).0 != 0
    }

    fn font_for(&mut self, c: char) -> FontArc {
        if self.font.glyph_id(c).0 != 0 || c.is_ascii() {
            return self.font.clone();
        }
        let fb = self
            .fallback
            .get_or_insert_with(|| load_font(None, SYMBOLS).ok())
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
        let mut pen = x as f32;
        let base = y + size.ascent;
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
        (pen - x as f32).ceil() as i32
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

    /// Lay out `s` like [`Text::draw`] (baseline at `y + size.ascent`) but
    /// put each glyph at its exact pen position, to a sixteenth of a pixel,
    /// instead of rounding it to a whole pixel: the look of a program that
    /// rasterised whole strings with `ab_glyph` (NIRUDISPLAY). The masks
    /// are cached per character, size and sixteenth. Returns the width.
    pub fn draw_subpixel(
        &mut self,
        cv: &mut Canvas,
        x: i32,
        y: i32,
        s: &str,
        size: Size,
        color: u32,
    ) -> i32 {
        let mut pen = 0.0f32;
        let base = y + size.ascent;
        for c in s.chars() {
            let whole = pen.floor();
            let mut step = ((pen - whole) * 16.0).round() as i32;
            let mut at = whole as i32;
            if step >= 16 {
                at += 1;
                step = 0;
            }
            let key = (c, size.px.to_bits(), step as u8);
            if !self.sub.contains_key(&key) {
                if self.sub.len() >= SUB_CACHE {
                    // A bound on memory: odd sizes (an overlay fitted to
                    // a screen) must not grow it without end.
                    self.sub.clear();
                }
                let m = self.rasterise_at(c, size.px, step as f32 / 16.0, 0.0);
                self.sub.insert(key, m);
            }
            if let Some(Some(m)) = self.sub.get(&key) {
                cv.mask(x + at + m.x, base + m.y, m.w, m.h, &m.coverage, color);
            }
            pen += self.advance(c, size);
        }
        pen.ceil() as i32
    }

    /// Lay out `s` from a pen at (`x`, `baseline`), both in fractions of a
    /// pixel, like [`Text::draw_subpixel`] but also a fraction of a pixel
    /// down, and hand every covered pixel to `put(x, y, coverage)` like
    /// [`Text::draw_with`]: the look of a program that put each `ab_glyph`
    /// outline at its exact position on a picture of its own (NIRULOGIN).
    /// Masks are cached per character, size and sixteenth of a pixel each
    /// way. Returns the advance, unrounded.
    pub fn draw_subpixel_with(
        &mut self,
        x: f32,
        baseline: f32,
        s: &str,
        size: Size,
        mut put: impl FnMut(i32, i32, u8),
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
        let mut pen = x;
        for c in s.chars() {
            let (at, step) = sixteenths(pen);
            // The display branch's keys are the steps across (0 to 15);
            // the steps down take the high four bits.
            let key = (c, size.px.to_bits(), (step | down << 4) as u8);
            if !self.sub.contains_key(&key) {
                if self.sub.len() >= SUB_CACHE {
                    self.sub.clear();
                }
                let m = self.rasterise_at(c, size.px, step as f32 / 16.0, down as f32 / 16.0);
                self.sub.insert(key, m);
            }
            if let Some(Some(m)) = self.sub.get(&key) {
                let (gx, gy) = (at + m.x, base + m.y);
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
        pen - x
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

const MONO: &str = "JetBrainsMono Nerd Font,JetBrains Mono,DejaVu Sans Mono:style=Regular";
const SYMBOLS: &str = "DejaVu Sans,Noto Sans Symbols2,Noto Sans";

/// Map a font file read-only for the life of the program.
fn map_font(p: &str) -> Result<FontArc, String> {
    use std::os::fd::AsRawFd;
    let f = std::fs::File::open(p).map_err(|e| format!("font {p}: {e}"))?;
    let len = f.metadata().map_err(|e| format!("font {p}: {e}"))?.len() as usize;
    if len == 0 {
        return Err(format!("font {p}: empty"));
    }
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
    // SAFETY: the mapping is never unmapped (a theme font change maps the
    // new file and leaves the old pages for the kernel to drop).
    let bytes: &'static [u8] = unsafe { std::slice::from_raw_parts(addr as *const u8, len) };
    let font = FontRef::try_from_slice(bytes).map_err(|e| format!("font {p}: {e}"))?;
    Ok(FontArc::new(font))
}

fn load_font(path: Option<&str>, pattern: &str) -> Result<FontArc, String> {
    load_font_from(path, pattern, &[])
}

fn load_font_from(path: Option<&str>, pattern: &str, files: &[&str]) -> Result<FontArc, String> {
    if let Some(p) = path {
        return map_font(p);
    }
    let mut tried = Vec::new();
    // fc-match costs a few milliseconds at every start; its answer is kept
    // in the cache and used while the file exists.
    let cache = crate::app::cache_dir().join(format!(
        "font-{}.txt",
        pattern
            .bytes()
            .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32))
    ));
    if let Ok(p) = std::fs::read_to_string(&cache) {
        if let Ok(f) = map_font(p.trim()) {
            return Ok(f);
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
        assert!(t.descent(size) < 0.0);
        let (mut a, mut b) = (Canvas::new(80, 20), Canvas::new(80, 20));
        let wa = t.draw(&mut a, 2, 1, "H", size, 0xffffff);
        let wb = t.draw_subpixel(&mut b, 2, 1, "H", size, 0xffffff);
        assert_eq!(wa, wb);
        // One glyph at the pen's start: the same pixels either way.
        assert_eq!(a.pixels(), b.pixels());
        // A string: the second glyph sits at a fraction of a pixel, so the
        // pictures differ, but both have ink and the same width.
        let (mut a, mut b) = (Canvas::new(80, 20), Canvas::new(80, 20));
        let wa = t.draw(&mut a, 2, 1, "HH", size, 0xffffff);
        let wb = t.draw_subpixel(&mut b, 2, 1, "HH", size, 0xffffff);
        assert_eq!(wa, wb);
        assert!(b.pixels().iter().any(|p| *p != 0));
        assert_ne!(a.pixels(), b.pixels());
    }

    #[test]
    fn subpixel_text_both_ways_is_the_exact_outline_at_sixteenths() {
        if !std::path::Path::new(DEJAVU).exists() {
            return;
        }
        let mut t = Text::new(Some(DEJAVU)).unwrap().without_fallback();
        let size = t.size(17.0);
        let (a, d, g) = t.v_metrics(size);
        assert!(a > 0.0 && d < 0.0 && g >= 0.0);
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
