//! The `haxxrain` scene ("NIRUX haxxrain"): binary rain behind the chrome
//! NIRUX logo, for NIRULOCK's `haxxrain` layout (with the password prompt
//! under the logo) and NIRUSCREENSAVER's `haxxrain` scene (the logo moves
//! now and then).
//!
//! A generic digital rain made NIRUX's own: every column rains bits, 0 and
//! 1 in the suite's monospace font, and the bits are real ASCII. Each drop
//! spells one of its texts from the top down, eight bits a character, the
//! next drop in a column the next text. The lock's texts are "NIRUX",
//! "A MINIMAL X11 DESKTOP" and the time away ("AFK 17 MIN"); the lock's
//! prompt shows the clock already, so the rain does not. The screensaver's
//! are "NIRUX", "A MINIMAL X11 DESKTOP", the time (HH:MM) and the time
//! away. The host name is never one of them. The time away counts from the
//! last real input (see [`last_input_unix`]), not from when the screensaver
//! or the lock started, so it reads at least the idle timeout in the
//! screensaver. Columns differ in speed, drop
//! length and brightness (dim columns read as further back); there is one
//! layer only. A drop's head is nearly white, its tail fades through the
//! theme's accent to the dark ground.
//!
//! Now and then one horizontal band "locks": the rain there dims, the bits
//! resolve into one of the same texts in plain letters of the NIRUX 8x8
//! retro font ([`crate::pixfont`]), which glide slowly sideways, then
//! dissolve back into bits. One text at a time.
//!
//! The logo is [`crate::chrome`]'s, the NIRULOGIN `chrome` look's: it forms
//! out of the rain, and a glint sweeps across it every twenty seconds. In
//! the screensaver it dissolves into the rain and forms again elsewhere
//! every few minutes (burn-in protection). The lock's prompt (the tagline,
//! the clock, the date, the password field and the status lines) stands
//! under the logo in the same retro font, with the rain dimmed behind it.
//!
//! Cost: 15 frames a second; the rain is a grid of cells and a cell is
//! drawn again only when its bit, shade or what lies over it changes (the
//! shades are a small table, each shaded glyph is rendered once). The logo
//! is built once per size and a glint redraws only its strip. The callers
//! draw nothing with the display off. With reduced motion the rain stands
//! still, no band comes and the logo does not glint (the screensaver's
//! logo still moves, once a minute, without the dissolve).

use super::paint::{contrast, Img, Rect};
use super::palette::Palette;
use super::text::TextRenderer;
use crate::chrome::{self, mix, shade};
use crate::pixfont;
use std::sync::Arc;

/// Frames a second.
pub const FPS: f32 = 15.0;
/// The shades of a drop: the head, then the tail from bright to faint.
const LEVELS: usize = 8;
/// How bright a column is (dimmer ones read as further back).
const DEPTH: [f32; 4] = [0.34, 0.52, 0.74, 1.0];
/// How much of the rain shows where something stands over it.
const DIM: [f32; 6] = [1.0, 0.72, 0.52, 0.38, 0.26, 0.16];
/// No bit in the cell.
const BLANK: u16 = u16::MAX;
/// Not drawn yet.
const UNSEEN: u16 = u16::MAX - 1;

/// The decoded band: the first one after this many seconds, then one every
/// so often (the gap is drawn between these), each resolving, gliding and
/// dissolving for these times.
const BAND_FIRST: f32 = 4.0;
const BAND_GAP: (f32, f32) = (6.0, 13.0);
const RESOLVE: f32 = 1.5;
const GLIDE: f32 = 9.0;
const DISSOLVE: f32 = 1.5;
/// A pixel that turns flashes in the head colour for this part of a
/// resolve or dissolve.
const FLASH: f32 = 0.16;

/// The logo forms in this long, a glint takes this long, every so often.
const FORM: f32 = 1.6;
const GLINT_TIME: f32 = 1.0;
const GLINT_EVERY: f32 = 20.0;
/// The screensaver's logo moves this often (with reduced motion: once a
/// minute, at once).
const MOVE_EVERY: f32 = 150.0;
const MOVE_REDUCED: f32 = 60.0;
/// Between the dissolve and the forming elsewhere, the rain alone.
const HIDDEN: f32 = 0.8;
/// The cursor's blink, in seconds a half period.
const BLINK: f32 = 0.53;

/// What the scene shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The lock's monitor with the prompt: logo, prompt under it.
    Prompt,
    /// The lock's other monitors: the logo, centred.
    Logo,
    /// The screensaver: the logo moves now and then.
    Saver,
}

/// The colour of a status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Warning,
    Muted,
    Accent,
}

/// The lock's prompt, as the lock wants it shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prompt {
    /// "SUN 13 DEC 2026".
    pub date: String,
    /// "PASSWORD" or "CHECKING".
    pub label: String,
    /// The echo of the entry (stars, or the pulse).
    pub entry: String,
    /// The keyboard layout, when there are several.
    pub keyboard: Option<String>,
    /// A failure is being shown.
    pub wrong: bool,
    pub status: Vec<(String, Tone)>,
}

/// What changes from outside.
#[derive(Clone, Debug, Default)]
pub struct Facts<'a> {
    /// The time, "HH:MM": the lock's clock, and one of the screensaver's
    /// texts (the lock's rain leaves it to the prompt).
    pub time: &'a str,
    /// The time away from the keyboard, as [`afk_text`] writes it: one of
    /// the texts (none when empty).
    pub afk: &'a str,
    pub prompt: Option<&'a Prompt>,
}

/// The scene's colours, all from the theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Colours {
    pub ground: u32,
    /// A drop: head, then the tail from bright to faint.
    pub ramp: [u32; LEVELS],
    pub accent: u32,
    /// The band's letters, one colour per font row, and their shadow.
    pub letters: [u32; 8],
    pub letter_shadow: u32,
    pub tag: u32,
    pub clock: u32,
    pub date: u32,
    pub label: u32,
    pub field: u32,
    pub field_line: u32,
    pub focus: u32,
    pub entry: u32,
    pub muted: u32,
    pub warning: u32,
    pub text_shadow: u32,
    pub logo: chrome::Pal,
}

/// `c` lifted (towards white on a dark ground, black on a light one) until
/// it reads on `bg` with contrast `ratio`.
fn readable(c: u32, bg: u32, ratio: f32) -> u32 {
    let towards = if chrome::lightness(bg) > 0.5 {
        0x000000
    } else {
        0xffffff
    };
    let mut k = 0.0;
    let mut out = c;
    while contrast(out, bg) < ratio && k < 1.0 {
        k += 0.05;
        out = mix(c, towards, k);
    }
    out
}

impl Colours {
    pub fn new(pal: &Palette, warning: u32) -> Self {
        // The rain needs a dark ground; a light theme gets a very dark
        // shade of its accent.
        let accent0 = chrome::colourful(pal.focus);
        let ground = if chrome::lightness(pal.background) < 0.2 {
            pal.background
        } else {
            shade(accent0, -0.92)
        };
        // An accent too dark to glow is lifted.
        let mut accent = accent0;
        while chrome::lightness(accent) < 0.42 {
            accent = shade(accent, 0.08);
        }
        let head = mix(0xffffff, accent, 0.12);
        let ramp = [
            head,
            mix(accent, 0xffffff, 0.45),
            mix(accent, 0xffffff, 0.16),
            accent,
            mix(accent, ground, 0.34),
            mix(accent, ground, 0.54),
            mix(accent, ground, 0.71),
            mix(accent, ground, 0.85),
        ];
        let bright = mix(accent, 0xffffff, 0.55);
        let letters = [
            head,
            head,
            mix(head, bright, 0.5),
            bright,
            bright,
            mix(bright, accent, 0.5),
            accent,
            accent,
        ]
        .map(|c| readable(c, ground, 4.5));
        let field = mix(ground, accent, 0.07);
        Self {
            ground,
            ramp,
            accent,
            letters,
            letter_shadow: shade(mix(ground, accent, 0.12), -0.5),
            tag: readable(mix(accent, 0xffffff, 0.15), ground, 4.5),
            clock: readable(mix(0xffffff, accent, 0.1), ground, 7.0),
            date: readable(mix(pal.foreground, accent, 0.2), ground, 4.5),
            label: readable(mix(pal.muted, accent, 0.25), ground, 4.5),
            field,
            field_line: mix(field, accent, 0.4),
            focus: readable(mix(accent, 0xffffff, 0.2), field, 3.0),
            entry: readable(mix(0xffffff, accent, 0.1), field, 4.5),
            muted: readable(pal.muted, ground, 4.5),
            warning: readable(warning, ground, 4.5),
            text_shadow: shade(ground, -0.8),
            logo: chrome::Pal::new(ground, pal.foreground, pal.focus),
        }
    }
}

impl Colours {
    /// The chrome NIRUX logo in these colours, at rest, as a PNG with
    /// `s` pixels a logical pixel (see [`chrome::Logo::png`]): what the
    /// boot look (NIRUSPLASH) shows, so GRUB and the boot splash have the
    /// logo of the lock screen, the screensaver and the login screen.
    pub fn logo_png(&self, s: i32) -> Vec<u8> {
        chrome::Logo::new(&self.logo).png(s)
    }

    /// The colours the boot look takes, as `name = "rrggbb"` lines: the
    /// ground, the rain's accent, the clock, the date, the prompt's label,
    /// field, field line, focus and entry, the muted text and the warning.
    pub fn boot_look_toml(&self) -> String {
        let pairs = [
            ("ground", self.ground),
            ("accent", self.accent),
            ("clock", self.clock),
            ("date", self.date),
            ("label", self.label),
            ("field", self.field),
            ("field_line", self.field_line),
            ("focus", self.focus),
            ("entry", self.entry),
            ("muted", self.muted),
            ("warning", self.warning),
        ];
        pairs
            .iter()
            .map(|(k, v)| format!("{k} = \"{:06x}\"\n", v & 0xff_ffff))
            .collect()
    }
}

/// The bits of `text` as ASCII, most significant bit first, eight a
/// character; anything outside ASCII is `?`.
pub fn encode(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| if c.is_ascii() { c as u8 } else { b'?' })
        .flat_map(|b| (0..8).rev().map(move |i| (b >> i) & 1))
        .collect()
}

/// The text of `bits` (whole characters only).
pub fn decode(bits: &[u8]) -> String {
    bits.chunks_exact(8)
        .map(|c| c.iter().fold(0u8, |acc, b| (acc << 1) | (b & 1)) as char)
        .collect()
}

/// Bit `i` of `text`, going round.
fn bit(text: &[u8], i: usize) -> u8 {
    if text.is_empty() {
        return 0;
    }
    let byte = text[(i / 8) % text.len()];
    (byte >> (7 - i % 8)) & 1
}

/// The texts the rain and the band spell, in turn: NIRUX, the tagline,
/// then `time` and `afk` when they are not empty.
pub fn texts(time: &str, afk: &str) -> Vec<String> {
    let mut out = vec!["NIRUX".to_string(), "A MINIMAL X11 DESKTOP".to_string()];
    for extra in [time, afk] {
        let extra = pixfont::plain(extra).trim().to_ascii_uppercase();
        if !extra.is_empty() {
            out.push(extra);
        }
    }
    out
}

/// The time away from the keyboard in the scene's words and the 8x8 retro
/// font's letters: "AFK 17 MIN", and from one hour "AFK 1 H 05 MIN".
pub fn afk_text(seconds: u64) -> String {
    let minutes = seconds / 60;
    let (hours, rest) = (minutes / 60, minutes % 60);
    if hours == 0 {
        format!("AFK {rest} MIN")
    } else {
        format!("AFK {hours} H {rest:02} MIN")
    }
}

/// The time away as NIRULOCK's afkclock shows it, for the calm variant's
/// steady line: "AFK 00:42" (hours and minutes, at most 99 hours).
pub fn afk_clock_text(seconds: u64) -> String {
    let minutes = seconds / 60;
    format!("AFK {:02}:{:02}", (minutes / 60).min(99), minutes % 60)
}

/// The logo's pixel size and the height of the logo with the calm clock
/// under it, on a `w` x `h` monitor in `Role::Logo` (what
/// `Scene::new_calm(w, h, Role::Logo, ..)` draws), for a program that
/// lays its own parts out under them before the scene exists.
pub fn calm_logo_block(w: i32, h: i32) -> (i32, i32) {
    let s = chrome::pixel_size(w.max(16) as u32, h.max(16) as u32);
    let k = ((s as f32 * 1.75).round() as i32).max(2);
    let gap = 4 * s;
    (s, chrome::GRID_H * s + gap + 8 * k + (k / 2).max(1))
}

/// The environment variable that carries the last real input: Unix
/// seconds. NIRUIDLE sets it for the screensaver and the idle lock it
/// starts, from its own input clock, which programs cannot reset.
pub const LAST_INPUT_ENV: &str = "NIRU_LAST_INPUT";

/// Seconds since the Unix epoch, now.
pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// When the person last touched a key, the mouse or the screen, in Unix
/// seconds: [`LAST_INPUT_ENV`] when it is set and sensible, else now minus
/// `x_idle` (the X server's MIT-SCREEN-SAVER idle seconds), else now.
///
/// Call it once, when the screensaver or the lock starts, and show
/// `afk_text(now_unix() - since)` from then on: the wall clock, so the time
/// a laptop slept counts as time away. A manual lock (`niructl lock`) has
/// no variable and the X idle time is the last key press, the lock key.
pub fn last_input_unix(x_idle: Option<u64>) -> u64 {
    last_input_from(
        std::env::var(LAST_INPUT_ENV).ok().as_deref(),
        x_idle,
        now_unix(),
    )
}

/// [`last_input_unix`] with its inputs given (for tests).
pub fn last_input_from(env: Option<&str>, x_idle: Option<u64>, now: u64) -> u64 {
    if let Some(since) = env
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|since| *since > 0 && *since <= now)
    {
        return since;
    }
    now.saturating_sub(x_idle.unwrap_or(0))
}

fn hash(a: u32, b: u32, c: u32) -> u32 {
    super::paint::hash(a ^ super::paint::hash(b.wrapping_mul(0x9e37_79b9) ^ super::paint::hash(c)))
}

fn hash01(a: u32, b: u32, c: u32) -> f32 {
    (hash(a, b, c) >> 8) as f32 / (1u32 << 24) as f32
}

/// One falling drop.
#[derive(Clone, Debug)]
struct Drop {
    start: f32,
    speed: f32,
    len: f32,
    text: Arc<[u8]>,
    offset: usize,
}

impl Drop {
    fn head(&self, t: f32) -> f32 {
        (t - self.start) * self.speed
    }
}

#[derive(Clone, Debug)]
struct Column {
    depth: u8,
    speed: f32,
    drops: Vec<Drop>,
    next: f32,
    n: u32,
}

/// A picture with a coverage, laid over the rain.
#[derive(Clone, Debug, Default)]
struct Layer {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    px: Vec<u32>,
    a: Vec<u8>,
}

impl Layer {
    fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        let n = (w.max(0) * h.max(0)) as usize;
        Self {
            x,
            y,
            w: w.max(0),
            h: h.max(0),
            px: vec![0; n],
            a: vec![0; n],
        }
    }

    fn rect(&self) -> Rect {
        (self.x, self.y, self.w, self.h)
    }

    fn clear(&mut self) {
        self.a.iter_mut().for_each(|a| *a = 0);
    }

    /// Fill a rectangle (layer coordinates).
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for yy in y.max(0)..(y + h).min(self.h) {
            let row = (yy * self.w) as usize;
            for xx in x.max(0)..(x + w).min(self.w) {
                self.px[row + xx as usize] = c;
                self.a[row + xx as usize] = 255;
            }
        }
    }

    /// Lay the layer over `img` inside the picture rectangle `r`.
    fn over(&self, img: &mut Img, r: Rect) {
        let x0 = r.0.max(self.x);
        let y0 = r.1.max(self.y);
        let x1 = (r.0 + r.2).min(self.x + self.w).min(img.w);
        let y1 = (r.1 + r.3).min(self.y + self.h).min(img.h);
        for y in y0.max(0)..y1 {
            let lrow = ((y - self.y) * self.w) as usize;
            let irow = (y * img.w) as usize;
            for x in x0.max(0)..x1 {
                let li = lrow + (x - self.x) as usize;
                match self.a[li] {
                    0 => {}
                    255 => img.px[irow + x as usize] = self.px[li],
                    a => {
                        let at = irow + x as usize;
                        img.px[at] = mix(img.px[at], self.px[li], f32::from(a) / 255.0);
                    }
                }
            }
        }
    }
}

/// Draw `text` in the retro font into `layer` at (`x`, `y`), `px` pixels a
/// font pixel, each font row in `colour(row)`; with `shadow`, a drop shadow
/// first. Returns the width.
fn retro(
    layer: &mut Layer,
    x: i32,
    y: i32,
    px: i32,
    text: &str,
    colour: impl Fn(usize) -> u32,
    shadow: Option<u32>,
) -> i32 {
    let text = pixfont::plain(text);
    let off = (px / 2).max(1);
    for pass in 0..2 {
        let (dx, fixed) = match (pass, shadow) {
            (0, Some(s)) => (off, Some(s)),
            (0, None) => continue,
            _ => (0, None),
        };
        for (k, ch) in text.chars().enumerate() {
            let g = pixfont::glyph(ch);
            for (row, bits) in g.iter().enumerate() {
                for col in 0..8 {
                    if bits & (0x80 >> col) != 0 {
                        let c = fixed.unwrap_or_else(|| colour(row));
                        layer.fill(
                            x + dx + (k as i32 * 8 + col) * px,
                            y + dx + row as i32 * px,
                            px,
                            px,
                            c,
                        );
                    }
                }
            }
        }
    }
    retro_width(px, &text)
}

/// The width of `text` in the retro font (the last glyph column is blank).
fn retro_width(px: i32, text: &str) -> i32 {
    (pixfont::plain(text).chars().count() as i32 * 8 - 1).max(0) * px
}

/// Where the lock's prompt goes, in picture pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PromptGeom {
    /// The whole prompt block (the layer).
    panel: Rect,
    tag: (i32, i32),
    clock: (i32, i32),
    /// The steady time-away line under the clock (`with_afk_line`).
    away: Option<(i32, i32)>,
    date: (i32, i32),
    label: (i32, i32),
    field: Rect,
    entry_px: i32,
    pad: i32,
    status: (i32, i32, i32),
}

impl PromptGeom {
    /// For a logo of pixel size `s` whose bottom (with its shadow) is at
    /// `top`, on a `w`-wide picture.
    fn new(w: i32, top: i32, s: i32, away: bool) -> Self {
        let r = |v: f32| v.round() as i32;
        let tag_px = r(0.75 * s as f32).max(2);
        let clock_px = r(1.6 * s as f32).max(3);
        let small = r(0.55 * s as f32).max(2);
        let entry_px = r(0.65 * s as f32).max(2);
        let pad = (2 * s).max(6);
        let tag_y = top + 3 * s;
        let clock_y = tag_y + 8 * tag_px + 4 * s;
        let away_y = clock_y + 8 * clock_px + 2 * s;
        let date_y = if away {
            away_y + 8 * small + 2 * s
        } else {
            away_y
        };
        let label_y = date_y + 8 * small + 6 * s;
        let field_y = label_y + 8 * small + s;
        let field_h = 8 * entry_px + 2 * pad;
        let field_w = ((w as f32 * 0.3) as i32)
            .max(24 * 8 * entry_px)
            .min(w * 9 / 10);
        let field = ((w - field_w) / 2, field_y, field_w, field_h);
        let status_y = field_y + field_h + 3 * s;
        let step = 8 * small + 3 * small;
        let bottom = status_y + 3 * step;
        let tag_w = retro_width(tag_px, "A MINIMAL X11 DESKTOP");
        let panel_w = (field_w.max(tag_w) + 8 * s).min(w);
        let panel = (
            (w - panel_w) / 2,
            tag_y - s,
            panel_w,
            bottom - tag_y + 2 * s,
        );
        Self {
            panel,
            tag: (tag_y, tag_px),
            clock: (clock_y, clock_px),
            away: away.then_some((away_y, small)),
            date: (date_y, small),
            label: (label_y, small),
            field,
            entry_px,
            pad,
            status: (status_y, small, step),
        }
    }

    fn height_below(&self, top: i32) -> i32 {
        self.panel.1 + self.panel.3 - top
    }
}

/// The logo's state at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Hidden,
    /// Forming, 0..1.
    Forming(f32),
    Rest,
    /// Dissolving, 0..1.
    Going(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct LogoLook {
    /// Which place (the screensaver moves the logo), and its form.
    place: u32,
    form: Form,
    glint: Option<i32>,
}

/// The band's phase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BandPhase {
    Resolving(f32),
    Gliding(f32),
    Dissolving(f32),
}

/// One decoded band.
#[derive(Clone, Debug)]
struct Band {
    n: u32,
    start: f32,
    text: String,
    /// The plate's cell rows (first, last inclusive).
    rows: (i32, i32),
    /// The letters' top, pixel size, start x, and pixels a second (signed).
    y: i32,
    k: i32,
    x0: f32,
    speed: f32,
    layer: Layer,
}

impl Band {
    fn end(&self) -> f32 {
        self.start + RESOLVE + GLIDE + DISSOLVE
    }

    fn phase(&self, t: f32) -> Option<BandPhase> {
        let u = t - self.start;
        if u < 0.0 || t >= self.end() {
            None
        } else if u < RESOLVE {
            Some(BandPhase::Resolving(u / RESOLVE))
        } else if u < RESOLVE + GLIDE {
            Some(BandPhase::Gliding((u - RESOLVE) / GLIDE))
        } else {
            Some(BandPhase::Dissolving((u - RESOLVE - GLIDE) / DISSOLVE))
        }
    }

    /// How dark the plate is (0..1).
    fn plate(&self, t: f32) -> f32 {
        match self.phase(t) {
            None => 0.0,
            Some(BandPhase::Resolving(p)) => (p / 0.6).min(1.0),
            Some(BandPhase::Gliding(_)) => 1.0,
            Some(BandPhase::Dissolving(p)) => ((1.0 - p) / 0.6).min(1.0),
        }
    }
}

/// A pixel that appears (`v` = 0..1 of the way in) at its threshold `th`:
/// hidden, flashing, or shown.
fn turn(v: f32, th: f32) -> Option<bool> {
    let th = th * (1.0 - FLASH);
    if v < th {
        None
    } else if v < th + FLASH {
        Some(true)
    } else {
        Some(false)
    }
}

/// The scene on one monitor.
pub struct Scene {
    pub w: i32,
    pub h: i32,
    role: Role,
    colours: Colours,
    seed: u32,
    reduced: bool,
    /// The cell size, the grid, and its top left.
    cw: i32,
    ch: i32,
    cols: i32,
    rows: i32,
    x0: i32,
    y0: i32,
    img: Img,
    /// The coverage of the glyphs "0" and "1", a cell each.
    glyphs: [Vec<u8>; 2],
    /// The shaded glyphs, by key.
    cache: Vec<Option<Box<[u32]>>>,
    columns: Vec<Column>,
    /// The key each cell shows, and the cells something over them changed.
    drawn: Vec<u16>,
    force: Vec<bool>,
    /// The dim of the prompt's clearing, per cell.
    prompt_dim: Vec<u8>,
    texts: Vec<Arc<[u8]>>,
    text_strings: Vec<String>,
    /// The logo: pixel size, the grid, its picture, where it is.
    s: i32,
    logo: chrome::Logo,
    logo_layer: Layer,
    logo_look: Option<LogoLook>,
    prompt: Option<PromptGeom>,
    prompt_layer: Layer,
    prompt_shown: Option<(Prompt, String, bool)>,
    band: Option<Band>,
    band_due: f32,
    band_n: u32,
    /// The rain's clock (stands still with reduced motion).
    rain_t: f32,
    full: bool,
    /// `haxxrain-calm`: no decoded bands; the logo's monitors show the
    /// clock under the logo (the prompt's monitor has it in the prompt).
    calm: bool,
    /// The calm clock: the text shown, and its layer (forming and
    /// dissolving with the logo).
    clock_shown: Option<(String, String, u32, Form)>,
    clock_layer: Layer,
    /// The calm variant's steady time-away line under the clock.
    afk_line: bool,
    /// Its text, as [`Scene::set_away`] gave it.
    away_text: String,
    /// Cells the rain never enters (`keep_clear`): they stay the ground.
    clear: Vec<bool>,
    /// The logo's top on a `Role::Logo` monitor, when the program places
    /// it (`with_logo_top`).
    logo_top: Option<i32>,
}

impl Scene {
    /// A `w` x `h` scene. `font` is the suite's monospace (without one the
    /// bits are drawn in the retro font). `seed` varies the rain.
    pub fn new(
        w: i32,
        h: i32,
        role: Role,
        colours: Colours,
        font: Option<&TextRenderer>,
        seed: u32,
        reduced: bool,
    ) -> Self {
        let (w, h) = (w.max(16), h.max(16));
        let ch = ((h as f32 / 54.0).round() as i32).clamp(10, 40);
        let cw = ((ch as f32 * 0.78).round() as i32).max(7);
        let cols = (w / cw).max(1);
        let rows = (h / ch).max(1);
        let x0 = (w - cols * cw) / 2;
        let y0 = (h - rows * ch) / 2;
        let glyphs = [glyph_mask('0', cw, ch, font), glyph_mask('1', cw, ch, font)];
        // The logo's size: as large as NIRULOGIN's, smaller when the
        // prompt would not fit under it.
        let mut s = chrome::pixel_size(w as u32, h as u32);
        if role == Role::Saver {
            s = (s * 4 / 5).max(1);
        }
        if role == Role::Prompt {
            while s > 1 {
                let g = PromptGeom::new(w, 0, s, false);
                if chrome::GRID_H * s + g.height_below(0) <= h * 92 / 100 {
                    break;
                }
                s -= 1;
            }
        }
        let logo = chrome::Logo::new(&colours.logo);
        let columns = (0..cols)
            .map(|c| {
                let c = c as u32;
                let d = hash01(seed, c, 1);
                let depth = if d < 0.3 {
                    0
                } else if d < 0.6 {
                    1
                } else if d < 0.85 {
                    2
                } else {
                    3
                };
                let near = depth as f32 / 3.0;
                // Far columns cross the screen in about nine seconds, near
                // ones in five.
                let crossing = 9.0 - 4.0 * near;
                let speed = rows as f32 / crossing * (0.88 + 0.24 * hash01(seed, c, 2));
                Column {
                    depth,
                    speed,
                    drops: Vec::new(),
                    // Already raining at the start.
                    next: -hash01(seed, c, 3) * crossing * 1.3,
                    n: 0,
                }
            })
            .collect();
        let n = (cols * rows) as usize;
        let mut scene = Self {
            w,
            h,
            role,
            colours,
            seed,
            reduced,
            cw,
            ch,
            cols,
            rows,
            x0,
            y0,
            img: Img::new(w, h, 0),
            glyphs,
            cache: vec![None; LEVELS * DEPTH.len() * DIM.len() * 2],
            columns,
            drawn: vec![UNSEEN; n],
            force: vec![false; n],
            prompt_dim: vec![0; n],
            texts: Vec::new(),
            text_strings: Vec::new(),
            s,
            logo,
            logo_layer: Layer::default(),
            logo_look: None,
            prompt: None,
            prompt_layer: Layer::default(),
            prompt_shown: None,
            band: None,
            band_due: BAND_FIRST + 3.0 * hash01(seed, 7, 7),
            band_n: 0,
            rain_t: 0.0,
            full: true,
            calm: false,
            clock_shown: None,
            clock_layer: Layer::default(),
            afk_line: false,
            away_text: String::new(),
            clear: vec![false; n],
            logo_top: None,
        };
        scene.img = Img::new(w, h, scene.colours.ground);
        scene.place_logo(0);
        if role == Role::Prompt {
            let top = scene.logo_layer.y + scene.logo_layer.h;
            let g = PromptGeom::new(w, top, s, false);
            scene.prompt_layer = Layer::new(g.panel.0, g.panel.1, g.panel.2, g.panel.3);
            scene.prompt = Some(g);
            scene.prompt_dim = scene.zone_dims(g.panel, 5);
        }
        if reduced {
            // A still rain: as it stands a while after the start.
            scene.texts_for("", "");
            scene.advance_rain(12.0);
            scene.rain_t = 12.0;
        }
        scene
    }

    /// The calm variant (`haxxrain-calm`): the same rain and logo, no
    /// decoded bands gliding by, and on the logo's monitors (the
    /// screensaver, the lock's other monitors) the clock under the logo.
    pub fn new_calm(
        w: i32,
        h: i32,
        role: Role,
        colours: Colours,
        font: Option<&TextRenderer>,
        seed: u32,
        reduced: bool,
    ) -> Self {
        let mut scene = Self::new(w, h, role, colours, font, seed, reduced);
        scene.calm = true;
        scene.band_due = f32::INFINITY;
        if role != Role::Prompt {
            // The logo makes room for the clock under it.
            scene.place_logo(0);
        }
        scene
    }

    /// Whether this is the calm variant.
    pub fn is_calm(&self) -> bool {
        self.calm
    }

    /// The time-away line's text, as [`afk_clock_text`] writes it ("AFK
    /// 00:42"): shown by a scene made [`Scene::with_afk_line`] from the next
    /// update, nothing when empty. Set it before each update; a text that
    /// did not change draws nothing.
    pub fn set_away(&mut self, text: &str) {
        if self.away_text != text {
            self.away_text.clear();
            self.away_text.push_str(text);
        }
    }

    /// The calm variant with a steady line of the time away under the
    /// clock (its text from [`Scene::set_away`], "AFK 00:42"), in the clock's font and a
    /// dimmer tone. On the prompt's monitor it stands at a fixed place
    /// under the clock; on the logo's monitors it moves only with the
    /// logo and the clock as one block. A plain scene is returned as it is.
    pub fn with_afk_line(mut self) -> Self {
        if !self.calm {
            return self;
        }
        self.afk_line = true;
        if self.role == Role::Prompt {
            // The logo gets smaller when the prompt with the line would
            // not fit under it, as in `new`.
            let mut s = self.s;
            while s > 1 {
                let g = PromptGeom::new(self.w, 0, s, true);
                if chrome::GRID_H * s + g.height_below(0) <= self.h * 92 / 100 {
                    break;
                }
                s -= 1;
            }
            self.s = s;
            self.place_logo(0);
            let top = self.logo_layer.y + self.logo_layer.h;
            let g = PromptGeom::new(self.w, top, s, true);
            self.prompt_layer = Layer::new(g.panel.0, g.panel.1, g.panel.2, g.panel.3);
            self.prompt = Some(g);
            self.prompt_dim = self.zone_dims(g.panel, 5);
            self.prompt_shown = None;
        } else {
            self.place_logo(0);
        }
        self.redraw_all();
        self
    }

    /// On a `Role::Logo` monitor: the logo's top at `y` instead of a little
    /// above the middle, so a program can put its own parts under the logo
    /// (and the calm clock) at [`Scene::block_bottom`]. NIRULOGIN's
    /// `haxxrain-calm` look puts its form there.
    pub fn with_logo_top(mut self, y: i32) -> Self {
        if self.role == Role::Logo {
            self.logo_top = Some(y.max(0));
            self.place_logo(0);
            self.redraw_all();
        }
        self
    }

    /// The bottom of the logo with the calm clock under it.
    pub fn block_bottom(&self) -> i32 {
        self.logo_layer.y + chrome::GRID_H * self.s + self.clock_room()
    }

    /// The rain never enters `r` (and the cells it touches): they stay the
    /// ground, are never redrawn and no changed rectangle covers them, so
    /// a program can draw its own parts there.
    pub fn keep_clear(&mut self, r: Rect) {
        if r.2 <= 0 || r.3 <= 0 {
            return;
        }
        let c0 = ((r.0 - self.x0).div_euclid(self.cw)).max(0);
        let r0 = ((r.1 - self.y0).div_euclid(self.ch)).max(0);
        let c1 = ((r.0 + r.2 - 1 - self.x0).div_euclid(self.cw)).min(self.cols - 1);
        let r1 = ((r.1 + r.3 - 1 - self.y0).div_euclid(self.ch)).min(self.rows - 1);
        for row in r0..=r1 {
            for col in c0..=c1 {
                let i = (row * self.cols + col) as usize;
                self.clear[i] = true;
                self.force[i] = true;
            }
        }
    }

    /// The time-away line's pixel size under a calm clock of size `k`.
    fn away_px(k: i32) -> i32 {
        ((k as f32 * 0.45).round() as i32).max(2)
    }

    /// The calm clock's pixel size and height (font pixels, gap and all).
    fn clock_metrics(&self) -> (i32, i32, i32) {
        // As large as the lock's clock is for its logo, a little smaller.
        let k = ((self.s as f32 * 1.75).round() as i32).max(2);
        let gap = 4 * self.s;
        let away = if self.afk_line {
            8 * Self::away_px(k) + 2 * self.s
        } else {
            0
        };
        (k, gap, gap + 8 * k + (k / 2).max(1) + away)
    }

    /// Room the calm clock takes under the logo (0 without it).
    fn clock_room(&self) -> i32 {
        if self.calm && self.role != Role::Prompt {
            self.clock_metrics().2
        } else {
            0
        }
    }

    pub fn size(&self) -> Rect {
        (0, 0, self.w, self.h)
    }

    pub fn picture(&self) -> &Img {
        &self.img
    }

    /// The cell size (for the callers' traces).
    pub fn cell(&self) -> (i32, i32) {
        (self.cw, self.ch)
    }

    /// Draw everything again at the next update (after an expose).
    pub fn redraw_all(&mut self) {
        self.full = true;
    }

    /// Whether the scene moves (else it changes only with its facts and
    /// the screensaver's minute).
    pub fn moving(&self) -> bool {
        !self.reduced
    }

    /// The band's text and phase at `t`, if one shows.
    pub fn band_at(&self, t: f32) -> Option<(&str, BandPhase)> {
        let b = self.band.as_ref()?;
        Some((b.text.as_str(), b.phase(t)?))
    }

    fn texts_for(&mut self, time: &str, afk: &str) {
        // The lock's prompt shows the clock; only the screensaver's rain
        // carries it.
        let time = if self.role == Role::Saver { time } else { "" };
        let list = texts(time, afk);
        if list != self.text_strings {
            self.texts = list
                .iter()
                .map(|t| Arc::<[u8]>::from(encode_bytes(t)))
                .collect();
            self.text_strings = list;
        }
    }

    /// The logo's top left for place `place`.
    fn logo_origin(&self, place: u32) -> (i32, i32) {
        let (lw, lh) = (chrome::GRID_W * self.s, chrome::GRID_H * self.s);
        // The calm clock under the logo: placed as one block.
        let lh = lh + self.clock_room();
        match self.role {
            Role::Prompt => {
                let g = PromptGeom::new(self.w, 0, self.s, self.afk_line);
                let total = lh + g.height_below(0);
                ((self.w - lw) / 2 + self.s, ((self.h - total) / 2).max(0))
            }
            Role::Logo => (
                (self.w - lw) / 2 + self.s,
                self.logo_top.unwrap_or((self.h - lh) * 44 / 100),
            ),
            Role::Saver => {
                if place == 0 {
                    return ((self.w - lw) / 2 + self.s, (self.h - lh) / 2);
                }
                let mx = (self.w - lw - 4 * self.cw).max(0);
                let my = (self.h - lh - 4 * self.ch).max(0);
                let fx = hash01(self.seed, place, 11);
                let fy = hash01(self.seed, place, 12);
                (
                    2 * self.cw + (fx * mx as f32) as i32,
                    2 * self.ch + (fy * my as f32) as i32,
                )
            }
        }
    }

    fn place_logo(&mut self, place: u32) {
        let (x, y) = self.logo_origin(place);
        self.logo_layer = Layer::new(x, y, chrome::GRID_W * self.s, chrome::GRID_H * self.s);
    }

    /// The logo's look at `t`.
    fn logo_at(&self, t: f32) -> LogoLook {
        if self.reduced {
            let place = if self.role == Role::Saver {
                (t / MOVE_REDUCED).max(0.0) as u32
            } else {
                0
            };
            return LogoLook {
                place,
                form: Form::Rest,
                glint: None,
            };
        }
        let (place, u, period) = if self.role == Role::Saver {
            let place = (t / MOVE_EVERY).max(0.0) as u32;
            (place, t - place as f32 * MOVE_EVERY, MOVE_EVERY)
        } else {
            (0, t, f32::INFINITY)
        };
        let lead = 0.2;
        let going = period - HIDDEN - FORM;
        let form = if u < lead {
            Form::Hidden
        } else if u < lead + FORM {
            Form::Forming((u - lead) / FORM)
        } else if u < going {
            Form::Rest
        } else if u < going + FORM {
            Form::Going((u - going) / FORM)
        } else {
            Form::Hidden
        };
        // Glints: the first a few seconds after forming, then every twenty.
        let glint = (form == Form::Rest)
            .then(|| {
                let since = u - lead - FORM - 2.0;
                if since < 0.0 {
                    return None;
                }
                let p = (since % GLINT_EVERY) / GLINT_TIME;
                let fits = u + GLINT_TIME < going;
                (p < 1.0 && fits).then(|| chrome::glint_at(p))
            })
            .flatten();
        LogoLook { place, form, glint }
    }

    /// The colour of logo grid pixel (`gx`, `gy`) in `look`.
    fn logo_pixel(&self, gx: i32, gy: i32, look: &LogoLook) -> Option<u32> {
        let c = self.logo.colour(gx, gy, look.glint)?;
        let v = match look.form {
            Form::Rest => return Some(c),
            Form::Hidden => return None,
            Form::Forming(p) => p,
            Form::Going(p) => 1.0 - p,
        };
        // Top first, like rain filling it, with some scatter.
        let th = 0.55 * hash01(self.seed ^ 0x1060, gx as u32, gy as u32)
            + 0.45 * gy as f32 / chrome::GRID_H as f32;
        match turn(v, th) {
            None => None,
            Some(true) => Some(self.colours.ramp[0]),
            Some(false) => Some(c),
        }
    }

    /// Render logo grid columns `cols` (inclusive) of the layer in `look`.
    fn render_logo(&mut self, cols: (i32, i32), look: &LogoLook) {
        let s = self.s;
        for gy in 0..chrome::GRID_H {
            for gx in cols.0.max(0)..=cols.1.min(chrome::GRID_W - 1) {
                let c = self.logo_pixel(gx, gy, look);
                for y in gy * s..(gy + 1) * s {
                    let row = (y * self.logo_layer.w) as usize;
                    for x in gx * s..(gx + 1) * s {
                        let i = row + x as usize;
                        match c {
                            Some(c) => {
                                self.logo_layer.px[i] = c;
                                self.logo_layer.a[i] = 255;
                            }
                            None => self.logo_layer.a[i] = 0,
                        }
                    }
                }
            }
        }
    }

    /// The cells under picture rectangle `r` must be drawn again.
    fn touch(&mut self, r: Rect) {
        if r.2 <= 0 || r.3 <= 0 {
            return;
        }
        let c0 = ((r.0 - self.x0).div_euclid(self.cw)).max(0);
        let r0 = ((r.1 - self.y0).div_euclid(self.ch)).max(0);
        let c1 = ((r.0 + r.2 - 1 - self.x0).div_euclid(self.cw)).min(self.cols - 1);
        let r1 = ((r.1 + r.3 - 1 - self.y0).div_euclid(self.ch)).min(self.rows - 1);
        for row in r0..=r1 {
            for col in c0..=c1 {
                self.force[(row * self.cols + col) as usize] = true;
            }
        }
    }

    /// A clearing in the rain around picture rectangle `r`: dim index `k`
    /// inside, softer over two cells around it.
    fn zone_dims(&self, r: Rect, k: u8) -> Vec<u8> {
        let mut out = vec![0u8; (self.cols * self.rows) as usize];
        self.add_zone(&mut out, r, k);
        out
    }

    fn add_zone(&self, out: &mut [u8], r: Rect, k: u8) {
        let c0 = (r.0 - self.x0).div_euclid(self.cw);
        let r0 = (r.1 - self.y0).div_euclid(self.ch);
        let c1 = (r.0 + r.2 - 1 - self.x0).div_euclid(self.cw);
        let r1 = (r.1 + r.3 - 1 - self.y0).div_euclid(self.ch);
        for row in (r0 - 2).max(0)..=(r1 + 2).min(self.rows - 1) {
            for col in (c0 - 2).max(0)..=(c1 + 2).min(self.cols - 1) {
                let out_by = (c0 - col).max(col - c1).max(r0 - row).max(row - r1).max(0);
                let v = match out_by {
                    0 => k,
                    1 => k.div_ceil(2) + 1,
                    _ => k / 3 + 1,
                }
                .min(k);
                let i = (row * self.cols + col) as usize;
                out[i] = out[i].max(v);
            }
        }
    }

    /// The calm clock under the logo: drawn again when the time, the
    /// logo's place or its form changes; it forms and dissolves with the
    /// logo, top first, like rain filling it.
    fn step_clock(&mut self, time: &str, away: &str, look: &LogoLook) {
        if self.clock_room() == 0 {
            return;
        }
        let away = if self.afk_line { away } else { "" };
        let key = (time.to_string(), away.to_string(), look.place, look.form);
        if self.clock_shown.as_ref() == Some(&key) {
            return;
        }
        let before = self.clock_layer.rect();
        let (k, gap, room) = self.clock_metrics();
        let ak = Self::away_px(k);
        let tw = retro_width(k, time).max(retro_width(ak, away));
        let lw = chrome::GRID_W * self.s;
        // Under the logo's letters (the grid has the shadow on its right
        // and bottom), centred on them.
        let cx = self.logo_layer.x + (lw - self.s * (chrome::SHADOW + 2)) / 2;
        let x = (cx - tw / 2 - k).max(0);
        let y = self.logo_layer.y + self.logo_layer.h + gap - k;
        let mut layer = Layer::new(x, y, tw + 3 * k, room - gap + 2 * k);
        let c = self.colours.clone();
        if look.form != Form::Hidden {
            let x = k + (tw - retro_width(k, time)) / 2;
            retro(&mut layer, x, k, k, time, |_| c.clock, Some(c.text_shadow));
            if !away.is_empty() {
                // Under the clock, centred on it, in the date's dimmer tone.
                let ax = k + (tw - retro_width(ak, away)) / 2;
                let ay = k + 8 * k + (k / 2).max(1) + 2 * self.s;
                retro(
                    &mut layer,
                    ax,
                    ay,
                    ak,
                    away,
                    |_| c.date,
                    Some(c.text_shadow),
                );
            }
        }
        let v = match look.form {
            Form::Rest | Form::Hidden => None,
            Form::Forming(p) => Some(p),
            Form::Going(p) => Some(1.0 - p),
        };
        if let Some(v) = v {
            // Font pixel by font pixel, top first with some scatter.
            let rows = (layer.h / k).max(1);
            for by in 0..rows {
                for bx in 0..(layer.w / k).max(1) {
                    let th = 0.55 * hash01(self.seed ^ 0xc10c, bx as u32, by as u32)
                        + 0.45 * by as f32 / rows as f32;
                    let state = turn(v, th);
                    for yy in by * k..((by + 1) * k).min(layer.h) {
                        for xx in bx * k..((bx + 1) * k).min(layer.w) {
                            let i = (yy * layer.w + xx) as usize;
                            if layer.a[i] == 0 {
                                continue;
                            }
                            match state {
                                None => layer.a[i] = 0,
                                Some(true) => layer.px[i] = c.ramp[0],
                                Some(false) => {}
                            }
                        }
                    }
                }
            }
        }
        self.clock_layer = layer;
        self.touch(before);
        self.touch(self.clock_layer.rect());
        self.clock_shown = Some(key);
    }

    /// Start, run and end the decoded bands. A band starts when it is
    /// due, not when a frame happens to come, so the picture at a time is
    /// the same however the frames fell.
    fn step_band(&mut self, t: f32) {
        if self.reduced || self.calm {
            return;
        }
        loop {
            if self.band.as_ref().is_some_and(|b| t >= b.end()) {
                let b = self.band.take().expect("checked");
                self.touch(b.layer.rect());
                for row in b.rows.0..=b.rows.1 {
                    self.touch((0, self.y0 + row * self.ch, self.w, self.ch));
                }
                self.band_due =
                    b.end() + BAND_GAP.0 + (BAND_GAP.1 - BAND_GAP.0) * hash01(self.seed, b.n, 21);
                continue;
            }
            if self.band.is_none() && t >= self.band_due && !self.text_strings.is_empty() {
                let n = self.band_n;
                self.band_n += 1;
                let due = self.band_due;
                match self.new_band(n, due) {
                    Some(b) => self.band = Some(b),
                    None => self.band_due = due + 3.0,
                }
                continue;
            }
            break;
        }
        let Some(mut b) = self.band.take() else {
            return;
        };
        let old = b.layer.rect();
        let x = b.x0 + b.speed * (t - b.start);
        b.layer.x = x.round() as i32;
        self.render_band(&mut b, t);
        self.touch(old);
        self.touch(b.layer.rect());
        self.band = Some(b);
    }

    /// The cell rows a band must stay clear of: the logo where it is and
    /// where it goes next, and the prompt.
    fn busy_rows(&self, t: f32) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        let lh = chrome::GRID_H * self.s;
        let mut places = vec![self.logo_at(t).place];
        places.push(self.logo_at(t + RESOLVE + GLIDE + DISSOLVE + 1.0).place);
        for p in places {
            let (_, y) = self.logo_origin(p);
            out.push((y, y + lh));
        }
        if let Some(g) = self.prompt {
            out.push((g.panel.1, g.panel.1 + g.panel.3));
        }
        out.iter()
            .map(|&(a, b)| {
                (
                    (a - self.y0).div_euclid(self.ch) - 2,
                    (b - self.y0).div_euclid(self.ch) + 2,
                )
            })
            .collect()
    }

    fn new_band(&mut self, n: u32, t: f32) -> Option<Band> {
        let count = self.text_strings.len();
        let i = n as usize % count;
        let text = self.text_strings[i].clone();
        let chars = pixfont::plain(&text).chars().count().max(1) as i32;
        let grid_w = self.cols * self.cw;
        let k = ((self.ch as f32 * 0.42).round() as i32)
            .min(grid_w * 6 / 10 / (chars * 8))
            .max(2);
        let text_w = retro_width(k, &text);
        let text_h = 8 * k;
        let band_rows = (text_h + self.ch).div_euclid(self.ch) + 1;
        let busy = self.busy_rows(t);
        let free = |r0: i32| {
            r0 >= 1
                && r0 + band_rows < self.rows
                && busy.iter().all(|&(a, b)| r0 + band_rows - 1 < a || r0 > b)
        };
        let r0 = (0..16)
            .map(|i| 1 + (hash(self.seed, n, 30 + i) % self.rows.max(1) as u32) as i32)
            .find(|&r| free(r))?;
        let rows = (r0, r0 + band_rows - 1);
        let plate_y = self.y0 + r0 * self.ch;
        let y = plate_y + (band_rows * self.ch - text_h) / 2;
        let room = (grid_w - text_w - 2 * self.cw).max(0) as f32;
        let travel = room.min(grid_w as f32 * 0.22);
        let left = self.x0 + self.cw;
        // Alternate the direction; start where the whole glide stays on
        // the screen.
        let rightwards = n % 2 == 0;
        let slack = room - travel;
        let base = left as f32 + slack * hash01(self.seed, n, 40);
        let (x0, speed) = if rightwards {
            (base, travel / (RESOLVE + GLIDE + DISSOLVE))
        } else {
            (base + travel, -travel / (RESOLVE + GLIDE + DISSOLVE))
        };
        let shadow = (k / 2).max(1);
        Some(Band {
            n,
            start: t,
            text,
            rows,
            y,
            k,
            x0,
            speed,
            layer: Layer::new(x0.round() as i32, y, text_w + shadow + 1, text_h + shadow),
        })
    }

    fn render_band(&self, b: &mut Band, t: f32) {
        b.layer.clear();
        let Some(phase) = b.phase(t) else {
            return;
        };
        let v = match phase {
            BandPhase::Resolving(p) => p,
            BandPhase::Gliding(_) => 1.0,
            BandPhase::Dissolving(p) => 1.0 - p,
        };
        let k = b.k;
        let shadow = (k / 2).max(1);
        // A dot matrix at larger sizes: a hair of ground between pixels.
        let dot = if k >= 5 { k - 1 } else { k };
        let text = pixfont::plain(&b.text);
        let mut lit = Vec::new();
        for (i, ch) in text.chars().enumerate() {
            for (row, bits) in pixfont::glyph(ch).iter().enumerate() {
                for col in 0..8 {
                    if bits & (0x80 >> col) == 0 {
                        continue;
                    }
                    let id = ((i * 8 + row) * 8 + col) as u32;
                    let th = hash01(self.seed ^ b.n.wrapping_mul(0x51ed), id, 50);
                    if let Some(flash) = turn(v, th) {
                        lit.push(((i as i32 * 8 + col as i32) * k, row as i32 * k, row, flash));
                    }
                }
            }
        }
        for &(x, y, _, flash) in &lit {
            if !flash {
                b.layer
                    .fill(x + shadow, y + shadow, dot, dot, self.colours.letter_shadow);
            }
        }
        for &(x, y, row, flash) in &lit {
            let c = if flash {
                self.colours.ramp[0]
            } else {
                self.colours.letters[row]
            };
            b.layer.fill(x, y, dot, dot, c);
        }
    }

    /// The lock's prompt into its layer, when it changed; marks what moved.
    fn step_prompt(&mut self, t: f32, time: &str, away: &str, prompt: Option<&Prompt>) {
        let (Some(g), Some(p)) = (self.prompt, prompt) else {
            return;
        };
        let cursor = self.reduced || p.entry.is_empty() || (t / BLINK) as i64 % 2 == 0;
        let away = if g.away.is_some() { away } else { "" };
        let key = (p.clone(), format!("{time}\n{away}"), cursor);
        if self.prompt_shown.as_ref() == Some(&key) {
            return;
        }
        let before = (self.prompt_layer.px.clone(), self.prompt_layer.a.clone());
        let c = self.colours.clone();
        let layer = &mut self.prompt_layer;
        layer.clear();
        let (lx, ly) = (layer.x, layer.y);
        let centre = |w: i32| (g.panel.2 - w) / 2;
        let (ty, tp) = g.tag;
        let tag = "A MINIMAL X11 DESKTOP";
        retro(
            layer,
            centre(retro_width(tp, tag)),
            ty - ly,
            tp,
            tag,
            |_| c.tag,
            Some(c.text_shadow),
        );
        let (cy, cp) = g.clock;
        retro(
            layer,
            centre(retro_width(cp, time)),
            cy - ly,
            cp,
            time,
            |_| c.clock,
            Some(c.text_shadow),
        );
        if let Some((ay, ap)) = g.away {
            retro(
                layer,
                centre(retro_width(ap, away)),
                ay - ly,
                ap,
                away,
                |_| c.date,
                Some(c.text_shadow),
            );
        }
        let (dy, dp) = g.date;
        let date = p.date.to_uppercase();
        retro(
            layer,
            centre(retro_width(dp, &date)),
            dy - ly,
            dp,
            &date,
            |_| c.date,
            Some(c.text_shadow),
        );
        let (fx, fy, fw, fh) = (g.field.0 - lx, g.field.1 - ly, g.field.2, g.field.3);
        let (lyy, lp) = g.label;
        retro(
            layer,
            fx,
            lyy - ly,
            lp,
            &p.label,
            |_| c.label,
            Some(c.text_shadow),
        );
        // The field: a plate with a frame, the echo, a block cursor, the
        // keyboard layout on the right.
        let line = if p.wrong { c.warning } else { c.focus };
        let bw = (g.entry_px / 2).max(2);
        layer.fill(fx, fy, fw, fh, line);
        layer.fill(fx + bw, fy + bw, fw - 2 * bw, fh - 2 * bw, c.field);
        let ep = g.entry_px;
        let inner_y = fy + g.pad;
        let mut right = fx + fw - g.pad;
        if let Some(kb) = &p.keyboard {
            let label = format!("[{}]", kb.to_uppercase());
            let w = retro_width(ep, &label);
            right -= w;
            retro(layer, right, inner_y, ep, &label, |_| c.muted, None);
            right -= 2 * ep;
        }
        let room = ((right - fx - g.pad) / (8 * ep)).max(1) as usize - 1;
        let echo: String = pixfont::plain(&p.entry);
        let n = echo.chars().count();
        let shown: String = echo.chars().skip(n.saturating_sub(room)).collect();
        let w = if shown.is_empty() {
            0
        } else {
            retro(layer, fx + g.pad, inner_y, ep, &shown, |_| c.entry, None) + ep
        };
        if cursor {
            layer.fill(fx + g.pad + w, inner_y, 7 * ep, 7 * ep, c.focus);
        }
        let (sy, sp, step) = g.status;
        for (i, (text, tone)) in p.status.iter().take(3).enumerate() {
            let colour = match tone {
                Tone::Warning => c.warning,
                Tone::Muted => c.muted,
                Tone::Accent => c.tag,
            };
            let text = pixfont::plain(text).to_uppercase();
            let max = (g.panel.2 / (8 * sp)).max(1) as usize;
            let text: String = text.chars().take(max).collect();
            retro(
                layer,
                centre(retro_width(sp, &text)),
                sy - ly + i as i32 * step,
                sp,
                &text,
                |_| colour,
                Some(c.text_shadow),
            );
        }
        // Only what changed goes out.
        let (w, h) = (layer.w, layer.h);
        let mut bbox: Option<(i32, i32, i32, i32)> = None;
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                let same = before.1.get(i) == Some(&layer.a[i])
                    && (layer.a[i] == 0 || before.0.get(i) == Some(&layer.px[i]));
                if !same {
                    bbox = Some(match bbox {
                        None => (x, y, x, y),
                        Some((a, b, c2, d)) => (a.min(x), b.min(y), c2.max(x), d.max(y)),
                    });
                }
            }
        }
        self.prompt_shown = Some(key);
        if let Some((a, b, c2, d)) = bbox {
            self.touch((lx + a, ly + b, c2 - a + 1, d - b + 1));
        }
    }

    /// Spawn and retire drops up to rain time `t`.
    fn advance_rain(&mut self, t: f32) {
        let rows = self.rows as f32;
        let seed = self.seed;
        let texts = &self.texts;
        for (c, col) in self.columns.iter_mut().enumerate() {
            col.drops.retain(|d| d.head(t) - d.len <= rows);
            while col.next <= t && !texts.is_empty() {
                let n = col.n;
                col.n += 1;
                let c32 = c as u32;
                let speed = col.speed * (0.9 + 0.2 * hash01(seed, c32, 100 + n));
                let len = 6.0 + rows * 0.42 * hash01(seed, c32, 200 + n);
                let text = texts[(c + n as usize) % texts.len()].clone();
                let offset = 8 * (hash(seed, c32, 300 + n) as usize % text.len().max(1));
                let start = col.next;
                // The next drop: sometimes before this one has left (two in
                // a column), sometimes after a pause.
                let f = 0.35 + 0.95 * hash01(seed, c32, 400 + n);
                col.next = start + (len + rows * f) / speed;
                let d = Drop {
                    start,
                    speed,
                    len,
                    text,
                    offset,
                };
                if d.head(t) - d.len <= rows {
                    col.drops.push(d);
                }
            }
        }
    }

    /// The key of cell (`col`, `row`) at rain time `t` and dim `dim`.
    fn cell_key(&self, col: usize, row: i32, t: f32, dim: u8) -> u16 {
        let c = &self.columns[col];
        // The nearest head above the cell decides: (distance, length, bit).
        let mut best: Option<(f32, f32, u8)> = None;
        for d in &c.drops {
            let dist = d.head(t) - row as f32;
            if dist < 0.0 || dist >= d.len {
                continue;
            }
            if best.is_none_or(|b| dist < b.0) {
                best = Some((dist, d.len, bit(&d.text, d.offset + row as usize)));
            }
        }
        let Some((dist, len, b)) = best else {
            return BLANK;
        };
        // The tail's shade: from bright behind the head to faint at its end.
        let level = if dist < 1.0 {
            0
        } else {
            (1 + ((dist - 1.0) / (len - 1.0).max(1.0) * (LEVELS - 1) as f32) as usize)
                .min(LEVELS - 1)
        };
        let depth = usize::from(c.depth);
        (((level * DEPTH.len() + depth) * DIM.len() + usize::from(dim)) * 2 + usize::from(b)) as u16
    }

    fn shaded(&mut self, key: u16) {
        let k = usize::from(key);
        if self.cache[k].is_none() {
            let b = k % 2;
            let rest = k / 2;
            let dim = rest % DIM.len();
            let rest = rest / DIM.len();
            let depth = rest % DEPTH.len();
            let level = rest / DEPTH.len();
            let g = self.colours.ground;
            let colour = mix(g, self.colours.ramp[level], DEPTH[depth] * DIM[dim]);
            let px: Box<[u32]> = self.glyphs[b]
                .iter()
                .map(|&a| match a {
                    0 => g,
                    255 => colour,
                    a => mix(g, colour, f32::from(a) / 255.0),
                })
                .collect();
            self.cache[k] = Some(px);
        }
    }

    /// Bring the scene to `t` (seconds since it started) and return the
    /// picture rectangles that changed (the whole picture the first time).
    pub fn update(&mut self, t: f32, facts: &Facts) -> Vec<Rect> {
        if !self.reduced {
            self.texts_for(facts.time, facts.afk);
            self.rain_t = t;
            self.advance_rain(t);
        } else if self.texts.is_empty() {
            self.texts_for(facts.time, facts.afk);
        }
        let rain_t = self.rain_t;
        // The logo.
        let look = self.logo_at(t);
        let old = self.logo_look;
        if old.map(|o| o.place) != Some(look.place) {
            let before = self.logo_layer.rect();
            if old.is_some() {
                self.touch(before);
            }
            self.place_logo(look.place);
        }
        let all = (0, chrome::GRID_W - 1);
        match old {
            Some(o) if o.place == look.place && o.form == look.form && o.form == Form::Rest => {
                if o.glint != look.glint {
                    let span = |g: Option<i32>| g.map(chrome::glint_columns);
                    for cols in [span(o.glint), span(look.glint)].into_iter().flatten() {
                        self.render_logo(cols, &look);
                        let s = self.s;
                        let r = (
                            self.logo_layer.x + cols.0 * s,
                            self.logo_layer.y,
                            (cols.1 - cols.0 + 1) * s,
                            self.logo_layer.h,
                        );
                        self.touch(r);
                    }
                }
            }
            Some(o) if o == look => {}
            _ => {
                self.render_logo(all, &look);
                self.touch(self.logo_layer.rect());
            }
        }
        self.logo_look = Some(look);
        let away = std::mem::take(&mut self.away_text);
        self.step_clock(facts.time, &away, &look);
        self.step_band(t);
        self.step_prompt(t, facts.time, &away, facts.prompt);
        self.away_text = away;
        // Each cell's dim: the prompt's clearing, the logo's and the band's.
        let mut dims = self.prompt_dim.clone();
        let strength = match look.form {
            Form::Rest => 1.0,
            Form::Hidden => 0.0,
            Form::Forming(p) => p,
            Form::Going(p) => 1.0 - p,
        };
        let k = (3.0 * strength).round() as u8;
        if k > 0 {
            let r = self.logo_layer.rect();
            self.add_zone(&mut dims, r, k);
            if self.clock_layer.w > 0 {
                let r = self.clock_layer.rect();
                self.add_zone(&mut dims, r, k);
            }
        }
        if let Some(b) = &self.band {
            let k = (5.0 * b.plate(t)).round() as u8;
            if k > 0 {
                for row in b.rows.0..=b.rows.1 {
                    let edge = row == b.rows.0 || row == b.rows.1;
                    let v = if edge { k.div_ceil(2) } else { k };
                    for col in 0..self.cols {
                        let i = (row * self.cols + col) as usize;
                        dims[i] = dims[i].max(v);
                    }
                }
            }
        }
        let full = std::mem::take(&mut self.full);
        if full {
            let g = self.colours.ground;
            self.img.px.iter_mut().for_each(|p| *p = g);
            self.drawn.iter_mut().for_each(|d| *d = UNSEEN);
        }
        let mut dirty = vec![false; self.drawn.len()];
        for row in 0..self.rows {
            for col in 0..self.cols {
                let i = (row * self.cols + col) as usize;
                let key = if self.clear[i] {
                    BLANK
                } else {
                    self.cell_key(col as usize, row, rain_t, dims[i])
                };
                // A blank cell is the ground whatever its dim.
                if key == self.drawn[i] && !self.force[i] {
                    continue;
                }
                self.drawn[i] = key;
                self.force[i] = false;
                dirty[i] = true;
                self.draw_cell(col, row, key);
            }
        }
        if full {
            return vec![self.size()];
        }
        self.rects(&dirty)
    }

    fn draw_cell(&mut self, col: i32, row: i32, key: u16) {
        let (x, y) = (self.x0 + col * self.cw, self.y0 + row * self.ch);
        let (cw, ch, w) = (self.cw, self.ch, self.img.w);
        if key == BLANK {
            let g = self.colours.ground;
            for yy in 0..ch {
                let at = ((y + yy) * w + x) as usize;
                self.img.px[at..at + cw as usize].fill(g);
            }
        } else {
            self.shaded(key);
            let src = self.cache[usize::from(key)].as_deref().expect("shaded");
            for yy in 0..ch {
                let at = ((y + yy) * w + x) as usize;
                let from = (yy * cw) as usize;
                self.img.px[at..at + cw as usize].copy_from_slice(&src[from..from + cw as usize]);
            }
        }
        let r = (x, y, cw, ch);
        let hits =
            |l: &Layer| l.w > 0 && x < l.x + l.w && l.x < x + cw && y < l.y + l.h && l.y < y + ch;
        if hits(&self.logo_layer) {
            self.logo_layer.over(&mut self.img, r);
        }
        if hits(&self.clock_layer) {
            self.clock_layer.over(&mut self.img, r);
        }
        if let Some(b) = &self.band {
            if hits(&b.layer) {
                b.layer.over(&mut self.img, r);
            }
        }
        if hits(&self.prompt_layer) {
            self.prompt_layer.over(&mut self.img, r);
        }
    }

    /// The dirty cells as picture rectangles. The rain changes down its
    /// columns, so runs go down each column (across gaps of up to four
    /// cells: resending a few unchanged cells is cheaper than another
    /// request), and neighbouring columns with the same run are joined.
    fn rects(&self, dirty: &[bool]) -> Vec<Rect> {
        const GAP: i32 = 4;
        let mut open: Vec<(i32, i32, i32, i32)> = Vec::new();
        let mut done = Vec::new();
        for col in 0..self.cols {
            let at = |row: i32| dirty[(row * self.cols + col) as usize];
            let mut runs = Vec::new();
            let mut row = 0;
            while row < self.rows {
                if !at(row) {
                    row += 1;
                    continue;
                }
                let start = row;
                let mut end = row;
                let mut k = row + 1;
                while k < self.rows && k <= end + GAP {
                    // Never across a cell kept clear (`keep_clear`): what
                    // the program draws there is not the scene's.
                    if self.clear[(k * self.cols + col) as usize] {
                        break;
                    }
                    if at(k) {
                        end = k;
                    }
                    k += 1;
                }
                runs.push((start, end));
                row = end + 1;
            }
            let mut next = Vec::new();
            for (r0, r1) in runs {
                if let Some(pos) = open
                    .iter()
                    .position(|o| o.2 == r0 && o.3 == r1 && o.1 == col - 1)
                {
                    let mut o = open.swap_remove(pos);
                    o.1 = col;
                    next.push(o);
                } else {
                    next.push((col, col, r0, r1));
                }
            }
            done.append(&mut open);
            open = next;
        }
        done.append(&mut open);
        done.into_iter()
            .map(|(c0, c1, r0, r1)| {
                (
                    self.x0 + c0 * self.cw,
                    self.y0 + r0 * self.ch,
                    (c1 - c0 + 1) * self.cw,
                    (r1 - r0 + 1) * self.ch,
                )
            })
            .collect()
    }

    /// The bits a column shows, top to bottom (`None` for a blank cell),
    /// for the tests.
    #[cfg(test)]
    fn column_bits(&self, col: usize) -> Vec<Option<u8>> {
        (0..self.rows)
            .map(|row| {
                let key = self.drawn[(row * self.cols) as usize + col];
                (key < UNSEEN).then_some((key % 2) as u8)
            })
            .collect()
    }
}

/// The bytes of `text` the rain spells (ASCII, `?` for anything else).
fn encode_bytes(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| if c.is_ascii() { c as u8 } else { b'?' })
        .collect()
}

/// The coverage of `ch` centred in a `cw` x `ch_` cell, in `font`, or in
/// the retro font without one.
fn glyph_mask(c: char, cw: i32, ch_: i32, font: Option<&TextRenderer>) -> Vec<u8> {
    let n = (cw * ch_) as usize;
    if let Some(font) = font {
        let mut size = ch_ as f32 * 0.86;
        for _ in 0..8 {
            let mut f = font.at_size(size);
            if let Some((l, t, r, b)) = f.ink(&c.to_string()) {
                let (iw, ih) = (r - l, b - t);
                if iw <= cw - 2 && ih as f32 <= ch_ as f32 * 0.7 {
                    let mut buf = vec![0u32; n];
                    let left = (cw - iw) / 2 - l;
                    let base = (ch_ - ih) / 2 - t;
                    f.composite(&mut buf, cw as usize, left, base, &c.to_string(), 0xffffff);
                    return buf.iter().map(|p| (p & 255) as u8).collect();
                }
            }
            size *= 0.92;
        }
    }
    // The retro font, as large as fits.
    let k = (cw / 8).min(ch_ * 7 / 10 / 8).max(1);
    let g = pixfont::glyph(c);
    let (ox, oy) = ((cw - 8 * k) / 2, (ch_ - 8 * k) / 2);
    let mut out = vec![0u8; n];
    for (row, bits) in g.iter().enumerate() {
        for col in 0..8 {
            if bits & (0x80 >> col) != 0 {
                for y in 0..k {
                    for x in 0..k {
                        let (px, py) = (ox + col * k + x, oy + row as i32 * k + y);
                        if px >= 0 && py >= 0 && px < cw && py < ch_ {
                            out[(py * cw + px) as usize] = 255;
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> Option<TextRenderer> {
        let path = [
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        ]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())?;
        TextRenderer::new(path, 16.0, &x11rb::protocol::xproto::Setup::default()).ok()
    }

    fn colours() -> Colours {
        Colours::new(&Palette::default(), 0xd7b36a)
    }

    fn facts<'a>(prompt: Option<&'a Prompt>) -> Facts<'a> {
        Facts {
            time: "21:45",
            afk: "AFK 17 MIN",
            prompt,
        }
    }

    fn prompt() -> Prompt {
        Prompt {
            date: "Sun 13 Dec 2026".into(),
            label: "PASSWORD".into(),
            entry: "****".into(),
            keyboard: Some("se".into()),
            wrong: false,
            status: vec![("1 failed attempt".into(), Tone::Muted)],
        }
    }

    fn run(scene: &mut Scene, from: f32, to: f32, f: &Facts) {
        let mut t = from;
        while t < to {
            scene.update(t, f);
            t += 1.0 / FPS;
        }
    }

    #[test]
    fn the_lock_and_saver_texts_round_trip_through_their_bits() {
        let saver = texts("21:45", "AFK 17 MIN");
        assert_eq!(
            saver,
            ["NIRUX", "A MINIMAL X11 DESKTOP", "21:45", "AFK 17 MIN"]
        );
        let lock = texts("", "AFK 1 H 05 MIN");
        assert_eq!(lock, ["NIRUX", "A MINIMAL X11 DESKTOP", "AFK 1 H 05 MIN"]);
        for text in saver.iter().chain(&lock) {
            let bits = encode(text);
            assert_eq!(bits.len(), text.len() * 8);
            assert!(bits.iter().all(|b| *b <= 1));
            assert_eq!(&decode(&bits), text);
            let bytes = encode_bytes(text);
            let again: Vec<u8> = (0..bits.len()).map(|i| bit(&bytes, i)).collect();
            assert_eq!(again, bits);
            // Every letter has its own glyph in the 8x8 retro font.
            assert!(pixfont::covers(text), "{text}");
        }
        // "N" is 0x4e.
        assert_eq!(encode("N"), [0, 1, 0, 0, 1, 1, 1, 0]);
        // Nothing away yet and no clock: the two fixed texts only.
        assert_eq!(texts("", "").len(), 2);
        assert_eq!(decode(&encode("Å")), "?");
    }

    #[test]
    fn afk_text_counts_whole_minutes_then_hours() {
        assert_eq!(afk_text(0), "AFK 0 MIN");
        assert_eq!(afk_text(59), "AFK 0 MIN");
        assert_eq!(afk_text(59 * 60), "AFK 59 MIN");
        assert_eq!(afk_text(60 * 60 - 1), "AFK 59 MIN");
        assert_eq!(afk_text(60 * 60), "AFK 1 H 00 MIN");
        assert_eq!(afk_text(61 * 60), "AFK 1 H 01 MIN");
        assert_eq!(afk_text(65 * 60 + 30), "AFK 1 H 05 MIN");
        assert_eq!(afk_text(3 * 3600 + 5 * 60), "AFK 3 H 05 MIN");
        assert_eq!(afk_text(24 * 3600), "AFK 24 H 00 MIN");
        for s in [0, 59 * 60, 3600, 61 * 60, 100 * 3600 + 59 * 60] {
            assert!(pixfont::covers(&afk_text(s)));
        }
    }

    #[test]
    fn the_last_input_comes_from_niruidle_or_the_x_idle_time() {
        let now = 1_800_000_000;
        // NIRUIDLE's clock wins.
        assert_eq!(
            last_input_from(Some("1799999000"), Some(5), now),
            1_799_999_000
        );
        assert_eq!(
            last_input_from(Some(" 1799999000\n"), None, now),
            1_799_999_000
        );
        // Unparsable, zero or in the future: the X idle time.
        assert_eq!(last_input_from(Some("soon"), Some(900), now), now - 900);
        assert_eq!(last_input_from(Some("0"), Some(900), now), now - 900);
        assert_eq!(
            last_input_from(Some("1800000060"), Some(900), now),
            now - 900
        );
        assert_eq!(last_input_from(Some(""), Some(900), now), now - 900);
        // Nothing known: now.
        assert_eq!(last_input_from(None, None, now), now);
        assert_eq!(last_input_from(None, Some(u64::MAX), now), 0);
    }

    #[test]
    fn a_column_spells_its_text_top_down() {
        let mut scene = Scene::new(640, 400, Role::Saver, colours(), None, 7, false);
        let f = facts(None);
        scene.update(20.0, &f);
        let mut checked = 0;
        for col in 0..scene.cols as usize {
            let column = &scene.columns[col];
            if column.drops.len() != 1 {
                continue;
            }
            let d = column.drops[0].clone();
            let shown = scene.column_bits(col);
            let head = d.head(20.0);
            let mut word = Vec::new();
            for (row, b) in shown.iter().enumerate() {
                let dist = head - row as f32;
                if !(0.0..d.len).contains(&dist) {
                    continue;
                }
                // Under the logo's clearing the bit is still there.
                assert_eq!(
                    *b,
                    Some(bit(&d.text, d.offset + row)),
                    "column {col} row {row}"
                );
                if (d.offset + row) % 8 == 0 || !word.is_empty() {
                    word.push(b.unwrap());
                }
            }
            let text: String = d.text.iter().map(|&b| b as char).collect();
            let decoded = decode(&word);
            let twice = format!("{text}{text}");
            assert!(twice.contains(&decoded), "{decoded:?} in {text:?}");
            checked += 1;
        }
        assert!(checked > 5, "{checked}");
    }

    #[test]
    fn a_seed_composes_the_same_picture_however_the_frames_fall() {
        let p = prompt();
        let f = facts(Some(&p));
        let mut a = Scene::new(800, 600, Role::Prompt, colours(), None, 42, false);
        let mut b = Scene::new(800, 600, Role::Prompt, colours(), None, 42, false);
        run(&mut a, 0.0, 9.0, &f);
        a.update(9.0, &f);
        b.update(0.0, &f);
        b.update(9.0, &f);
        assert_eq!(a.picture(), b.picture());
        let mut c = Scene::new(800, 600, Role::Prompt, colours(), None, 43, false);
        c.update(9.0, &f);
        assert_ne!(a.picture(), c.picture());
    }

    #[test]
    fn a_band_resolves_glides_and_dissolves_one_text_at_a_time() {
        let f = facts(None);
        let mut scene = Scene::new(1280, 720, Role::Saver, colours(), None, 3, false);
        let mut seen: Vec<String> = Vec::new();
        let mut phases: Vec<u8> = Vec::new();
        let mut xs: Vec<i32> = Vec::new();
        let mut t = 0.0;
        while t < 120.0 {
            scene.update(t, &f);
            if let Some((text, phase)) = scene.band_at(t) {
                if seen.last().map(String::as_str) != Some(text) {
                    seen.push(text.to_string());
                    phases.clear();
                    xs.clear();
                }
                let k = match phase {
                    BandPhase::Resolving(_) => 0,
                    BandPhase::Gliding(_) => 1,
                    BandPhase::Dissolving(_) => 2,
                };
                if phases.last() != Some(&k) {
                    phases.push(k);
                }
                // It never goes back.
                assert!(phases.windows(2).all(|w| w[0] < w[1]), "{phases:?}");
                let b = scene.band.as_ref().unwrap();
                xs.push(b.layer.x);
                if k == 1 {
                    // Gliding: every letter pixel shows.
                    let lit = b.layer.a.iter().filter(|a| **a == 255).count();
                    assert!(lit > 0);
                }
                // Clear of the logo.
                let logo = scene.logo_layer.rect();
                let top = scene.y0 + b.rows.0 * scene.ch;
                let bottom = scene.y0 + (b.rows.1 + 1) * scene.ch;
                assert!(bottom <= logo.1 || top >= logo.1 + logo.3);
                // It glides one way only.
                let up = xs.windows(2).all(|w| w[0] <= w[1]);
                let down = xs.windows(2).all(|w| w[0] >= w[1]);
                assert!(up || down);
            }
            t += 1.0 / FPS;
        }
        assert!(seen.len() >= 4, "{seen:?}");
        assert_eq!(
            &seen[..4],
            ["NIRUX", "A MINIMAL X11 DESKTOP", "21:45", "AFK 17 MIN"]
        );
        // Fully resolved halfway, gone after the dissolve.
        let b = scene.band.clone();
        if let Some(b) = b {
            let mut layer = b.clone();
            scene.render_band(&mut layer, b.start + RESOLVE + GLIDE / 2.0);
            let full = layer.layer.a.iter().filter(|a| **a == 255).count();
            scene.render_band(&mut layer, b.end() - 0.001);
            let end = layer.layer.a.iter().filter(|a| **a == 255).count();
            assert!(full > 0 && end < full / 10, "{full} {end}");
        }
    }

    #[test]
    fn the_lock_leaves_the_clock_to_its_prompt() {
        let p = prompt();
        let f = facts(Some(&p));
        let mut scene = Scene::new(1280, 720, Role::Prompt, colours(), None, 3, false);
        let mut seen = Vec::new();
        let mut t = 0.0;
        while t < 140.0 {
            scene.update(t, &f);
            if let Some((text, _)) = scene.band_at(t) {
                assert_ne!(text, "21:45");
                if !seen.iter().any(|s| s == text) {
                    seen.push(text.to_string());
                }
            }
            t += 0.25;
        }
        assert_eq!(
            scene.text_strings,
            ["NIRUX", "A MINIMAL X11 DESKTOP", "AFK 17 MIN"]
        );
        assert!(seen.iter().any(|s| s == "AFK 17 MIN"), "{seen:?}");
        // The away time follows the facts, minute by minute.
        let later = Facts {
            afk: "AFK 18 MIN",
            ..facts(Some(&p))
        };
        scene.update(141.0, &later);
        assert_eq!(scene.text_strings[2], "AFK 18 MIN");
    }

    #[test]
    fn calm_has_no_bands_and_the_clock_under_the_logo() {
        let p = prompt();
        for role in [Role::Saver, Role::Logo, Role::Prompt] {
            let f = facts((role == Role::Prompt).then_some(&p));
            let mut scene = Scene::new_calm(1920, 1200, role, colours(), None, 7, false);
            assert!(scene.is_calm());
            let mut t = 0.0;
            while t < 320.0 {
                scene.update(t, &f);
                assert!(scene.band_at(t).is_none(), "{role:?} band at {t}");
                assert!(scene.band.is_none());
                if role != Role::Prompt && scene.logo_look.unwrap().form == Form::Rest {
                    // The clock stands under the logo, inside the picture.
                    let (logo, clock) = (scene.logo_layer.rect(), scene.clock_layer.rect());
                    assert!(clock.2 > 0 && clock.3 > 0, "{role:?} at {t}");
                    assert!(
                        clock.1 >= logo.1 + logo.3 - scene.s,
                        "{role:?} {logo:?} {clock:?}"
                    );
                    assert!(clock.0 >= 0 && clock.0 + clock.2 <= scene.w, "{clock:?}");
                    assert!(clock.1 + clock.3 <= scene.h, "{role:?} {clock:?} at {t}");
                    assert!(scene.clock_layer.a.contains(&255));
                }
                t += 0.5;
            }
            // The lock's prompt monitor keeps its clock in the prompt.
            if role == Role::Prompt {
                assert_eq!(scene.clock_layer.w, 0);
            }
        }
    }

    #[test]
    fn calm_clock_follows_the_time() {
        let mut scene = Scene::new_calm(1366, 768, Role::Saver, colours(), None, 3, true);
        let f = facts(None);
        scene.update(0.0, &f);
        assert!(scene.update(0.5, &f).is_empty());
        let later = Facts {
            time: "21:46",
            ..facts(None)
        };
        let rects = scene.update(1.0, &later);
        assert!(!rects.is_empty());
        let clock = scene.clock_layer.rect();
        for r in &rects {
            assert!(
                r.1 < clock.1 + clock.3 + 3 * scene.ch && r.1 + r.3 > clock.1 - 3 * scene.ch,
                "{r:?} {clock:?}"
            );
        }
    }

    #[test]
    fn calm_leaves_the_plain_scene_as_it_was() {
        let f = facts(None);
        let mut plain = Scene::new(1366, 768, Role::Saver, colours(), None, 3, false);
        let mut calm = Scene::new_calm(1366, 768, Role::Saver, colours(), None, 3, false);
        assert_eq!(plain.clock_room(), 0);
        assert!(calm.clock_room() > 0);
        // The same rain before the first band.
        run(&mut plain, 0.0, 2.0, &f);
        run(&mut calm, 0.0, 2.0, &f);
        assert_eq!(plain.drawn.len(), calm.drawn.len());
    }

    #[test]
    fn only_changed_cells_are_sent() {
        let p = prompt();
        let f = facts(Some(&p));
        let mut scene = Scene::new(
            1366,
            768,
            Role::Prompt,
            colours(),
            font().as_ref(),
            5,
            false,
        );
        assert_eq!(scene.update(0.0, &f), vec![scene.size()]);
        run(&mut scene, 1.0 / FPS, 3.0, &f);
        let mut area = 0i64;
        let frames = 30;
        for i in 0..frames {
            let rects = scene.update(3.0 + i as f32 / FPS, &f);
            area += rects
                .iter()
                .map(|r| i64::from(r.2) * i64::from(r.3))
                .sum::<i64>();
        }
        let screen = i64::from(scene.w) * i64::from(scene.h);
        assert!(area / frames < screen / 3, "{} of {screen}", area / frames);
    }

    #[test]
    fn typing_redraws_only_the_field() {
        let mut p = prompt();
        let mut scene = Scene::new(1366, 768, Role::Prompt, colours(), None, 5, true);
        scene.update(0.0, &facts(Some(&p)));
        // With reduced motion nothing moves by itself.
        assert!(scene.update(0.5, &facts(Some(&p))).is_empty());
        p.entry.push('*');
        let rects = scene.update(0.6, &facts(Some(&p)));
        assert!(!rects.is_empty());
        let g = scene.prompt.unwrap();
        for r in &rects {
            assert!(
                r.1 + r.3 > g.field.1 && r.1 < g.field.1 + g.field.3,
                "{r:?}"
            );
        }
    }

    #[test]
    fn the_glint_redraws_its_strip_only() {
        let f = facts(None);
        let mut scene = Scene::new(1366, 768, Role::Logo, colours(), None, 9, false);
        // The first glint: a few seconds after the logo has formed.
        let start = 0.2 + FORM + 2.0;
        run(&mut scene, 0.0, start + 0.3, &f);
        let look = scene.logo_at(start + 0.3);
        assert!(look.glint.is_some() && look.form == Form::Rest);
        let logo = scene.logo_layer.rect();
        let rects = scene.update(start + 0.3 + 1.0 / FPS, &f);
        let over: Vec<_> = rects
            .iter()
            .filter(|r| {
                r.0 < logo.0 + logo.2
                    && logo.0 < r.0 + r.2
                    && r.1 < logo.1 + logo.3
                    && logo.1 < r.1 + r.3
            })
            .collect();
        let wide = over.iter().map(|r| r.2).max().unwrap_or(0);
        assert!(wide < logo.2 / 2, "{wide} of {}", logo.2);
    }

    #[test]
    fn the_screensaver_logo_moves_and_forms_again() {
        let s = Scene::new(1920, 1080, Role::Saver, colours(), None, 11, false);
        let a = s.logo_at(10.0);
        assert_eq!(a.form, Form::Rest);
        assert!(matches!(
            s.logo_at(MOVE_EVERY - HIDDEN - FORM / 2.0).form,
            Form::Going(_)
        ));
        assert_eq!(s.logo_at(MOVE_EVERY - HIDDEN / 2.0).form, Form::Hidden);
        assert!(matches!(
            s.logo_at(MOVE_EVERY + 0.2 + FORM / 2.0).form,
            Form::Forming(_)
        ));
        let b = s.logo_at(MOVE_EVERY + 10.0);
        assert_ne!(s.logo_origin(a.place), s.logo_origin(b.place));
        // On the screen, every place.
        for place in 0..40 {
            let (x, y) = s.logo_origin(place);
            assert!(x >= 0 && y >= 0);
            assert!(x + chrome::GRID_W * s.s <= s.w && y + chrome::GRID_H * s.s <= s.h);
        }
        // Reduced motion: no forming, a move a minute.
        let r = Scene::new(1920, 1080, Role::Saver, colours(), None, 11, true);
        assert_eq!(r.logo_at(5.0).form, Form::Rest);
        assert_ne!(r.logo_at(5.0).place, r.logo_at(65.0).place);
    }

    #[test]
    fn the_colours_follow_the_theme_accent() {
        let noir = colours();
        // Niru Noir's grey accent: the NIRUX amber, never a fixed green.
        assert_eq!(noir.accent, 0xe8a848);
        let nord = Colours::new(
            &Palette {
                background: 0x000000,
                foreground: 0xeceff4,
                muted: 0x9aa5b1,
                border: 0x3b4252,
                focus: 0x88c0d0,
            },
            0xd7b36a,
        );
        assert_eq!(nord.ramp[3], 0x88c0d0);
        for (name, pal) in super::super::scene_palettes() {
            let c = Colours::new(&pal, 0xd7b36a);
            // A dark ground even for a light theme; the head brightest.
            assert!(chrome::lightness(c.ground) < 0.2, "{name}");
            assert!(
                chrome::lightness(c.ramp[0]) > chrome::lightness(c.ramp[3]),
                "{name}"
            );
            for (what, fg, bg) in [
                ("clock", c.clock, c.ground),
                ("tag", c.tag, c.ground),
                ("entry", c.entry, c.field),
                ("warning", c.warning, c.ground),
            ] {
                assert!(contrast(fg, bg) >= 4.5, "{name} {what}");
            }
        }
    }

    #[test]
    fn the_prompt_fits_under_the_logo() {
        for (w, h) in [
            (800, 600),
            (1366, 768),
            (1920, 1080),
            (2560, 1440),
            (3840, 2160),
        ] {
            let s = Scene::new(w, h, Role::Prompt, colours(), None, 1, true);
            let g = s.prompt.unwrap();
            let logo = s.logo_layer.rect();
            assert!(g.panel.1 >= logo.1 + logo.3 - s.s, "{w}x{h}");
            assert!(g.panel.1 + g.panel.3 <= h, "{w}x{h}");
            assert!(g.field.0 >= 0 && g.field.0 + g.field.2 <= w, "{w}x{h}");
        }
    }

    /// `HAXXRAIN_PREVIEW=dir cargo test --features retro --release
    /// haxxrain::tests::preview -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn preview() {
        let Some(dir) = std::env::var_os("HAXXRAIN_PREVIEW") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        let font = font();
        let p = prompt();
        for (name, pal) in super::super::scene_palettes() {
            let c = Colours::new(&pal, 0xd7b36a);
            let mut lock = Scene::new(1920, 1080, Role::Prompt, c.clone(), font.as_ref(), 4, false);
            run(&mut lock, 0.0, 8.0, &facts(Some(&p)));
            std::fs::write(dir.join(format!("lock-{name}.ppm")), lock.picture().ppm()).unwrap();
            let mut saver = Scene::new(1920, 1080, Role::Saver, c, font.as_ref(), 4, false);
            run(&mut saver, 0.0, 10.0, &facts(None));
            std::fs::write(dir.join(format!("saver-{name}.ppm")), saver.picture().ppm()).unwrap();
        }
        let mut scene = Scene::new(1366, 768, Role::Saver, colours(), font.as_ref(), 4, false);
        run(&mut scene, 0.0, 5.0, &facts(None));
        let started = std::time::Instant::now();
        let mut t = 5.0;
        for _ in 0..150 {
            t += 1.0 / FPS;
            scene.update(t, &facts(None));
        }
        eprintln!(
            "haxxrain: {:.3} ms a frame at {}x{}",
            started.elapsed().as_secs_f64() * 1000.0 / 150.0,
            scene.w,
            scene.h
        );
    }

    #[test]
    fn afk_clock_text_is_hours_and_minutes() {
        assert_eq!(afk_clock_text(0), "AFK 00:00");
        assert_eq!(afk_clock_text(42 * 60 + 59), "AFK 00:42");
        assert_eq!(afk_clock_text(3600 + 5 * 60), "AFK 01:05");
        assert_eq!(afk_clock_text(200 * 3600), "AFK 99:00");
        assert!(pixfont::covers(&afk_clock_text(3725)));
    }

    #[test]
    fn the_afk_line_stands_under_the_calm_clock_and_changes_once_a_minute() {
        for role in [Role::Saver, Role::Logo, Role::Prompt] {
            let p = prompt();
            let pr = (role == Role::Prompt).then_some(&p);
            let mut plain = Scene::new_calm(1920, 1200, role, colours(), None, 7, true);
            let mut with =
                Scene::new_calm(1920, 1200, role, colours(), None, 7, true).with_afk_line();
            with.set_away("AFK 00:17");
            plain.update(0.0, &facts(pr));
            with.update(0.0, &facts(pr));
            // Nothing else changes within the minute.
            assert!(with.update(0.5, &facts(pr)).is_empty(), "{role:?}");
            with.set_away("AFK 00:18");
            let rects = with.update(1.0, &facts(pr));
            assert!(!rects.is_empty(), "{role:?}: the new minute was not drawn");
            let area = match role {
                Role::Prompt => with.prompt.unwrap().away.unwrap(),
                _ => (with.clock_layer.y, with.clock_layer.h),
            };
            assert!(area.0 > with.logo_layer.y + with.logo_layer.h, "{role:?}");
            // The plain calm scene has no line.
            assert!(plain.prompt.map(|g| g.away.is_none()).unwrap_or(true));
        }
    }

    #[test]
    fn the_afk_line_does_not_move_on_the_lock_and_moves_with_the_block_on_the_saver() {
        let p = prompt();
        let mut lock =
            Scene::new_calm(1920, 1200, Role::Prompt, colours(), None, 3, false).with_afk_line();
        lock.set_away("AFK 00:17");
        lock.update(0.0, &facts(Some(&p)));
        let at = lock.prompt.unwrap().away.unwrap();
        for t in [10.0, 151.0, 400.0] {
            lock.update(t, &facts(Some(&p)));
            assert_eq!(lock.prompt.unwrap().away.unwrap(), at);
        }
        let mut saver =
            Scene::new_calm(1920, 1200, Role::Saver, colours(), None, 3, false).with_afk_line();
        saver.set_away("AFK 00:17");
        saver.update(10.0, &facts(None));
        let first = (saver.clock_layer.x, saver.clock_layer.y);
        let logo = (saver.logo_layer.x, saver.logo_layer.y);
        // Within one place the block stands still.
        saver.update(100.0, &facts(None));
        assert_eq!((saver.clock_layer.x, saver.clock_layer.y), first);
        // At the next place clock, line and logo moved together.
        saver.update(MOVE_EVERY + 10.0, &facts(None));
        let dx = saver.logo_layer.x - logo.0;
        let dy = saver.logo_layer.y - logo.1;
        assert!(dx != 0 || dy != 0);
        assert_eq!(
            (saver.clock_layer.x - first.0, saver.clock_layer.y - first.1),
            (dx, dy)
        );
    }

    #[test]
    fn with_afk_line_leaves_a_plain_scene_alone() {
        let scene = Scene::new(1366, 768, Role::Saver, colours(), None, 3, true).with_afk_line();
        assert!(!scene.afk_line);
    }

    #[test]
    fn a_program_places_the_logo_and_keeps_its_own_area_clear() {
        let (w, h) = (1920, 1200);
        let (s, block) = calm_logo_block(w, h);
        let mut scene =
            Scene::new_calm(w, h, Role::Logo, colours(), None, 5, false).with_logo_top(100);
        assert_eq!(scene.s, s);
        assert_eq!(scene.logo_layer.y, 100);
        assert_eq!(scene.block_bottom(), 100 + block);
        let form = (700, scene.block_bottom() + 40, 520, 400);
        scene.keep_clear(form);
        let ground = scene.colours.ground;
        for t in [0.0, 1.0, 2.0, 5.0, 9.0] {
            let rects = scene.update(t, &facts(None));
            if t > 0.0 {
                for r in &rects {
                    let inside = r.0 >= form.0 + scene.cw
                        && r.1 >= form.1 + scene.ch
                        && r.0 + r.2 <= form.0 + form.2 - scene.cw
                        && r.1 + r.3 <= form.1 + form.3 - scene.ch;
                    assert!(!inside, "{r:?} inside the clear area");
                    let overlap = r.0 < form.0 + form.2 - scene.cw
                        && form.0 + scene.cw < r.0 + r.2
                        && r.1 < form.1 + form.3 - scene.ch
                        && form.1 + scene.ch < r.1 + r.3;
                    assert!(!overlap, "{r:?} reaches into the clear area");
                }
            }
            let img = scene.picture();
            for y in (form.1 + scene.ch..form.1 + form.3 - scene.ch).step_by(7) {
                for x in (form.0 + scene.cw..form.0 + form.2 - scene.cw).step_by(5) {
                    assert_eq!(img.px[(y * img.w + x) as usize], ground);
                }
            }
        }
    }
}
