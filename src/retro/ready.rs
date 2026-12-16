//! NIRUX ready: an 8-bit home computer start screen, NIRULOCK's `ready`
//! layout and NIRUSCREENSAVER's `ready` scene (the same pictures, so the
//! screensaver turns into the lock without a jump).
//!
//! A wide border in the theme's accent around a 40 x 25 text screen in the
//! theme's dark background, text in the theme's foreground, the NIRUX logo
//! in block graphics at the top and a start text with the old rhythm:
//!
//! ```text
//!       **** NIRUX BASIC V0.15 ****
//!  64K RAM SYSTEM  38911 BYTES FREE
//! READY.
//! ```
//!
//! The lock runs a small program, `PRINT TI$:PRINT AFK$`, whose answer
//! (the time, the time away) changes every second, and asks for the
//! password as a BASIC prompt (`LOGIN NIRU`, `PASSWORD? ********` with a
//! blinking block cursor). A wrong password prints `?SYNTAX ERROR` and
//! `READY.`. The screensaver types instead: `LIST` shows a small program,
//! `RUN` prints the clock, the time away and the day's quote, then
//! `READY.`; once a minute it starts over.
//!
//! Original work: the font is NIRUX's own 8x8 pixel font
//! ([`crate::pixfont`]), the logo NIRUX's letters ([`crate::chrome::LOGO`])
//! in quarter blocks, the texts NIRUX's.
//!
//! Everything is drawn once and then only what changed: a text screen of
//! cells is composed for each moment, compared with the one on screen, and
//! the cells that differ are drawn into a picture in font pixels (one
//! value per font pixel). That picture goes to the screen pixels either
//! scaled (sharp squares) or through a small CRT (`crt`): a slight barrel
//! curvature, scanlines and a vignette, computed only for the changed
//! rectangles. The cursor's blink and the clock's second are aligned, so
//! the lock wakes twice a second; the screensaver also while it types.

use crate::chrome::{self, lightness, mix, shade};
use crate::pixfont;
use crate::retro::haxxrain::{Prompt, Role, Tone};
use crate::retro::paint::{contrast, Img, Rect};
use crate::retro::palette::Palette;

/// The text screen: columns, rows, and font pixels a cell.
pub const COLS: i32 = 40;
pub const ROWS: i32 = 25;
const CELL: i32 = 8;
/// The text screen in font pixels.
const SCREEN_W: i32 = COLS * CELL;
const SCREEN_H: i32 = ROWS * CELL;
/// The burn-in shift moves the screen by one font pixel this often.
const SHIFT_EVERY: f64 = 600.0;
/// A typed character, seconds (plus up to [`TYPE_JITTER`]).
const TYPE_STEP: f64 = 0.13;
const TYPE_JITTER: f64 = 0.09;
/// A printed line of a listing, of a program's output.
const LIST_STEP: f64 = 0.05;
const PRINT_STEP: f64 = 0.11;
/// A screensaver cycle starts on the first minute at least this long
/// after the last one started.
const CYCLE_MIN: f64 = 40.0;
/// The longest quote shown, in lines of 40 columns.
const QUOTE_LINES: usize = 9;

/// The colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Colours {
    /// The theme: the accent as the border, its background and text.
    #[default]
    Theme,
    /// Light blue on dark blue.
    Classic,
    /// Amber phosphor.
    Amber,
    /// Green phosphor.
    Green,
    /// Grey on black.
    Mono,
}

/// How wide the border is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Border {
    Off,
    Narrow,
    #[default]
    Wide,
}

/// The CRT look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Crt {
    /// Sharp square pixels.
    Off,
    /// A slight curvature, light scanlines.
    #[default]
    Subtle,
    /// More of both, a darker edge.
    Strong,
}

macro_rules! words {
    ($t:ty, $($v:ident = $s:literal),+) => {
        impl $t {
            pub const ALL: &[Self] = &[$(<$t>::$v),+];
            pub fn parse(value: &str) -> Option<Self> {
                match value.trim().to_ascii_lowercase().as_str() {
                    $($s => Some(<$t>::$v),)+
                    _ => None,
                }
            }
            pub fn as_str(self) -> &'static str {
                match self {
                    $(<$t>::$v => $s,)+
                }
            }
        }
    };
}
words!(
    Colours,
    Theme = "theme",
    Classic = "classic",
    Amber = "amber",
    Green = "green",
    Mono = "mono"
);
words!(Border, Off = "off", Narrow = "narrow", Wide = "wide");
words!(Crt, Off = "off", Subtle = "subtle", Strong = "strong");

/// The longest custom banner.
pub const BANNER_MAX: usize = 38;

/// `[ready]` in lock.toml and in the screensaver's config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub palette: Colours,
    pub border: Border,
    pub crt: Crt,
    /// The NIRUX logo in block graphics at the top.
    pub logo: bool,
    /// The time away under the clock.
    pub afk: bool,
    /// The first line; empty for "**** NIRUX BASIC V0.15 ****".
    pub banner: String,
    /// The machine's real memory and uptime instead of the old figures.
    pub real_figures: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            palette: Colours::Theme,
            border: Border::Wide,
            crt: Crt::Subtle,
            logo: true,
            afk: true,
            banner: String::new(),
            real_figures: false,
        }
    }
}

/// The keys of `[ready]`.
pub const KEYS: [&str; 7] = [
    "palette",
    "border",
    "crt",
    "logo",
    "afk",
    "banner",
    "real_figures",
];

impl Settings {
    /// Read `[ready]` from a config file's value. A bad value keeps its
    /// default and is returned as `ready.key = value: what is allowed`.
    pub fn from_value(v: &toml::Value) -> (Self, Vec<String>) {
        let mut out = Self::default();
        let mut problems = Vec::new();
        let Some(table) = v.get("ready").and_then(toml::Value::as_table) else {
            if v.get("ready").is_some() {
                problems.push("ready: must be a table".to_string());
            }
            return (out, problems);
        };
        let word = |key: &str, allowed: &str, problems: &mut Vec<String>| -> Option<String> {
            let x = table.get(key)?;
            match x.as_str() {
                Some(s) => Some(s.to_string()),
                None => {
                    problems.push(format!("ready.{key} = {x}: {allowed}"));
                    None
                }
            }
        };
        const PALETTES: &str = "must be theme, classic, amber, green or mono";
        const BORDERS: &str = "must be off, narrow or wide";
        const CRTS: &str = "must be off, subtle or strong";
        if let Some(s) = word("palette", PALETTES, &mut problems) {
            match Colours::parse(&s) {
                Some(p) => out.palette = p,
                None => problems.push(format!("ready.palette = \"{s}\": {PALETTES}")),
            }
        }
        if let Some(s) = word("border", BORDERS, &mut problems) {
            match Border::parse(&s) {
                Some(b) => out.border = b,
                None => problems.push(format!("ready.border = \"{s}\": {BORDERS}")),
            }
        }
        if let Some(s) = word("crt", CRTS, &mut problems) {
            match Crt::parse(&s) {
                Some(c) => out.crt = c,
                None => problems.push(format!("ready.crt = \"{s}\": {CRTS}")),
            }
        }
        for (key, slot) in [
            ("logo", &mut out.logo),
            ("afk", &mut out.afk),
            ("real_figures", &mut out.real_figures),
        ] {
            if let Some(x) = table.get(key) {
                match x.as_bool() {
                    Some(b) => *slot = b,
                    None => problems.push(format!("ready.{key} = {x}: must be true or false")),
                }
            }
        }
        if let Some(x) = table.get("banner") {
            match x.as_str() {
                Some(s) if s.chars().count() <= BANNER_MAX => out.banner = s.to_string(),
                _ => problems.push(format!(
                    "ready.banner = {x}: must be a text of at most {BANNER_MAX} characters"
                )),
            }
        }
        for key in table.keys() {
            if !KEYS.contains(&key.as_str()) {
                problems.push(format!(
                    "ready.{key}: unknown key (known: {})",
                    KEYS.join(", ")
                ));
            }
        }
        (out, problems)
    }
}

/// The installed NIRUX version as "0.15": `NIRUX_VERSION`, else the name
/// of the generation `~/.local/share/nirux/current` points at.
pub fn nirux_version() -> Option<String> {
    let full = std::env::var("NIRUX_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            let data = std::env::var_os("XDG_DATA_HOME")
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_absolute())
                .or_else(|| {
                    std::env::var_os("HOME")
                        .map(std::path::PathBuf::from)
                        .map(|h| h.join(".local/share"))
                })?;
            let link = std::fs::read_link(data.join("nirux/current")).ok()?;
            Some(link.file_name()?.to_string_lossy().into_owned())
        })?;
    major_minor(&full)
}

/// "0.15.36-abc" -> "0.15".
fn major_minor(v: &str) -> Option<String> {
    let v = v.trim().trim_start_matches('v');
    let mut parts = v.split(['.', '-']);
    let a = parts.next()?;
    let b = parts.next()?;
    (a.chars().all(|c| c.is_ascii_digit())
        && b.chars().all(|c| c.is_ascii_digit())
        && !a.is_empty()
        && !b.is_empty())
    .then(|| format!("{a}.{b}"))
}

/// The banner for a version ("0.15"), or without one.
pub fn default_banner(version: Option<&str>) -> String {
    match version {
        Some(v) => format!("**** NIRUX BASIC V{v} ****"),
        None => "**** NIRUX BASIC ****".to_string(),
    }
}

/// The user the lock asks for: `USER`, else `LOGNAME`.
pub fn user_name() -> String {
    ["USER", "LOGNAME"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty()))
        .unwrap_or_else(|| "USER".to_string())
}

/// The second line: the old figures, or this machine's memory and uptime.
pub fn figures_line(real: bool) -> String {
    const OLD: &str = "64K RAM SYSTEM  38911 BYTES FREE";
    if !real {
        return OLD.to_string();
    }
    let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let uptime = std::fs::read_to_string("/proc/uptime").unwrap_or_default();
    real_line(&meminfo, &uptime).unwrap_or_else(|| OLD.to_string())
}

fn real_line(meminfo: &str, uptime: &str) -> Option<String> {
    let kb = |key: &str| -> Option<u64> {
        meminfo
            .lines()
            .find(|l| l.starts_with(key))?
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok()
    };
    let total = kb("MemTotal:")?;
    let avail = kb("MemAvailable:").or_else(|| kb("MemFree:"))?;
    let total_g = ((total as f64) / 1_048_576.0).round().max(1.0) as u64;
    let mut line = format!("{total_g}G RAM SYSTEM  {} MB FREE", avail / 1024);
    if let Some(secs) = uptime
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<f64>().ok())
    {
        let secs = secs as u64;
        let (d, h, m) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60);
        let up = if d > 0 {
            format!("  UP {d}D {h}H")
        } else {
            format!("  UP {h}:{m:02}")
        };
        if line.len() + up.len() <= COLS as usize {
            line.push_str(&up);
        }
    }
    Some(line)
}

/// The time away as the screen prints it: "AFK 00:42".
pub fn afk_text(seconds: u64) -> String {
    let minutes = seconds / 60;
    format!("AFK {:02}:{:02}", (minutes / 60).min(99), minutes % 60)
}

/// What the scene shows at a moment.
#[derive(Clone, Debug, Default)]
pub struct Facts<'a> {
    /// Now (the frame's moment), Unix seconds with the fraction.
    pub unix: f64,
    /// The local time of day at `unix`, seconds since midnight.
    pub local: u32,
    /// The last input before the lock or the screensaver, Unix seconds.
    pub since: u64,
    /// The user's name (the lock's `LOGIN`).
    pub user: &'a str,
    /// The lock's prompt (its monitor only).
    pub prompt: Option<&'a Prompt>,
    /// The screensaver: the day's quote, its lines and attribution.
    pub quote: Option<&'a [String]>,
}

/// The colours of a palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Look {
    border: u32,
    screen: u32,
    text: u32,
    logo_hi: u32,
    logo_lo: u32,
    bezel: u32,
}

/// `c` moved towards white (or black) until it reads on `bg` at `ratio`.
fn readable(c: u32, bg: u32, ratio: f32) -> u32 {
    let towards = if lightness(bg) > 0.5 {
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

impl Look {
    fn new(p: Colours, pal: &Palette) -> Self {
        let fixed = |border: u32, screen: u32, text: u32, logo_hi: u32, logo_lo: u32| Self {
            border,
            screen,
            text,
            logo_hi,
            logo_lo,
            bezel: mix(0x040404, border, 0.06),
        };
        match p {
            Colours::Theme => {
                let accent = chrome::colourful(pal.focus);
                // A text screen is dark; a light theme gets a deep shade of
                // its accent.
                let screen = if lightness(pal.background) < 0.3 {
                    pal.background
                } else {
                    shade(accent, -0.86)
                };
                // The border must stand apart from the screen.
                let mut border = accent;
                while lightness(border) < 0.3 {
                    border = shade(border, 0.1);
                }
                let text = readable(pal.foreground, screen, 7.0);
                let logo_lo = readable(accent, screen, 3.0);
                let logo_hi = readable(mix(accent, 0xffffff, 0.55), screen, 4.5);
                fixed(border, screen, text, logo_hi, logo_lo)
            }
            Colours::Classic => fixed(0x8579ea, 0x2e2490, 0xa59cff, 0xdcd8ff, 0x8c80f0),
            Colours::Amber => fixed(0x6e4208, 0x170d02, 0xffb547, 0xffd88f, 0xf29a1f),
            Colours::Green => fixed(0x145a2a, 0x03150a, 0x52f58c, 0xb4ffcd, 0x35d470),
            Colours::Mono => fixed(0x55575c, 0x101113, 0xdcdcdc, 0xffffff, 0xa8a8a8),
        }
    }
}

/// What a text cell shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Glyph {
    #[default]
    Blank,
    /// A character of the pixel font.
    Char(char),
    /// Quarter blocks: 1 top left, 2 top right, 4 bottom left, 8 bottom
    /// right.
    Quad(u8),
    /// The cursor.
    Block,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Ink {
    #[default]
    Text,
    LogoHi,
    LogoLo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct Cell {
    g: Glyph,
    ink: Ink,
}

impl Cell {
    fn text(c: char) -> Self {
        if c == ' ' {
            Self::default()
        } else {
            Self {
                g: Glyph::Char(c),
                ink: Ink::Text,
            }
        }
    }
}

/// A line of the work area: its text, and whether the cursor follows it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    text: String,
    /// A right-aligned note on the same row (the keyboard layout).
    note: Option<String>,
    cursor: bool,
}

impl Line {
    fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            note: None,
            cursor: false,
        }
    }
}

/// Text the font shows, upper case, at most `max` characters.
fn screen_text(text: &str, max: usize) -> String {
    pixfont::plain(text)
        .to_uppercase()
        .chars()
        .take(max)
        .collect()
}

/// Words wrapped into lines of at most `width` characters (a long word is
/// cut).
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let mut word = word.to_string();
        while word.chars().count() > width {
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            let head: String = word.chars().take(width).collect();
            word = word.chars().skip(width).collect();
            out.push(head);
        }
        let need = line.chars().count() + usize::from(!line.is_empty()) + word.chars().count();
        if need > width && !line.is_empty() {
            out.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&word);
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// "HH:MM:SS" for a time of day in seconds.
fn clock_text(local: u32) -> String {
    let s = local % 86_400;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// One step of the screensaver's typing.
#[derive(Clone, Debug, PartialEq)]
enum Op {
    /// A typed character on the input line.
    Key(char),
    /// Return: the input line is done.
    Enter,
    /// A printed line.
    Print(String),
}

/// A screensaver cycle: when it started and its steps (seconds after the
/// start).
#[derive(Clone, Debug, Default, PartialEq)]
struct Cycle {
    start: f64,
    ops: Vec<(f64, Op)>,
}

/// The small programs the screensaver lists, by cycle.
const PROGRAMS: [&str; 3] = [
    "10 REM AWAY FROM KEYBOARD",
    "10 REM NIRUX IS WAITING",
    "10 REM BACK SOON",
];

impl Cycle {
    #[allow(clippy::too_many_arguments)]
    fn new(
        start: f64,
        n: u64,
        local: u32,
        since: u64,
        afk: bool,
        quote: Option<&[String]>,
        reduced: bool,
    ) -> Self {
        let mut ops = Vec::new();
        let mut t = if reduced { 0.0 } else { 0.9 };
        let mut rng = (n as u32).wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
        let mut jitter = || {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            f64::from(rng % 1000) / 1000.0
        };
        let typed =
            |t: &mut f64, ops: &mut Vec<(f64, Op)>, text: &str, jitter: &mut dyn FnMut() -> f64| {
                for c in text.chars() {
                    ops.push((*t, Op::Key(c)));
                    if !reduced {
                        *t += TYPE_STEP + TYPE_JITTER * jitter();
                    }
                }
                if !reduced {
                    *t += 0.3;
                }
                ops.push((*t, Op::Enter));
            };
        let printed = |t: &mut f64, ops: &mut Vec<(f64, Op)>, line: String, step: f64| {
            if !reduced {
                *t += step;
            }
            ops.push((*t, Op::Print(line)));
        };
        typed(&mut t, &mut ops, "LIST", &mut jitter);
        printed(&mut t, &mut ops, String::new(), LIST_STEP);
        let mut program = vec![
            PROGRAMS[(n % 3) as usize].to_string(),
            "20 PRINT TI$".into(),
        ];
        if afk {
            program.push("30 PRINT AFK$".into());
        }
        if quote.is_some() {
            program.push("40 PRINT QUOTE$(DAY)".into());
        }
        for line in program {
            printed(&mut t, &mut ops, line, LIST_STEP);
        }
        printed(&mut t, &mut ops, "READY.".into(), LIST_STEP);
        if !reduced {
            t += 1.6;
        }
        typed(&mut t, &mut ops, "RUN", &mut jitter);
        // The answers: the time when the program prints it.
        let at = local + (t.round() as u32);
        printed(&mut t, &mut ops, clock_text(at), 0.35);
        if afk {
            let now = start + t;
            let away = (now as u64).saturating_sub(since);
            printed(&mut t, &mut ops, afk_text(away), PRINT_STEP);
        }
        if let Some(quote) = quote {
            let mut lines: Vec<String> = quote
                .iter()
                .flat_map(|l| wrap(&screen_text(l, 400), COLS as usize))
                .collect();
            if lines.len() > QUOTE_LINES {
                lines.truncate(QUOTE_LINES);
                if let Some(last) = lines.last_mut() {
                    let keep: String = last.chars().take(COLS as usize - 3).collect();
                    *last = format!("{}...", keep.trim_end());
                }
            }
            for line in lines {
                printed(&mut t, &mut ops, line, PRINT_STEP);
            }
        }
        printed(&mut t, &mut ops, "READY.".into(), PRINT_STEP);
        Self { start, ops }
    }

    /// The lines shown `dt` seconds after the start, the input line last
    /// with the cursor; and the next step's time (after the start).
    fn lines(&self, dt: f64) -> (Vec<Line>, Option<f64>) {
        let mut out: Vec<Line> = Vec::new();
        let mut input = String::new();
        let mut next = None;
        for (at, op) in &self.ops {
            if *at > dt {
                next = Some(*at);
                break;
            }
            match op {
                Op::Key(c) => input.push(*c),
                Op::Enter => out.push(Line::plain(std::mem::take(&mut input))),
                Op::Print(l) => out.push(Line::plain(l.clone())),
            }
        }
        out.push(Line {
            text: input,
            note: None,
            cursor: true,
        });
        (out, next)
    }
}

/// The CRT's numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tube {
    /// Barrel curvature: x grows by `curve * y^2` (and y by x^2) at the edges.
    curve: f32,
    /// How dark the gap between two rows of font pixels gets.
    scan: f32,
    /// How much darker the corners are.
    vignette: f32,
    /// Brightness, against what the scanlines take.
    gain: f32,
}

impl Tube {
    fn of(crt: Crt) -> Option<Self> {
        match crt {
            Crt::Off => None,
            Crt::Subtle => Some(Self {
                curve: 0.035,
                scan: 0.26,
                vignette: 0.16,
                gain: 1.07,
            }),
            Crt::Strong => Some(Self {
                curve: 0.09,
                scan: 0.5,
                vignette: 0.34,
                gain: 1.16,
            }),
        }
    }
}

/// Where everything goes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Geom {
    /// Screen pixels a font pixel.
    k: i32,
    /// The font-pixel picture: its size, and the screen pixel of its
    /// (0, 0) (at or left/above the screen's edge).
    lw: i32,
    lh: i32,
    ox: i32,
    oy: i32,
    /// The text screen's top left in the font-pixel picture.
    sx: i32,
    sy: i32,
}

impl Geom {
    fn new(w: i32, h: i32, s: &Settings, shift: (i32, i32)) -> Self {
        let (fx, fy) = match (s.border, s.crt) {
            (Border::Wide, _) => (0.09, 0.1),
            (Border::Narrow, _) => (0.035, 0.04),
            (Border::Off, Crt::Off) => (0.0, 0.0),
            (Border::Off, _) => (0.025, 0.03),
        };
        let mx = (w as f32 * fx) as i32;
        let my = (h as f32 * fy) as i32;
        let k = ((w - 2 * mx) / SCREEN_W)
            .min((h - 2 * my) / SCREEN_H)
            .max(1);
        // The shift only where it cannot cut the screen.
        let room_x = (w - SCREEN_W * k) / 2;
        let room_y = (h - SCREEN_H * k) / 2;
        let dx = if room_x >= k { shift.0 * k } else { 0 };
        let dy = if room_y >= k { shift.1 * k } else { 0 };
        let x0 = room_x + dx;
        let y0 = room_y + dy;
        // Font pixels left of and above the screen, whole ones, reaching
        // the edge.
        let sx = (x0 + k - 1) / k;
        let sy = (y0 + k - 1) / k;
        let ox = x0 - sx * k;
        let oy = y0 - sy * k;
        let lw = (w - ox + k - 1) / k;
        let lh = (h - oy + k - 1) / k;
        Self {
            k,
            lw,
            lh,
            ox,
            oy,
            sx,
            sy,
        }
    }
}

/// The scene of one monitor.
pub struct Scene {
    pub w: i32,
    pub h: i32,
    role: Role,
    settings: Settings,
    reduced: bool,
    look: Look,
    tube: Option<Tube>,
    g: Geom,
    /// The picture in font pixels.
    lo: Vec<u32>,
    /// The picture on screen.
    img: Img,
    /// The cells on screen; `None` before the first frame.
    shown: Option<Vec<Cell>>,
    banner: String,
    figures: String,
    /// The minute the figures were read in.
    figures_at: i64,
    shift: (i32, i32),
    shift_slot: i64,
    cycle: Option<Cycle>,
    cycles: u64,
    full: bool,
}

impl Scene {
    /// A `w` x `h` scene with the theme `pal`, `banner` resolved by the
    /// caller when empty (see [`default_banner`]).
    pub fn new(
        w: i32,
        h: i32,
        role: Role,
        pal: &Palette,
        settings: &Settings,
        version: Option<&str>,
        reduced: bool,
    ) -> Self {
        let (w, h) = (w.max(64), h.max(64));
        let look = Look::new(settings.palette, pal);
        let banner = if settings.banner.trim().is_empty() {
            default_banner(version)
        } else {
            settings.banner.clone()
        };
        let g = Geom::new(w, h, settings, (0, 0));
        Self {
            w,
            h,
            role,
            settings: settings.clone(),
            reduced,
            look,
            tube: Tube::of(settings.crt),
            g,
            lo: vec![look.border; (g.lw * g.lh).max(0) as usize],
            img: Img::new(w, h, look.border),
            shown: None,
            banner: screen_text(&banner, COLS as usize),
            figures: String::new(),
            figures_at: i64::MIN,
            shift: (0, 0),
            shift_slot: i64::MIN,
            cycle: None,
            cycles: 0,
            full: true,
        }
    }

    pub fn size(&self) -> Rect {
        (0, 0, self.w, self.h)
    }

    pub fn picture(&self) -> &Img {
        &self.img
    }

    pub fn role(&self) -> Role {
        self.role
    }

    /// The colour outside the picture's text screen (the border, or the
    /// tube's bezel with a CRT): what the program clears its window to.
    pub fn ground(&self) -> u32 {
        if self.tube.is_some() {
            self.look.bezel
        } else {
            self.look.border
        }
    }

    /// Draw everything again at the next update (after an expose).
    pub fn redraw_all(&mut self) {
        self.full = true;
    }

    /// The screen never runs frames: every change has its own time
    /// ([`Scene::wait`]).
    pub fn moving(&self) -> bool {
        false
    }

    /// The header's rows: (logo top, banner, figures, READY.) and the
    /// first row of the work area.
    fn rows(&self) -> (Option<i32>, i32, i32, i32, i32) {
        let (logo, banner) = if self.settings.logo {
            (Some(1), 6)
        } else {
            (None, 1)
        };
        (logo, banner, banner + 2, banner + 4, banner + 5)
    }

    /// The burn-in shift for a moment: one font pixel or none each way,
    /// the same in every program (so the screensaver and the lock match).
    fn shift_for(unix: f64) -> (i64, (i32, i32)) {
        let slot = (unix / SHIFT_EVERY).floor() as i64;
        let h = crate::retro::paint::hash(slot as u32 ^ 0x7265_6164);
        let pick = |v: u32| (v % 3) as i32 - 1;
        (slot, (pick(h), pick(h >> 8)))
    }

    /// The work area's lines at `facts`, and the next moment a typed step
    /// is due (the screensaver).
    fn work(&mut self, f: &Facts) -> (Vec<Line>, Option<f64>) {
        match self.role {
            Role::Saver => {
                let due = match &self.cycle {
                    None => true,
                    Some(c) => {
                        let next = ((c.start + CYCLE_MIN) / 60.0).ceil() * 60.0;
                        f.unix >= next
                    }
                };
                if due {
                    self.cycle = Some(Cycle::new(
                        f.unix,
                        self.cycles,
                        f.local,
                        f.since,
                        self.settings.afk,
                        f.quote,
                        self.reduced,
                    ));
                    self.cycles += 1;
                }
                let c = self.cycle.as_ref().expect("a cycle");
                let (lines, next) = c.lines(f.unix - c.start);
                (lines, next.map(|n| c.start + n))
            }
            Role::Prompt | Role::Logo => {
                let mut lines = Vec::new();
                lines.push(Line::plain(if self.settings.afk {
                    "PRINT TI$:PRINT AFK$"
                } else {
                    "PRINT TI$"
                }));
                lines.push(Line::plain(clock_text(f.local)));
                if self.settings.afk {
                    let away = (f.unix.max(0.0) as u64).saturating_sub(f.since);
                    lines.push(Line::plain(afk_text(away)));
                }
                lines.push(Line::plain("READY."));
                match (self.role, f.prompt) {
                    (Role::Prompt, Some(p)) => lines.extend(prompt_lines(f.user, p)),
                    _ => lines.push(Line {
                        text: String::new(),
                        note: None,
                        cursor: true,
                    }),
                }
                (lines, None)
            }
        }
    }

    /// Whether the cursor shows at `unix`: steady while typing or with
    /// reduced motion, else the first half of every second.
    fn cursor_on(&self, unix: f64, typing: bool) -> bool {
        self.reduced || typing || unix.rem_euclid(1.0) < 0.5
    }

    /// The text screen at `facts`.
    fn compose(&mut self, f: &Facts) -> (Vec<Cell>, Option<f64>) {
        let mut cells = vec![Cell::default(); (COLS * ROWS) as usize];
        let (logo, banner_row, figures_row, ready_row, work_row) = self.rows();
        let put = |cells: &mut Vec<Cell>, row: i32, col: i32, text: &str| {
            if !(0..ROWS).contains(&row) {
                return;
            }
            for (i, c) in text.chars().enumerate() {
                let x = col + i as i32;
                if (0..COLS).contains(&x) {
                    cells[(row * COLS + x) as usize] = Cell::text(c);
                }
            }
        };
        if let Some(top) = logo {
            let lw = chrome::LOGO[0].len() as i32;
            let cw = (lw + 1) / 2;
            let ch = (chrome::LOGO.len() as i32 + 1) / 2;
            let col0 = (COLS - cw) / 2;
            let at = |x: i32, y: i32| {
                y >= 0
                    && (y as usize) < chrome::LOGO.len()
                    && x >= 0
                    && x < lw
                    && chrome::LOGO[y as usize].as_bytes()[x as usize] == b'#'
            };
            for cy in 0..ch {
                for cx in 0..cw {
                    let (x, y) = (cx * 2, cy * 2);
                    let mask = u8::from(at(x, y))
                        | (u8::from(at(x + 1, y)) << 1)
                        | (u8::from(at(x, y + 1)) << 2)
                        | (u8::from(at(x + 1, y + 1)) << 3);
                    if mask != 0 {
                        cells[((top + cy) * COLS + col0 + cx) as usize] = Cell {
                            g: Glyph::Quad(mask),
                            ink: if cy * 2 < ch {
                                Ink::LogoHi
                            } else {
                                Ink::LogoLo
                            },
                        };
                    }
                }
            }
        }
        let centred = |t: &str| ((COLS - t.chars().count() as i32) / 2).max(0);
        put(
            &mut cells,
            banner_row,
            centred(&self.banner),
            &self.banner.clone(),
        );
        let figures = self.figures.clone();
        put(&mut cells, figures_row, centred(&figures), &figures);
        put(&mut cells, ready_row, 0, "READY.");
        let (lines, next) = self.work(f);
        let typing = next.is_some_and(|n| n - f.unix < 0.6);
        let room = (ROWS - work_row).max(1) as usize;
        let first = lines.len().saturating_sub(room);
        let cursor = self.cursor_on(f.unix, typing);
        for (i, line) in lines[first..].iter().enumerate() {
            let row = work_row + i as i32;
            let text = screen_text(&line.text, COLS as usize);
            put(&mut cells, row, 0, &text);
            if let Some(note) = &line.note {
                let note = screen_text(note, 8);
                put(&mut cells, row, COLS - note.chars().count() as i32, &note);
            }
            if line.cursor && cursor {
                let x = (text.chars().count() as i32).min(COLS - 1);
                cells[(row * COLS + x) as usize] = Cell {
                    g: Glyph::Block,
                    ink: Ink::Text,
                };
            }
        }
        (cells, next)
    }

    /// Seconds from `unix` to the next change: the cursor's blink, the
    /// clock's second (the lock), a typed step or a new cycle (the
    /// screensaver), the burn-in shift.
    pub fn wait(&self, unix: f64) -> f64 {
        let mut at = ((unix / SHIFT_EVERY).floor() + 1.0) * SHIFT_EVERY;
        let half = (unix * 2.0).floor() / 2.0 + 0.5;
        match self.role {
            Role::Prompt | Role::Logo => {
                // The clock changes every second, the cursor every half.
                at = at.min(if self.reduced {
                    unix.floor() + 1.0
                } else {
                    half
                });
            }
            Role::Saver => {
                if let Some(c) = &self.cycle {
                    let next_cycle = ((c.start + CYCLE_MIN) / 60.0).ceil() * 60.0;
                    at = at.min(next_cycle);
                    let dt = unix - c.start;
                    if let Some((t, _)) = c.ops.iter().find(|(t, _)| *t > dt) {
                        at = at.min(c.start + t);
                    }
                }
                if !self.reduced {
                    at = at.min(half);
                }
            }
        }
        (at - unix).max(0.002)
    }

    /// Bring the scene to `facts` and return the screen rectangles that
    /// changed. `_t` (the program's scene clock) is not used: the screen
    /// follows the wall clock, so two programs show the same.
    pub fn update(&mut self, _t: f32, f: &Facts) -> Vec<Rect> {
        // The figures once a minute.
        let minute = (f.unix / 60.0).floor() as i64;
        if minute != self.figures_at {
            self.figures_at = minute;
            self.figures = screen_text(&figures_line(self.settings.real_figures), COLS as usize);
        }
        let (slot, shift) = Self::shift_for(f.unix);
        if slot != self.shift_slot {
            self.shift_slot = slot;
            if shift != self.shift || self.shown.is_none() {
                self.shift = shift;
                self.g = Geom::new(self.w, self.h, &self.settings, shift);
                self.lo = vec![self.look.border; (self.g.lw * self.g.lh).max(0) as usize];
                self.full = true;
            }
        }
        let (cells, _) = self.compose(f);
        let full = self.full || self.shown.is_none();
        self.full = false;
        let mut rows: Vec<(i32, i32, i32)> = Vec::new();
        if full {
            self.paint_ground();
            for r in 0..ROWS {
                for c in 0..COLS {
                    self.paint_cell(c, r, cells[(r * COLS + c) as usize]);
                }
            }
        } else if let Some(shown) = &self.shown {
            for r in 0..ROWS {
                let mut span: Option<(i32, i32)> = None;
                for c in 0..COLS {
                    let i = (r * COLS + c) as usize;
                    if cells[i] != shown[i] {
                        span = Some(span.map_or((c, c), |(a, _)| (a, c)));
                    }
                }
                if let Some((a, b)) = span {
                    rows.push((r, a, b));
                }
            }
            for &(r, a, b) in &rows {
                for c in a..=b {
                    self.paint_cell(c, r, cells[(r * COLS + c) as usize]);
                }
            }
        }
        self.shown = Some(cells);
        if full {
            self.present((0, 0, self.g.lw, self.g.lh));
            return vec![(0, 0, self.w, self.h)];
        }
        // Neighbouring rows go together: their CRT rectangles overlap.
        let mut blocks: Vec<(i32, i32, i32, i32)> = Vec::new();
        for (r, a, b) in rows {
            match blocks.last_mut() {
                Some(last) if last.1 + 1 == r => *last = (last.0, r, last.2.min(a), last.3.max(b)),
                _ => blocks.push((r, r, a, b)),
            }
        }
        let mut out = Vec::new();
        for (r0, r1, a, b) in blocks {
            let lr = (
                self.g.sx + a * CELL,
                self.g.sy + r0 * CELL,
                (b - a + 1) * CELL,
                (r1 - r0 + 1) * CELL,
            );
            if let Some(d) = self.present(lr) {
                out.push(d);
            }
        }
        out
    }

    /// The border and the empty text screen, in font pixels.
    fn paint_ground(&mut self) {
        let g = self.g;
        let border = if self.settings.border == Border::Off {
            self.look.screen
        } else {
            self.look.border
        };
        for y in 0..g.lh {
            for x in 0..g.lw {
                let inside =
                    (g.sx..g.sx + SCREEN_W).contains(&x) && (g.sy..g.sy + SCREEN_H).contains(&y);
                self.lo[(y * g.lw + x) as usize] = if inside { self.look.screen } else { border };
            }
        }
    }

    /// A cell, in font pixels.
    fn paint_cell(&mut self, col: i32, row: i32, cell: Cell) {
        let g = self.g;
        let ink = match cell.ink {
            Ink::Text => self.look.text,
            Ink::LogoHi => self.look.logo_hi,
            Ink::LogoLo => self.look.logo_lo,
        };
        let bits: [u8; 8] = match cell.g {
            Glyph::Blank => [0; 8],
            Glyph::Char(c) => pixfont::glyph(c),
            Glyph::Block => [0xff; 8],
            Glyph::Quad(m) => {
                let mut b = [0u8; 8];
                for (y, row) in b.iter_mut().enumerate() {
                    let top = y < 4;
                    let (l, r) = if top { (m & 1, m & 2) } else { (m & 4, m & 8) };
                    *row = (if l != 0 { 0xf0 } else { 0 }) | (if r != 0 { 0x0f } else { 0 });
                }
                b
            }
        };
        let x0 = g.sx + col * CELL;
        let y0 = g.sy + row * CELL;
        for (y, bits) in bits.iter().enumerate() {
            let ly = y0 + y as i32;
            if ly < 0 || ly >= g.lh {
                continue;
            }
            for x in 0..CELL {
                let lx = x0 + x;
                if lx < 0 || lx >= g.lw {
                    continue;
                }
                let on = bits & (0x80 >> x) != 0;
                self.lo[(ly * g.lw + lx) as usize] = if on { ink } else { self.look.screen };
            }
        }
    }

    /// Put font-pixel rectangle `r` on the picture; returns the screen
    /// rectangle that changed.
    fn present(&mut self, r: Rect) -> Option<Rect> {
        let g = self.g;
        match self.tube {
            None => {
                let (x0, y0) = (g.ox + r.0 * g.k, g.oy + r.1 * g.k);
                let d = clip((x0, y0, r.2 * g.k, r.3 * g.k), self.w, self.h)?;
                for y in d.1..d.1 + d.3 {
                    let ly = ((y - g.oy) / g.k).clamp(0, g.lh - 1);
                    let row = (y * self.w) as usize;
                    for x in d.0..d.0 + d.2 {
                        let lx = ((x - g.ox) / g.k).clamp(0, g.lw - 1);
                        self.img.px[row + x as usize] = self.lo[(ly * g.lw + lx) as usize];
                    }
                }
                Some(d)
            }
            Some(tube) => {
                let d = self.tube_rect(&tube, r)?;
                self.shade(&tube, d);
                Some(d)
            }
        }
    }

    /// The screen rectangle whose CRT samples can reach font-pixel
    /// rectangle `r` (one font pixel around it, for the blend).
    fn tube_rect(&self, tube: &Tube, r: Rect) -> Option<Rect> {
        let g = self.g;
        if r.0 <= 0 && r.1 <= 0 && r.0 + r.2 >= g.lw && r.1 + r.3 >= g.lh {
            return Some((0, 0, self.w, self.h));
        }
        let (hw, hh) = (self.w as f32 / 2.0, self.h as f32 / 2.0);
        // The rectangle in screen pixels, then normalised.
        let x0 = (g.ox + (r.0 - 1) * g.k) as f32;
        let y0 = (g.oy + (r.1 - 1) * g.k) as f32;
        let x1 = (g.ox + (r.0 + r.2 + 1) * g.k) as f32;
        let y1 = (g.oy + (r.1 + r.3 + 1) * g.k) as f32;
        let (u0, u1) = ((x0 - hw) / hw, (x1 - hw) / hw);
        let (v0, v1) = ((y0 - hh) / hh, (y1 - hh) / hh);
        let mut lo = (f32::MAX, f32::MAX);
        let mut hi = (f32::MIN, f32::MIN);
        const N: i32 = 24;
        let mut take = |su: f32, sv: f32| {
            let (u, v) = unwarp(tube.curve, su, sv);
            lo = (lo.0.min(u), lo.1.min(v));
            hi = (hi.0.max(u), hi.1.max(v));
        };
        for i in 0..=N {
            let a = i as f32 / N as f32;
            let u = u0 + (u1 - u0) * a;
            let v = v0 + (v1 - v0) * a;
            take(u, v0);
            take(u, v1);
            take(u0, v);
            take(u1, v);
        }
        // Where the edges cross an axis the bulge is widest.
        if u0 < 0.0 && u1 > 0.0 {
            take(0.0, v0);
            take(0.0, v1);
        }
        if v0 < 0.0 && v1 > 0.0 {
            take(u0, 0.0);
            take(u1, 0.0);
        }
        let x = (hw + lo.0 * hw).floor() as i32 - 2;
        let y = (hh + lo.1 * hh).floor() as i32 - 2;
        let xe = (hw + hi.0 * hw).ceil() as i32 + 2;
        let ye = (hh + hi.1 * hh).ceil() as i32 + 2;
        clip((x, y, xe - x, ye - y), self.w, self.h)
    }

    /// The CRT for screen rectangle `d`: curvature, a sharp blend of the
    /// font pixels, scanlines, the vignette and the bezel. Integer colour
    /// arithmetic, and no blend where the four font pixels agree (most of
    /// the screen).
    fn shade(&mut self, tube: &Tube, d: Rect) {
        let g = self.g;
        let (hw, hh) = (self.w as f32 / 2.0, self.h as f32 / 2.0);
        let k = g.k as f32;
        let sharp = (k * 0.8).max(1.0);
        let bezel = self.look.bezel;
        let (ox, oy) = (g.ox as f32, g.oy as f32);
        let lo = &self.lo;
        let img = &mut self.img.px;
        let at = |lx: i32, ly: i32| -> u32 {
            lo[(ly.clamp(0, g.lh - 1) * g.lw + lx.clamp(0, g.lw - 1)) as usize]
        };
        let us: Vec<f32> = (d.0..d.0 + d.2)
            .map(|x| (x as f32 + 0.5 - hw) / hw)
            .collect();
        for y in d.1..d.1 + d.3 {
            let v = (y as f32 + 0.5 - hh) / hh;
            let v2 = v * v;
            let row = (y * self.w + d.0) as usize;
            for (i, &u) in us.iter().enumerate() {
                let su = u * (1.0 + tube.curve * v2);
                let sv = v * (1.0 + tube.curve * u * u);
                let edge = ((1.0 - su.abs()) * hw).min((1.0 - sv.abs()) * hh);
                if edge <= -0.5 {
                    img[row + i] = bezel;
                    continue;
                }
                let fx = (hw + su * hw - ox) / k - 0.5;
                let fy = (hh + sv * hh - oy) / k - 0.5;
                // floor() without a libm call (no SSE4.1 in the baseline).
                let lx = fx as i32 - i32::from(fx < 0.0 && fx != (fx as i32) as f32);
                let ly = fy as i32 - i32::from(fy < 0.0 && fy != (fy as i32) as f32);
                let (ax, ay) = (fx - lx as f32, fy - ly as f32);
                let p00 = at(lx, ly);
                let p10 = at(lx + 1, ly);
                let p01 = at(lx, ly + 1);
                let p11 = at(lx + 1, ly + 1);
                let c = if p00 == p10 && p00 == p01 && p00 == p11 {
                    p00
                } else {
                    let w = |a: f32| (((a - 0.5) * sharp + 0.5).clamp(0.0, 1.0) * 256.0) as u32;
                    let (wx, wy) = (w(ax), w(ay));
                    lerp(lerp(p00, p10, wx), lerp(p01, p11, wx), wy)
                };
                // Scanlines: darker towards the edge of each font pixel row
                // (`ay` + 0.5 is the place in the row).
                let t = if ay >= 0.5 { ay - 0.5 } else { ay + 0.5 };
                let e = 2.0 * (t - 0.5);
                let b = (1.0 - tube.scan * e * e)
                    * tube.gain
                    * (1.0 - tube.vignette * (u * u + v2) * 0.5);
                let c = bright(c, (b * 256.0) as u32);
                img[row + i] = if edge < 0.5 {
                    lerp(bezel, c, ((edge + 0.5) * 256.0) as u32)
                } else {
                    c
                };
            }
        }
    }
}

/// `a` to `b` by `w` (0..=256), per channel.
fn lerp(a: u32, b: u32, w: u32) -> u32 {
    let n = 256 - w;
    let rb = (((a & 0xff00ff) * n + (b & 0xff00ff) * w) >> 8) & 0xff00ff;
    let g = (((a & 0xff00) * n + (b & 0xff00) * w) >> 8) & 0xff00;
    rb | g
}

/// `c` times `b`/256 per channel, at most 255.
fn bright(c: u32, b: u32) -> u32 {
    let ch = |s: u32| ((((c >> s) & 0xff) * b) >> 8).min(255) << s;
    ch(16) | ch(8) | ch(0)
}

/// The lock's prompt as BASIC lines.
fn prompt_lines(user: &str, p: &Prompt) -> Vec<Line> {
    let mut out = Vec::new();
    let login = format!("LOGIN {}", screen_text(user, 32));
    let checking = p.label.to_ascii_uppercase().starts_with("CHECK");
    let entry: String = p.entry.chars().take(COLS as usize - 11).collect();
    let errors: Vec<String> = p
        .status
        .iter()
        .filter(|(_, tone)| *tone != Tone::Warning || !p.wrong)
        .map(|(text, _)| format!("?{}", screen_text(text, COLS as usize - 1)))
        .collect();
    if p.wrong {
        out.push(Line::plain(login.clone()));
        out.push(Line::plain("PASSWORD? "));
        out.push(Line::plain("?SYNTAX ERROR"));
        out.extend(errors.into_iter().map(Line::plain));
        out.push(Line::plain("READY."));
        out.push(Line {
            text: String::new(),
            note: None,
            cursor: true,
        });
        return out;
    }
    out.extend(errors.into_iter().map(Line::plain));
    out.push(Line {
        text: login,
        note: p.keyboard.clone(),
        cursor: false,
    });
    out.push(Line {
        text: format!("PASSWORD? {entry}"),
        note: None,
        cursor: !checking,
    });
    if checking {
        out.push(Line::plain("CHECKING..."));
    }
    out
}

/// The CRT's inverse: the screen point (normalised) whose sample is at
/// (`su`, `sv`).
fn unwarp(curve: f32, su: f32, sv: f32) -> (f32, f32) {
    let (mut u, mut v) = (su, sv);
    for _ in 0..8 {
        u = su / (1.0 + curve * v * v);
        v = sv / (1.0 + curve * u * u);
    }
    (u, v)
}

fn clip(r: Rect, w: i32, h: i32) -> Option<Rect> {
    let x0 = r.0.max(0);
    let y0 = r.1.max(0);
    let x1 = (r.0 + r.2).min(w);
    let y1 = (r.1 + r.3).min(h);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pal() -> Palette {
        Palette {
            background: 0x0f0f10,
            foreground: 0xe5e5e5,
            muted: 0xa8a8a8,
            border: 0x2a2a2d,
            focus: 0x5e81ac,
        }
    }

    fn facts<'a>(unix: f64, prompt: Option<&'a Prompt>) -> Facts<'a> {
        Facts {
            unix,
            local: (unix as u64 % 86_400) as u32,
            since: unix as u64 - 42 * 60,
            user: "niru",
            prompt,
            quote: None,
        }
    }

    fn text_of(scene: &mut Scene, f: &Facts) -> Vec<String> {
        let (cells, _) = scene.compose(f);
        cells
            .chunks(COLS as usize)
            .map(|row| {
                row.iter()
                    .map(|c| match c.g {
                        Glyph::Blank => ' ',
                        Glyph::Char(c) => c,
                        Glyph::Quad(_) => '#',
                        Glyph::Block => '_',
                    })
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn settings_read_and_complain() {
        let v: toml::Value = toml::from_str(
            "[ready]\npalette = \"amber\"\nborder = \"narrow\"\ncrt = \"strong\"\nlogo = false\nafk = false\nbanner = \"HELLO\"\nreal_figures = true\n",
        )
        .unwrap();
        let (s, p) = Settings::from_value(&v);
        assert!(p.is_empty(), "{p:?}");
        assert_eq!(s.palette, Colours::Amber);
        assert_eq!(s.border, Border::Narrow);
        assert_eq!(s.crt, Crt::Strong);
        assert!(!s.logo && !s.afk && s.real_figures);
        assert_eq!(s.banner, "HELLO");
        let v: toml::Value =
            toml::from_str("[ready]\npalette = \"pink\"\nlogo = 3\nfoo = 1\nbanner = \"0123456789012345678901234567890123456789\"\n").unwrap();
        let (s, p) = Settings::from_value(&v);
        assert_eq!(s, Settings::default());
        assert_eq!(p.len(), 4, "{p:?}");
        let (s, p) = Settings::from_value(&toml::Value::Table(Default::default()));
        assert_eq!(s, Settings::default());
        assert!(p.is_empty());
    }

    #[test]
    fn every_word_reads_back() {
        for c in Colours::ALL {
            assert_eq!(Colours::parse(c.as_str()), Some(*c));
        }
        for b in Border::ALL {
            assert_eq!(Border::parse(b.as_str()), Some(*b));
        }
        for c in Crt::ALL {
            assert_eq!(Crt::parse(c.as_str()), Some(*c));
        }
    }

    #[test]
    fn versions_and_banners() {
        assert_eq!(major_minor("0.15.36-vwgfSP").as_deref(), Some("0.15"));
        assert_eq!(major_minor("v1.2.3").as_deref(), Some("1.2"));
        assert_eq!(major_minor("current"), None);
        assert_eq!(default_banner(Some("0.15")), "**** NIRUX BASIC V0.15 ****");
    }

    #[test]
    fn real_figures_fit_a_line() {
        let mem = "MemTotal:       32768000 kB\nMemFree:  100 kB\nMemAvailable:   25600000 kB\n";
        let line = real_line(mem, "300000.5 1.0").unwrap();
        assert_eq!(line, "31G RAM SYSTEM  25000 MB FREE  UP 3D 11H");
        assert!(line.len() <= COLS as usize);
        assert_eq!(real_line("", ""), None);
    }

    #[test]
    fn the_lock_runs_its_program_and_asks() {
        let s = Settings {
            banner: String::new(),
            ..Settings::default()
        };
        let mut scene = Scene::new(1920, 1200, Role::Prompt, &pal(), &s, Some("0.15"), false);
        let p = Prompt {
            entry: "****".into(),
            label: "PASSWORD".into(),
            ..Prompt::default()
        };
        let unix = 1_765_000_000.25;
        let f = facts(unix, Some(&p));
        scene.update(0.0, &f);
        let t = text_of(&mut scene, &f);
        assert_eq!(t[6].trim(), "**** NIRUX BASIC V0.15 ****");
        assert_eq!(t[8].trim(), "64K RAM SYSTEM  38911 BYTES FREE");
        assert_eq!(t[10], "READY.");
        assert_eq!(t[11], "PRINT TI$:PRINT AFK$");
        assert_eq!(t[12], clock_text(f.local));
        assert_eq!(t[13], "AFK 00:42");
        assert_eq!(t[14], "READY.");
        assert_eq!(t[15], "LOGIN NIRU");
        assert_eq!(t[16], "PASSWORD? ****_");
        // The logo: four rows of quarter blocks.
        assert!(t[1].contains('#') && t[4].contains('#') && !t[5].contains('#'));
        // Half a second later the cursor is off.
        let f2 = facts(unix + 0.5, Some(&p));
        assert_eq!(text_of(&mut scene, &f2)[16], "PASSWORD? ****");
    }

    #[test]
    fn a_wrong_password_is_a_syntax_error() {
        let mut scene = Scene::new(
            1280,
            800,
            Role::Prompt,
            &pal(),
            &Settings::default(),
            None,
            false,
        );
        let p = Prompt {
            wrong: true,
            status: vec![
                ("Wrong password".into(), Tone::Warning),
                ("Caps Lock is on".into(), Tone::Accent),
            ],
            ..Prompt::default()
        };
        let f = facts(1_765_000_000.1, Some(&p));
        let t = text_of(&mut scene, &f);
        let at = t
            .iter()
            .position(|l| l == "?SYNTAX ERROR")
            .expect("the error");
        assert_eq!(t[at - 1], "PASSWORD?");
        assert_eq!(t[at + 1], "?CAPS LOCK IS ON");
        assert_eq!(t[at + 2], "READY.");
        assert_eq!(t[at + 3], "_");
    }

    #[test]
    fn the_saver_types_lists_and_runs() {
        let s = Settings {
            logo: false,
            ..Settings::default()
        };
        let mut scene = Scene::new(1920, 1080, Role::Saver, &pal(), &s, Some("0.15"), false);
        let quote = vec![
            "Cattle die, kinsmen die, the self must also die;".to_string(),
            "- Havamal 76".to_string(),
        ];
        let unix = 1_765_000_020.0;
        let mut f = facts(unix, None);
        f.quote = Some(&quote);
        let t = text_of(&mut scene, &f);
        assert_eq!(t[6], "_");
        f.unix = unix + 1.2;
        let t = text_of(&mut scene, &f);
        assert!(t[6].starts_with('L') && t[6].len() < 5, "{t:?}");
        f.unix = unix + 30.0;
        let t = text_of(&mut scene, &f).join("\n");
        for want in [
            "LIST",
            "20 PRINT TI$",
            "RUN",
            "AFK 00:42",
            "CATTLE DIE",
            "- HAVAMAL 76",
        ] {
            assert!(t.contains(want), "{want} in {t}");
        }
        assert!(t.trim_end().ends_with("READY.\n_") || t.trim_end().ends_with("READY."));
        // A new cycle on the minute at least 40 s after the start.
        assert!(scene.wait(unix + 30.0) <= 0.5);
        f.unix = unix + 100.5;
        let t = text_of(&mut scene, &f);
        assert!(!t.join("\n").contains("CATTLE"), "{t:?}");
    }

    #[test]
    fn reduced_motion_prints_at_once_and_keeps_the_cursor() {
        let mut scene = Scene::new(
            1920,
            1080,
            Role::Saver,
            &pal(),
            &Settings::default(),
            None,
            true,
        );
        let f = facts(1_765_000_000.7, None);
        let t = text_of(&mut scene, &f).join("\n");
        assert!(t.contains("RUN") && t.trim_end().ends_with('_'), "{t}");
        // Nothing until the next cycle.
        assert!(scene.wait(1_765_000_000.7) > 30.0);
    }

    #[test]
    fn the_lock_wakes_twice_a_second() {
        let p = Prompt::default();
        let mut scene = Scene::new(
            1920,
            1200,
            Role::Prompt,
            &pal(),
            &Settings::default(),
            None,
            false,
        );
        scene.update(0.0, &facts(1_765_000_100.1, Some(&p)));
        assert!((scene.wait(1_765_000_100.1) - 0.4).abs() < 1e-4);
        assert!((scene.wait(1_765_000_100.6) - 0.4).abs() < 1e-4);
    }

    /// After small updates the picture is what a full redraw draws: the
    /// changed rectangles cover every changed pixel, with and without the
    /// CRT.
    #[test]
    fn updates_match_a_full_redraw() {
        for crt in Crt::ALL {
            for border in Border::ALL {
                let s = Settings {
                    crt: *crt,
                    border: *border,
                    ..Settings::default()
                };
                let mut a = Scene::new(1366, 768, Role::Prompt, &pal(), &s, None, false);
                let mut p = Prompt::default();
                let unix = 1_765_000_000.1;
                a.update(0.0, &facts(unix, Some(&p)));
                p.entry = "*******".into();
                p.status = vec![("Caps Lock is on".into(), Tone::Accent)];
                let f = facts(unix + 1.6, Some(&p));
                let rects = a.update(0.0, &f);
                assert!(!rects.is_empty());
                let area: i64 = rects.iter().map(|r| i64::from(r.2 * r.3)).sum();
                assert!(area < 1366 * 768 / 2, "{crt:?} {border:?}: {area}");
                let mut b = Scene::new(1366, 768, Role::Prompt, &pal(), &s, None, false);
                b.update(0.0, &f);
                let diff = a
                    .img
                    .px
                    .iter()
                    .zip(&b.img.px)
                    .filter(|(x, y)| x != y)
                    .count();
                assert_eq!(diff, 0, "{crt:?} {border:?}");
            }
        }
    }

    /// The saver's header is the lock's, to the pixel.
    #[test]
    fn saver_and_lock_share_the_header() {
        let s = Settings::default();
        let unix = 1_765_000_000.1;
        let mut lock = Scene::new(1920, 1200, Role::Prompt, &pal(), &s, Some("0.15"), false);
        let p = Prompt::default();
        lock.update(0.0, &facts(unix, Some(&p)));
        let mut saver = Scene::new(1920, 1200, Role::Saver, &pal(), &s, Some("0.15"), false);
        saver.update(0.0, &facts(unix, None));
        let (_, _, _, _, work) = lock.rows();
        let g = lock.g;
        // Screen rows above the work area (a CRT blends a font pixel down).
        let limit = g.oy + (g.sy + work * CELL - 2) * g.k;
        let n = (limit * 1920) as usize;
        assert_eq!(lock.img.px[..n], saver.img.px[..n]);
    }

    #[test]
    fn palettes_keep_text_readable() {
        let light = Palette {
            background: 0xf4f4f4,
            foreground: 0x202020,
            muted: 0x666666,
            border: 0xcccccc,
            focus: 0x3b6ea8,
        };
        for p in [pal(), light] {
            for c in Colours::ALL {
                let l = Look::new(*c, &p);
                assert!(contrast(l.text, l.screen) >= 4.5, "{c:?}");
                assert!(lightness(l.screen) < 0.35, "{c:?}");
            }
        }
    }

    #[test]
    fn wrapping_keeps_words() {
        assert_eq!(wrap("a bb ccc", 4), vec!["a bb", "ccc"]);
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
    }
}
