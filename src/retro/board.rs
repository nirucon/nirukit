//! The `board` scene: a mechanical split-flap board, an original design.
//!
//! Eight rows of [`COLS`] flaps: a header (NIRUX, the date, the clock),
//! AWAY SINCE, NOW PLAYING, NEXT (the next calendar event) and a quote over
//! four rows. When a row's text changes, its flaps fall letter by letter in
//! a short cascade from left to right: each flap goes through a few of the
//! characters before its new one, like a real board's drum, then stops.
//!
//! Privacy: by default ([`Facts::details`] false) the board shows times
//! and generic words only ("MEETING 14:00", "MUSIC PLAYING"), never a
//! meeting's title or a track's name.
//!
//! [`Board`] keeps the flaps' motion on a time line, so the same moment
//! always draws the same picture; [`Scene`] draws only the flaps that
//! moved. A board at rest costs nothing.

use super::paint::{self, mix, sd_circle, sd_rrect, Img, Rect};
use super::text::TextRenderer;

/// Flaps a row and rows.
pub const COLS: usize = 32;
pub const ROWS: usize = 8;
/// The label part of an information row and where its value starts.
pub const LABEL: usize = 12;
pub const VALUE: usize = 13;

/// The characters on a flap's drum, in the order the drum turns.
pub const DRUM: &str = " ABCDEFGHIJKLMNOPQRSTUVWXYZÅÄÖÁÉÜ0123456789:.,-'!?/&+()";

/// One flap's fall, in seconds.
pub const FLIP: f32 = 0.072;
/// Delay from one column to the next, and from row to row.
const COL_DELAY: f32 = 0.032;
const ROW_DELAY: f32 = 0.11;
/// At most this many characters pass before the new one.
const PASSING: usize = 5;

/// The scene's units.
const CW: f32 = 28.0;
const CH: f32 = 42.0;
const GX: f32 = 3.2;
const GY: f32 = 8.0;
/// Extra space between the information rows and the quote.
const QUOTE_GAP: f32 = 14.0;
const MARGIN: f32 = 26.0;
const TOP: f32 = 30.0;
pub const UW: f32 = MARGIN * 2.0 + COLS as f32 * CW + (COLS - 1) as f32 * GX;
pub const UH: f32 = TOP + MARGIN + ROWS as f32 * CH + (ROWS - 1) as f32 * GY + QUOTE_GAP;
pub const MAX_SCALE: f32 = 1.7;

fn drum() -> Vec<char> {
    DRUM.chars().collect()
}

/// A character as the drum has it: upper case, accents the drum lacks
/// dropped, anything else a blank.
pub fn on_drum(ch: char) -> char {
    let up = ch.to_uppercase().next().unwrap_or(' ');
    if DRUM.contains(up) {
        return up;
    }
    match up {
        'À' | 'Â' | 'Ã' => 'A',
        'Æ' => 'Ä',
        'Ø' | 'Ő' => 'Ö',
        'Ç' => 'C',
        'È' | 'Ê' | 'Ë' => 'E',
        'Ì' | 'Í' | 'Î' | 'Ï' => 'I',
        'Ñ' => 'N',
        'Ò' | 'Ó' | 'Ô' | 'Õ' => 'O',
        'Ù' | 'Ú' | 'Û' => 'U',
        'Ý' | 'Ÿ' => 'Y',
        'Þ' => 'P',
        'Ð' => 'D',
        '—' | '–' | '−' => '-',
        '"' | '“' | '”' | '‘' | '’' | '«' | '»' => '\'',
        ';' => ',',
        '…' => '.',
        _ => ' ',
    }
}

/// `text` on the drum, cut or padded to `n` flaps.
pub fn fit(text: &str, n: usize) -> String {
    let mut out: String = text.chars().map(on_drum).take(n).collect();
    while out.chars().count() < n {
        out.push(' ');
    }
    out
}

/// The board speaks Swedish when the locale says so.
pub fn swedish() -> bool {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())
        .is_some_and(|v| v.starts_with("sv"))
}

/// What is playing.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Playing {
    #[default]
    Nothing,
    /// Music, title unknown or not to be shown.
    Music,
    /// The track, shown only with details.
    Track(String),
}

/// The next calendar event.
#[derive(Clone, Debug, PartialEq)]
pub struct Next {
    /// "14:00", or "TUE 09:00" on another day.
    pub when: String,
    pub title: String,
}

/// What the board shows.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// "TUE 10 DEC" in the board's language.
    pub date: String,
    /// "14:07".
    pub clock: String,
    /// "13:02": when the machine was left.
    pub away_since: String,
    pub playing: Playing,
    pub next: Option<Next>,
    /// The quote's lines (wrapped by the board) and attribution.
    pub quote: Option<super::quotes::Quote>,
    /// Show meeting titles and track names.
    pub details: bool,
    pub swedish: bool,
}

/// Day and month names for the header.
pub fn date_text(weekday: u32, day: u32, month: u32, swedish: bool) -> String {
    let days_en = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];
    let days_sv = ["MÅN", "TIS", "ONS", "TOR", "FRE", "LÖR", "SÖN"];
    let months_en = [
        "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
    ];
    let months_sv = [
        "JAN", "FEB", "MAR", "APR", "MAJ", "JUN", "JUL", "AUG", "SEP", "OKT", "NOV", "DEC",
    ];
    let (d, m) = if swedish {
        (days_sv, months_sv)
    } else {
        (days_en, months_en)
    };
    format!(
        "{} {} {}",
        d[(weekday as usize).min(6)],
        day,
        m[(month.max(1) as usize - 1).min(11)]
    )
}

/// The short weekday name, for an event on another day.
pub fn weekday_text(weekday: u32, swedish: bool) -> &'static str {
    let days_en = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];
    let days_sv = ["MÅN", "TIS", "ONS", "TOR", "FRE", "LÖR", "SÖN"];
    if swedish {
        days_sv[(weekday as usize).min(6)]
    } else {
        days_en[(weekday as usize).min(6)]
    }
}

/// The board's eight rows, [`COLS`] flaps each.
pub fn lines(f: &Facts) -> Vec<String> {
    let sv = f.swedish;
    let mut out = Vec::with_capacity(ROWS);
    // Header: NIRUX, the date in the middle, the clock at the right.
    let mut header: Vec<char> = fit("", COLS).chars().collect();
    let put = |row: &mut Vec<char>, at: usize, text: &str| {
        for (k, ch) in text.chars().map(on_drum).enumerate() {
            if at + k < COLS {
                row[at + k] = ch;
            }
        }
    };
    put(&mut header, 0, "NIRUX");
    let date: String = f.date.chars().take(COLS - 14).collect();
    let dl = date.chars().count();
    put(&mut header, (COLS - dl) / 2, &date);
    let clock: String = f.clock.chars().take(5).collect();
    put(&mut header, COLS - clock.chars().count(), &clock);
    out.push(header.into_iter().collect());
    let row = |label: &str, value: &str| {
        let mut s = fit(label, LABEL);
        s.push(' ');
        s.push_str(&fit(value, COLS - VALUE));
        s
    };
    out.push(row(
        if sv { "BORTA SEDAN" } else { "AWAY SINCE" },
        &f.away_since,
    ));
    let playing = match &f.playing {
        Playing::Nothing => "-".to_string(),
        Playing::Track(t) if f.details && !t.trim().is_empty() => t.clone(),
        _ => (if sv { "MUSIK SPELAS" } else { "MUSIC PLAYING" }).to_string(),
    };
    out.push(row(if sv { "SPELAS NU" } else { "NOW PLAYING" }, &playing));
    let next = match &f.next {
        None => "-".to_string(),
        Some(n) => {
            let room = COLS - VALUE - n.when.chars().count() - 1;
            let what = if f.details && !n.title.trim().is_empty() {
                let t: String = n.title.trim().chars().take(room).collect();
                t.trim_end().to_string()
            } else if sv {
                "MÖTE".to_string()
            } else {
                "MEETING".to_string()
            };
            format!("{what} {}", n.when)
        }
    };
    out.push(row(if sv { "NÄSTA" } else { "NEXT" }, &next));
    let mut quote = quote_rows(f.quote.as_ref());
    quote.resize(4, fit("", COLS));
    out.extend(quote);
    out
}

/// A quote wrapped onto four rows, with its attribution right-aligned on
/// the last row when it fits. `None` when it does not fit at all.
pub fn wrap_quote(q: &super::quotes::Quote) -> Option<Vec<String>> {
    let text = q.lines.join(" ");
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| w.chars().map(on_drum).collect::<String>())
        .collect();
    let mut rows: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in words {
        if w.chars().count() > COLS {
            return None;
        }
        let need = cur.chars().count() + usize::from(!cur.is_empty()) + w.chars().count();
        if need > COLS {
            rows.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(&w);
    }
    if !cur.is_empty() {
        rows.push(cur);
    }
    if rows.is_empty() || rows.len() > 4 {
        return None;
    }
    let by: String = q
        .attribution
        .first()
        .map(|a| a.trim_start_matches("— ").chars().map(on_drum).collect())
        .unwrap_or_default();
    let by = by.trim().to_string();
    if !by.is_empty() {
        let tag = format!("- {by}");
        let n = tag.chars().count();
        let last = rows.last().map_or(0, |r| r.chars().count());
        if n <= COLS && last + 2 + n <= COLS {
            let r = rows.last_mut().expect("a row");
            while r.chars().count() < COLS - n {
                r.push(' ');
            }
            r.push_str(&tag);
        } else if n <= COLS && rows.len() < 4 {
            let mut r = " ".repeat(COLS - n);
            r.push_str(&tag);
            rows.push(r);
        }
    }
    Some(rows.into_iter().map(|r| fit(&r, COLS)).collect())
}

fn quote_rows(q: Option<&super::quotes::Quote>) -> Vec<String> {
    q.and_then(wrap_quote).unwrap_or_default()
}

/// One flap's state at a moment: showing `from`, falling to `to` (drum
/// indices) at `phase` 0..16 (0: at rest on `from`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flap {
    pub from: u8,
    pub to: u8,
    pub phase: u8,
}

/// The flaps and their motion.
#[derive(Clone, Debug)]
pub struct Board {
    drum: Vec<char>,
    /// Per flap: the characters it passes, the time the first starts.
    runs: Vec<(Vec<u8>, f32)>,
    /// What each flap rests on now (or will once its run ends).
    target: Vec<u8>,
}

impl Default for Board {
    fn default() -> Self {
        Self::new()
    }
}

impl Board {
    pub fn new() -> Self {
        Self {
            drum: drum(),
            runs: vec![(vec![0], 0.0); COLS * ROWS],
            target: vec![0; COLS * ROWS],
        }
    }

    fn index(&self, ch: char) -> u8 {
        self.drum.iter().position(|c| *c == ch).unwrap_or(0) as u8
    }

    /// Show `rows` from time `t` on (seconds). With `instant` the flaps
    /// are there at once (reduced motion, the first picture).
    pub fn set(&mut self, rows: &[String], t: f32, instant: bool) -> bool {
        let n = self.drum.len();
        let mut changed = false;
        let mut row_start = 0usize;
        for (r, line) in rows.iter().take(ROWS).enumerate() {
            let chars: Vec<char> = line.chars().collect();
            let mut started = false;
            // The cascade starts at the row's first changed flap.
            let first = (0..COLS)
                .find(|&c| {
                    self.target[r * COLS + c] != self.index(chars.get(c).copied().unwrap_or(' '))
                })
                .unwrap_or(0);
            for c in 0..COLS {
                let want = self.index(chars.get(c).copied().unwrap_or(' '));
                let i = r * COLS + c;
                if self.target[i] == want {
                    continue;
                }
                changed = true;
                let now = self.at(i, t).0;
                if instant {
                    self.runs[i] = (vec![want], t);
                } else {
                    // A few of the characters before the new one, in drum
                    // order, from where the flap is now.
                    let dist = (usize::from(want) + n - usize::from(now)) % n;
                    let pass = dist.saturating_sub(1).min(PASSING);
                    let mut seq = vec![now];
                    for k in (0..pass).rev() {
                        seq.push(((usize::from(want) + n - 1 - k) % n) as u8);
                    }
                    seq.push(want);
                    let jitter =
                        paint::hash01((i as u32).wrapping_mul(97) ^ (t * 10.0) as u32) * 0.022;
                    let start =
                        t + row_start as f32 * ROW_DELAY + (c - first) as f32 * COL_DELAY + jitter;
                    self.runs[i] = (seq, start);
                    started = true;
                }
                self.target[i] = want;
            }
            if started {
                row_start += 1;
            }
        }
        changed
    }

    /// Flap `i` at time `t`: (resting on, falling to, phase 0..1).
    fn at(&self, i: usize, t: f32) -> (u8, u8, f32) {
        let (seq, start) = &self.runs[i];
        if seq.len() < 2 || t <= *start {
            return (seq[0], seq[0], 0.0);
        }
        let k = (t - start) / FLIP;
        let step = k.floor() as usize;
        if step + 1 >= seq.len() {
            let last = seq[seq.len() - 1];
            return (last, last, 0.0);
        }
        (seq[step], seq[step + 1], k.fract())
    }

    /// Every flap at time `t`, quantised, and whether any still moves.
    pub fn look(&self, t: f32) -> (Vec<Flap>, bool) {
        let mut moving = false;
        let flaps = (0..COLS * ROWS)
            .map(|i| {
                let (from, to, p) = self.at(i, t);
                let (seq, start) = &self.runs[i];
                if seq.len() > 1 && t < start + FLIP * (seq.len() - 1) as f32 {
                    moving = true;
                }
                Flap {
                    from,
                    to,
                    phase: if from == to {
                        0
                    } else {
                        ((p * 16.0) as u8).min(15)
                    },
                }
            })
            .collect();
        (flaps, moving)
    }

    /// When the last flap set going comes to rest.
    pub fn settles(&self) -> f32 {
        self.runs
            .iter()
            .map(|(seq, start)| start + FLIP * seq.len().saturating_sub(1) as f32)
            .fold(0.0, f32::max)
    }
}

/// The colours, from the theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Colours {
    pub bg: u32,
    pub fg: u32,
    /// The board's housing and the flaps' plastic.
    pub housing: u32,
    pub flap: u32,
    /// Labels, values (the theme's accent, warm) and the header.
    pub label: u32,
    pub value: u32,
    pub warning: u32,
}

impl Colours {
    pub fn new(pal: &super::palette::Palette, warning: u32) -> Self {
        // A board is dark in any theme: the theme tints its plastic and
        // gives the values their colour when that reads on dark flaps.
        let value = paint::accent(pal.focus, 0xf2b84b, 0x1b1b1b);
        Self {
            bg: pal.background,
            fg: pal.foreground,
            housing: mix(0x0d0d0d, pal.border, 0.08),
            flap: mix(0x1c1c1c, pal.border, 0.06),
            label: 0xebe7dc,
            value: mix(value, 0xf2b84b, 0.25),
            warning,
        }
    }
}

/// The board drawn at one size.
pub struct Scene {
    pub s: f32,
    pub w: i32,
    pub h: i32,
    colours: Colours,
    base: Img,
    /// One flap card (both halves, no figure) and each drum character's
    /// coverage at the flap's size.
    card: Img,
    glyphs: Vec<Vec<u8>>,
    cell: (i32, i32),
    frame: Option<(Vec<Flap>, bool, Img)>,
}

impl Scene {
    pub fn new(s: f32, colours: Colours, font: &TextRenderer) -> Self {
        let s = s.max(0.05);
        let w = (UW * s).ceil() as i32;
        let h = (UH * s).ceil() as i32;
        let cell = (
            (CW * s).round().max(4.0) as i32,
            (CH * s).round().max(6.0) as i32,
        );
        let mut base = Img::new(w, h, colours.bg);
        draw_housing(&mut base, s, &colours, font);
        let card = card(cell, s, &colours);
        let mut glyph_font = font.at_size(CH * s * 1.08);
        let glyphs = drum()
            .iter()
            .map(|ch| glyph(&mut glyph_font, *ch, cell))
            .collect();
        Self {
            s,
            w,
            h,
            colours,
            base,
            card,
            glyphs,
            cell,
            frame: None,
        }
    }

    pub fn size(&self) -> Rect {
        (0, 0, self.w, self.h)
    }

    /// The top left of flap (row, col) in scene pixels.
    fn cell_at(&self, row: usize, col: usize) -> (i32, i32) {
        let s = self.s;
        let x = (MARGIN + col as f32 * (CW + GX)) * s;
        let gap = if row >= 4 { QUOTE_GAP } else { 0.0 };
        let y = (TOP + row as f32 * (CH + GY) + gap) * s;
        (x.round() as i32, y.round() as i32)
    }

    /// Bring the kept frame up to `flaps`; `wrong` turns the header's
    /// flaps' text to the warning colour. Returns the changed rectangles.
    pub fn update(&mut self, flaps: &[Flap], wrong: bool) -> Vec<Rect> {
        let (old, mut img) = match self.frame.take() {
            Some((f, w, img)) => (Some((f, w)), img),
            None => (None, self.base.clone()),
        };
        let fresh = old.is_none();
        let mut rects = Vec::new();
        for (i, f) in flaps.iter().enumerate().take(COLS * ROWS) {
            let (row, col) = (i / COLS, i % COLS);
            let changed = match &old {
                Some((o, ow)) => o.get(i) != Some(f) || (row == 0 && *ow != wrong),
                None => true,
            };
            if !changed && !fresh {
                continue;
            }
            let (x, y) = self.cell_at(row, col);
            let colour = if row == 0 {
                if wrong {
                    self.colours.warning
                } else if col >= COLS - 5 {
                    self.colours.value
                } else {
                    self.colours.label
                }
            } else if (1..4).contains(&row) && col >= VALUE {
                self.colours.value
            } else {
                self.colours.label
            };
            let px = self.flap_pixels(f, colour);
            let r = (
                x,
                y,
                self.cell.0,
                self.cell.1 + (3.0 * self.s).ceil() as i32,
            );
            // The flap's shadow below it is part of its rectangle.
            let mut tile = Img {
                w: r.2,
                h: r.3,
                px: self.base.crop(r),
            };
            for yy in 0..self.cell.1 {
                for xx in 0..self.cell.0 {
                    let p = px[(yy * self.cell.0 + xx) as usize];
                    if p != u32::MAX {
                        tile.px[(yy * tile.w + xx) as usize] = p;
                    }
                }
            }
            img.paste(r, &tile.px);
            rects.push(r);
        }
        if fresh {
            rects = vec![self.size()];
        }
        self.frame = Some((flaps.to_vec(), wrong, img));
        rects
    }

    pub fn picture(&self) -> Option<&Img> {
        self.frame.as_ref().map(|(_, _, img)| img)
    }

    /// One flap's pixels (`u32::MAX` where the housing shows through).
    fn flap_pixels(&self, f: &Flap, colour: u32) -> Vec<u32> {
        let (cw, ch) = self.cell;
        let hinge = ch / 2;
        let card = &self.card;
        let glyph = |k: u8, x: i32, y: i32| -> f32 {
            let g = &self.glyphs[usize::from(k).min(self.glyphs.len() - 1)];
            if x < 0 || y < 0 || x >= cw || y >= ch {
                return 0.0;
            }
            f32::from(g[(y * cw + x) as usize]) / 255.0
        };
        let face = |k: u8, x: i32, y: i32| -> u32 {
            let c = card.px[(y * cw + x) as usize];
            if c == u32::MAX {
                return c;
            }
            mix(c, colour, glyph(k, x, y))
        };
        let mut out = vec![u32::MAX; (cw * ch) as usize];
        // At rest: the character, both halves.
        if f.phase == 0 && f.from == f.to {
            for y in 0..ch {
                for x in 0..cw {
                    out[(y * cw + x) as usize] = face(f.to, x, y);
                }
            }
            return out;
        }
        // Falling: the angle grows like a dropped flap (slow, then fast).
        let p = f32::from(f.phase) / 16.0 + 1.0 / 32.0;
        let ang = std::f32::consts::PI * p.powf(1.35);
        let c = ang.cos();
        for y in 0..ch {
            for x in 0..cw {
                let i = (y * cw + x) as usize;
                let mut px;
                if y < hinge {
                    // Above the hinge: the new character's top, and over it
                    // the old top flap while it is still up.
                    px = face(f.to, x, y);
                    if c > 0.0 {
                        let up = (hinge - y) as f32;
                        let src = hinge as f32 - up / c.max(0.02);
                        if src >= 0.0 {
                            let sy = src as i32;
                            let shade = 0.55 + 0.45 * c;
                            px = paint::scale(face(f.from, x, sy), shade);
                        }
                    }
                } else {
                    // Below: the old bottom until the new one lands on it.
                    px = face(f.from, x, y);
                    if px != u32::MAX && c > 0.0 {
                        // The falling flap's shadow on the lower half.
                        let k = 1.0 - ((y - hinge) as f32 / (hinge as f32)).clamp(0.0, 1.0);
                        px = paint::scale(px, 1.0 - 0.35 * (1.0 - c) * k);
                    }
                    if c < 0.0 {
                        let down = (y - hinge) as f32;
                        let src = hinge as f32 + down / (-c).max(0.02);
                        if src < ch as f32 {
                            let shade = 0.7 + 0.3 * (-c);
                            px = paint::scale(face(f.to, x, src as i32), shade);
                        }
                    }
                }
                out[i] = px;
            }
        }
        out
    }
}

/// The flap card: dark plastic, two halves with a gap at the hinge, and
/// the hinge's pins.
fn card(cell: (i32, i32), s: f32, c: &Colours) -> Img {
    let (cw, ch) = cell;
    let mut img = Img::new(cw, ch, u32::MAX);
    let hinge = ch / 2;
    let r = (0.0, 0.0, cw as f32, ch as f32);
    let rad = 2.6 * s;
    for y in 0..ch {
        for x in 0..cw {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = sd_rrect(fx, fy, r, rad);
            let a = (0.5 - d).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            // The upper half lit from above, the lower a little darker.
            let half = if y < hinge {
                1.12 - (fy / hinge as f32) * 0.16
            } else {
                0.92 - ((fy - hinge as f32) / hinge as f32) * 0.14
            };
            let mut p = paint::scale(c.flap, half);
            // A dark gap at the hinge.
            let g = (fy - hinge as f32).abs();
            if g < 0.9 * s.max(1.0) {
                p = mix(p, 0x020202, 0.85);
            }
            // The pins at the sides.
            for px in [1.2 * s, cw as f32 - 1.2 * s] {
                let dpin = sd_circle(fx, fy, px, hinge as f32, 1.4 * s);
                if dpin < 0.5 {
                    p = mix(p, 0x4a4a48, (0.5 - dpin).clamp(0.0, 1.0));
                }
            }
            img.px[(y * cw + x) as usize] = if a >= 1.0 { p } else { mix(c.housing, p, a) };
        }
    }
    img
}

/// A drum character's coverage on a flap, centred.
fn glyph(font: &mut TextRenderer, ch: char, cell: (i32, i32)) -> Vec<u8> {
    let (cw, chh) = cell;
    let mut px = vec![0u32; (cw * chh) as usize];
    if ch != ' ' {
        let t = ch.to_string();
        let ink = font.ink(&t);
        let (left, top, right, bottom) = ink.unwrap_or((0, 0, i32::from(font.width(&t)), 0));
        let x = (cw - (right - left)) as f32 / 2.0 - left as f32;
        // Centre the ink of a capital, so every letter sits alike.
        let cap = font.ink("H").map_or((top, bottom), |i| (i.1, i.3));
        let base = (chh - (cap.1 - cap.0)) / 2 - cap.0;
        font.blend_into(&mut px, cw, x, base, &t, 0xffffff, 1.0, 0.0);
    }
    let mut cov: Vec<u8> = px.iter().map(|p| (p & 255) as u8).collect();
    // A heavier stroke, like the painted letters of a real flap: the
    // coverage widened by a fraction of a stroke to the right and down.
    let grow = (chh as f32 / 30.0).max(0.6);
    let whole = grow.floor() as i32;
    let part = grow.fract();
    let src = cov.clone();
    let at = |x: i32, y: i32| -> f32 {
        if x < 0 || y < 0 || x >= cw || y >= chh {
            0.0
        } else {
            f32::from(src[(y * cw + x) as usize])
        }
    };
    for y in 0..chh {
        for x in 0..cw {
            let mut v = at(x, y);
            for k in 1..=whole {
                v = v.max(at(x - k, y));
            }
            v = v.max(at(x - whole - 1, y) * part);
            v = v.max(at(x, y - 1) * part.max(0.5));
            cov[(y * cw + x) as usize] = v as u8;
        }
    }
    cov
}

/// The board's housing: a dark frame, the rails between rows, screws.
fn draw_housing(img: &mut Img, s: f32, c: &Colours, font: &TextRenderer) {
    let w = img.w as f32;
    let h = img.h as f32;
    let outer = (2.0 * s, 2.0 * s, w - 2.0 * s, h - 2.0 * s);
    img.glow(
        outer,
        |x, y| sd_rrect(x, y, outer, 12.0 * s),
        0x000000,
        0.7,
        10.0 * s,
    );
    img.shape(
        outer,
        |x, y| sd_rrect(x, y, outer, 12.0 * s),
        |_, y| paint::scale(c.housing, 1.15 - y / h * 0.3),
        1.0,
    );
    let rim = mix(c.housing, 0xffffff, 0.1);
    img.shape(
        outer,
        |x, y| (sd_rrect(x, y, outer, 12.0 * s).abs() - 1.0 * s).max(-1.0),
        |_, _| rim,
        0.8,
    );
    for (sx, sy) in [
        (12.0, 12.0),
        (w / s - 12.0, 12.0),
        (12.0, h / s - 12.0),
        (w / s - 12.0, h / s - 12.0),
    ] {
        let (cx, cy) = (sx * s, sy * s);
        img.shape(
            (cx - 5.0 * s, cy - 5.0 * s, cx + 5.0 * s, cy + 5.0 * s),
            |x, y| sd_circle(x, y, cx, cy, 3.6 * s),
            |_, _| mix(c.housing, 0xffffff, 0.2),
            1.0,
        );
    }
    // A small engraved plate in the top edge.
    let mut small = font.at_size((11.0 * s).max(6.0));
    let plate = "NIRUX  INFORMATION";
    let pw = small.spaced_width(plate, 2.5 * s);
    small.blend_into(
        &mut img.px,
        img.w,
        w / 2.0 - pw / 2.0,
        (21.0 * s) as i32,
        plate,
        mix(c.housing, 0xffffff, 0.35),
        0.9,
        2.5 * s,
    );
    // Rails behind each row.
    for row in 0..ROWS {
        let gap = if row >= 4 { QUOTE_GAP } else { 0.0 };
        let y = (TOP + row as f32 * (CH + GY) + gap + CH / 2.0) * s;
        let r = (
            (MARGIN - 8.0) * s,
            y - 1.2 * s,
            w - (MARGIN - 8.0) * s,
            y + 1.2 * s,
        );
        img.shape(
            r,
            |x, yy| sd_rrect(x, yy, r, 1.0),
            |_, _| mix(c.housing, 0x000000, 0.6),
            1.0,
        );
    }
    // A thin line between the information and the quote.
    let y = (TOP + 4.0 * (CH + GY) - GY / 2.0 + QUOTE_GAP / 2.0) * s;
    let r = (MARGIN * s, y - 0.6 * s, w - MARGIN * s, y + 0.6 * s);
    img.shape(
        r,
        |x, yy| sd_rrect(x, yy, r, 0.5),
        |_, _| mix(c.housing, 0xffffff, 0.12),
        1.0,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::retro::quotes::Quote;

    fn font() -> Option<TextRenderer> {
        let path = [
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        ]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())?;
        TextRenderer::new(path, 16.0, &x11rb::protocol::xproto::Setup::default()).ok()
    }

    fn quote() -> Quote {
        Quote {
            lines: vec![
                "Cattle die, kinsmen die,".into(),
                "you yourself will also die.".into(),
            ],
            attribution: vec!["— Hávamál 77".into()],
        }
    }

    fn facts() -> Facts {
        Facts {
            date: date_text(3, 10, 12, false),
            clock: "14:07".into(),
            away_since: "13:02".into(),
            playing: Playing::Track("Ginnungagap".into()),
            next: Some(Next {
                when: "14:30".into(),
                title: "Budget review".into(),
            }),
            quote: Some(quote()),
            details: false,
            swedish: false,
        }
    }

    #[test]
    fn private_by_default() {
        let rows = lines(&facts());
        assert_eq!(rows.len(), ROWS);
        assert!(rows.iter().all(|r| r.chars().count() == COLS));
        assert!(rows[0].starts_with("NIRUX") && rows[0].ends_with("14:07"));
        assert!(rows[0].contains("THU 10 DEC"));
        assert_eq!(rows[1].trim_end(), "AWAY SINCE   13:02");
        assert_eq!(rows[2].trim_end(), "NOW PLAYING  MUSIC PLAYING");
        assert_eq!(rows[3].trim_end(), "NEXT         MEETING 14:30");
        let all = rows.join("\n");
        assert!(!all.contains("BUDGET") && !all.contains("GINNUNGAGAP"));
        assert!(rows[4].starts_with("CATTLE DIE, KINSMEN DIE, YOU"));
        assert!(rows.iter().any(|r| r.ends_with("- HÁVAMÁL 77")), "{rows:?}");
    }

    #[test]
    fn details_and_swedish() {
        let f = Facts {
            details: true,
            swedish: true,
            date: date_text(3, 10, 12, true),
            ..facts()
        };
        let rows = lines(&f);
        assert!(rows[0].contains("TOR 10 DEC"));
        assert_eq!(rows[1].trim_end(), "BORTA SEDAN  13:02");
        assert_eq!(rows[2].trim_end(), "SPELAS NU    GINNUNGAGAP");
        assert_eq!(rows[3].trim_end(), "NÄSTA        BUDGET REVIEW 14:30");
        let generic = Facts {
            details: false,
            ..f
        };
        assert_eq!(lines(&generic)[3].trim_end(), "NÄSTA        MÖTE 14:30");
        assert_eq!(lines(&generic)[2].trim_end(), "SPELAS NU    MUSIK SPELAS");
        let quiet = Facts {
            playing: Playing::Nothing,
            next: None,
            ..facts()
        };
        assert_eq!(lines(&quiet)[2].trim_end(), "NOW PLAYING  -");
        assert_eq!(lines(&quiet)[3].trim_end(), "NEXT         -");
    }

    #[test]
    fn a_long_quote_does_not_fit() {
        let long = Quote {
            lines: vec!["word ".repeat(40)],
            attribution: vec![],
        };
        assert!(wrap_quote(&long).is_none());
        assert_eq!(on_drum('ø'), 'Ö');
        assert_eq!(on_drum('é'), 'É');
        assert_eq!(on_drum('~'), ' ');
    }

    #[test]
    fn flaps_cascade_and_rest() {
        let mut b = Board::new();
        let rows = lines(&facts());
        b.set(&rows, 0.0, true);
        let (flaps, moving) = b.look(0.0);
        assert!(!moving);
        assert!(flaps.iter().all(|f| f.phase == 0 && f.from == f.to));
        // The clock flips: only its flaps move, left to right.
        let mut next = facts();
        next.clock = "14:08".into();
        assert!(b.set(&lines(&next), 10.0, false));
        let (flaps, moving) = b.look(10.05);
        assert!(moving);
        let busy: Vec<usize> = (0..COLS * ROWS)
            .filter(|&i| flaps[i].from != flaps[i].to)
            .collect();
        assert!(busy.iter().all(|&i| i < COLS), "{busy:?}");
        let end = b.settles();
        assert!(end > 10.0 && end < 11.5, "{end}");
        let (flaps, moving) = b.look(end + 0.01);
        assert!(!moving);
        let shown: String = flaps[..COLS]
            .iter()
            .map(|f| DRUM.chars().nth(usize::from(f.to)).unwrap())
            .collect();
        assert!(shown.ends_with("14:08"));
        // Same text: nothing to do.
        assert!(!b.set(&lines(&next), 20.0, false));
    }

    #[test]
    fn only_moving_flaps_are_drawn() {
        let Some(font) = font() else {
            return;
        };
        let mut scene = Scene::new(
            0.6,
            Colours::new(&super::super::palette::Palette::default(), 0xd7b36a),
            &font,
        );
        let mut b = Board::new();
        b.set(&lines(&facts()), 0.0, true);
        let (flaps, _) = b.look(0.0);
        assert_eq!(scene.update(&flaps, false), vec![scene.size()]);
        assert!(scene.update(&flaps, false).is_empty());
        let mut next = facts();
        next.clock = "14:08".into();
        b.set(&lines(&next), 1.0, false);
        let (flaps, _) = b.look(1.05);
        let rects = scene.update(&flaps, false);
        assert!(!rects.is_empty() && rects.len() <= 5, "{rects:?}");
    }

    /// `BOARD_PREVIEW=dir cargo test --features retro --release
    /// board::tests::preview -- --ignored`.
    #[test]
    #[ignore]
    fn preview() {
        let Some(dir) = std::env::var_os("BOARD_PREVIEW") else {
            return;
        };
        let Some(font) = font() else {
            return;
        };
        let s: f32 = std::env::var("BOARD_SCALE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0);
        let dir = std::path::PathBuf::from(dir);
        for (name, pal) in super::super::scene_palettes() {
            let mut scene = Scene::new(s, Colours::new(&pal, 0xd7b36a), &font);
            let mut b = Board::new();
            b.set(&lines(&facts()), 0.0, true);
            let (flaps, _) = b.look(0.0);
            scene.update(&flaps, false);
            std::fs::write(
                dir.join(format!("board-{name}-rest.ppm")),
                scene.picture().unwrap().ppm(),
            )
            .unwrap();
            let mut next = facts();
            next.clock = "14:08".into();
            next.quote = Some(Quote {
                lines: vec![
                    "The unwise man is awake all night, and ponders everything over".into(),
                ],
                attribution: vec!["— Hávamál 23".into()],
            });
            b.set(&lines(&next), 1.0, false);
            for (k, t) in [1.3f32, 1.6, 2.0].iter().enumerate() {
                let (flaps, _) = b.look(*t);
                scene.update(&flaps, false);
                std::fs::write(
                    dir.join(format!("board-{name}-flip{k}.ppm")),
                    scene.picture().unwrap().ppm(),
                )
                .unwrap();
            }
        }
    }
}
