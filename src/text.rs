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
    /// Masks at a fraction of a pixel ([`Text::draw_exact`]), by
    /// (character, size, 32nds of a pixel).
    exact: Map<(char, u32, u8), Option<Mask>>,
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
            exact: Map::default(),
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
            exact: Map::default(),
        })
    }

    pub fn size(&self, px: f32) -> Size {
        let s = self.font.as_scaled(PxScale::from(px));
        Size {
            px,
            ascent: s.ascent().ceil() as i32,
            height: s.height().ceil() as i32,
        }
    }

    /// The font's descent at `size`, rounded toward the baseline (a
    /// positive number of pixels): with [`Size::ascent`], the height of the
    /// box an app that paints a label's background draws.
    pub fn descent(&self, size: Size) -> i32 {
        self.font
            .as_scaled(PxScale::from(size.px))
            .descent()
            .ceil()
            .abs() as i32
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

    /// Draw `s` like [`Text::draw`] (baseline at `y + size.ascent`), but
    /// with every glyph at its exact pen position, to a 32nd of a pixel,
    /// instead of rounded to whole pixels: the look of an app that laid
    /// its text out with `ab_glyph` directly. Returns the width.
    pub fn draw_exact(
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
        let bits = size.px.to_bits();
        for c in s.chars() {
            let q = (pen.fract() * 32.0).round() as i32;
            let (whole, q) = (pen.floor() as i32 + q / 32, (q % 32) as u8);
            let key = (c, bits, q);
            if !self.exact.contains_key(&key) {
                let m = self.rasterise_at(c, size.px, f32::from(q) / 32.0);
                self.exact.insert(key, m);
            }
            if let Some(Some(m)) = self.exact.get(&key) {
                cv.mask(x + whole + m.x, base + m.y, m.w, m.h, &m.coverage, color);
            }
            pen += self.advance(c, size);
        }
        pen.ceil() as i32
    }

    fn rasterise(&mut self, c: char, px: f32) -> Option<Mask> {
        self.rasterise_at(c, px, 0.0)
    }

    fn rasterise_at(&mut self, c: char, px: f32, dx: f32) -> Option<Mask> {
        if c == ' ' {
            return None;
        }
        let f = self.font_for(c);
        let glyph = f
            .glyph_id(c)
            .with_scale_and_position(PxScale::from(px), point(dx, 0.0));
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
    use crate::canvas::Rect;

    const FONT: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf";

    /// What an app that drew with `ab_glyph` itself put on the screen: each
    /// glyph at its fractional pen position, over a background.
    fn reference(font: &FontArc, s: &str, px: f32, ascent: i32, w: i32, h: i32) -> Vec<u32> {
        let mut out = vec![0u32; (w * h) as usize];
        let scaled = font.as_scaled(PxScale::from(px));
        let mut pen = 0.0f32;
        for c in s.chars() {
            let g = font
                .glyph_id(c)
                .with_scale_and_position(PxScale::from(px), point(pen, ascent as f32));
            if let Some(o) = font.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|gx, gy, v| {
                    let (x, y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                    if x >= 0 && y >= 0 && x < w && y < h {
                        let a = (v.clamp(0.0, 1.0) * 255.0).round() as u32;
                        out[(y * w + x) as usize] = a * 0x010101;
                    }
                });
            }
            pen += scaled.h_advance(font.glyph_id(c));
        }
        out
    }

    #[test]
    fn exact_text_matches_fractional_layout() {
        if !std::path::Path::new(FONT).is_file() {
            return;
        }
        let mut t = Text::new(Some(FONT)).unwrap();
        for px in [11.0f32, 13.0, 20.0] {
            let size = t.size(px);
            let s = "Niru Theme Selector: 1-9 of 23";
            let (w, h) = (t.width(s, size) + 2, size.ascent + t.descent(size) + 2);
            let mut cv = Canvas::new(w, h);
            cv.fill(Rect::new(0, 0, w, h), 0);
            let drawn = t.draw_exact(&mut cv, 0, 0, s, size, 0xffffff);
            assert_eq!(drawn, t.width(s, size));
            let want = reference(&t.font, s, px, size.ascent, w, h);
            let worst = cv
                .pixels()
                .iter()
                .zip(&want)
                .map(|(a, b)| ((a & 0xff) as i32 - (b & 0xff) as i32).abs())
                .max()
                .unwrap();
            // A 64th of a pixel off at most: a few levels of coverage.
            assert!(worst <= 12, "{px} px: off by {worst}");
        }
    }
}
