//! The suite's shared look: the two font patterns, the HiDPI scale, the
//! focus ring, the toast, the card, empty states and error lines. One place
//! for each, so every app looks and reads the same.
//!
//! - Fonts: [`MONO_PATTERN`] (the suite's monospace font, what
//!   [`Text::new`] loads), [`SANS_PATTERN`] ([`sans`]) and the runes
//!   ([`runes`]). Nirufont first, the fonts the suite used before it after,
//!   so a computer without Nirufont still draws text. The icons are
//!   [`crate::icons`] (the `nirufont-icons` map).
//! - Scale: [`scale`] is the HiDPI factor of every dimension: `NIRU_UI_SCALE`
//!   (0.75 to 2.5, `1` turns it off), else `ui_scale` in
//!   `~/.config/niruwm/appearance.toml` (a number, or `"auto"` for the
//!   monitor's physical size from RandR), else the X resource `Xft.dpi` / 96,
//!   else 1. The same rule NIRUBAR and NIRULAUNCHER follow. The shell finds
//!   it at start and again when the X resources change; an app with its own
//!   event loop calls [`detect_scale`].
//! - [`focus_ring`], [`toast_rect`] and [`toast`], [`card`]: one position,
//!   size and colour for all.
//! - [`empty_state`] and [`empty_text`]: "No notes yet: press Ctrl+N to
//!   write one".
//! - [`could_not`] and [`Problem`]: "Could not save the file: the disk is
//!   full. Free some space and try again."
use crate::canvas::{Canvas, Rect};
use crate::shell::Frame;
use crate::text::Text;
use crate::theme::Palette;
use std::sync::atomic::{AtomicU32, Ordering};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

// ------------------------------------------------------------------ fonts

/// The suite's monospace font, as `fc-match` reads it ([`Text::new`]).
pub const MONO_PATTERN: &str = crate::text::MONO;
/// Files tried when `fc-match` finds no monospace font.
pub const MONO_FILES: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    "/usr/share/fonts/dejavu/DejaVuSansMono.ttf",
];
/// The suite's sans-serif font, for running text that is not code.
pub const SANS_PATTERN: &str = "Nirufont Sans,Inter,Noto Sans,DejaVu Sans:style=Regular";
/// The runes for display sizes (lock screens): Nirufont Elderfuthark Carved.
pub const RUNES_CARVED_PATTERN: &str = "Nirufont Elderfuthark Carved:style=Regular";
/// The runes for interface sizes: Nirufont Elderfuthark Line.
pub const RUNES_LINE_PATTERN: &str = "Nirufont Elderfuthark Line:style=Regular";
/// Files tried when `fc-match` finds no sans-serif font.
pub const SANS_FILES: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
];

/// The suite's monospace font (the same as `Text::new(None)`).
pub fn mono() -> Result<Text, String> {
    Text::new(None)
}

/// The suite's sans-serif font.
pub fn sans() -> Result<Text, String> {
    Text::matching(SANS_PATTERN, SANS_FILES)
}

/// A Nirufont Elderfuthark style (Carved for display sizes, Line for small
/// ones), or `None` when it is not installed: the caller then shows the
/// transliteration instead. Only a font that really has the Elder Futhark
/// (U+16A0 to U+16EA) counts, since fc-match always answers with something.
pub fn runes(carved: bool) -> Option<Text> {
    let pattern = if carved {
        RUNES_CARVED_PATTERN
    } else {
        RUNES_LINE_PATTERN
    };
    let t = Text::matching(pattern, &[]).ok()?.without_symbols();
    ('\u{16A0}'..='\u{16EA}').all(|c| t.covers(c)).then_some(t)
}

/// True when Nirufont (Mono with its icons) is installed and is the suite's
/// monospace: the apps then use the Nirufont icons, else their old glyphs.
pub fn nirufont() -> bool {
    mono().map(|t| t.is_nirufont()).unwrap_or(false)
}

// ------------------------------------------------------------------ scale

/// The bits of the f32 scale (1.0).
static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// The HiDPI factor of every dimension (1 on a normal screen).
pub fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

/// Set the scale (tests, or an app that finds it another way).
pub fn set_scale(s: f32) {
    SCALE.store(clamp_scale(s).to_bits(), Ordering::Relaxed);
}

/// `v` logical pixels at the current scale, rounded.
pub fn px(v: i32) -> i32 {
    px_at(v, scale())
}

/// `v` logical pixels at scale `s`, rounded.
pub fn px_at(v: i32, s: f32) -> i32 {
    if s == 1.0 {
        v
    } else {
        (v as f32 * s).round() as i32
    }
}

/// `v` logical pixels at the current scale.
pub fn pxf(v: f32) -> f32 {
    v * scale()
}

fn clamp_scale(s: f32) -> f32 {
    if s.is_finite() {
        s.clamp(0.75, 2.5)
    } else {
        1.0
    }
}

/// What the user set in `appearance.toml`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScaleSetting {
    Factor(f32),
    /// From the monitor's physical size.
    Auto,
}

/// The scale from what is known, in the order of the rule: the
/// environment, the setting, `Xft.dpi`, and (only with `ui_scale = "auto"`)
/// the physical DPI rounded to a quarter.
pub fn scale_from(
    env: Option<&str>,
    setting: Option<ScaleSetting>,
    xft_dpi: Option<f32>,
    physical_dpi: impl FnOnce() -> Option<f32>,
) -> f32 {
    if let Some(s) = env.and_then(|v| v.trim().parse::<f32>().ok()) {
        return clamp_scale(s);
    }
    match setting {
        Some(ScaleSetting::Factor(f)) => return clamp_scale(f),
        Some(ScaleSetting::Auto) => {
            if let Some(d) = physical_dpi() {
                return clamp_scale((d / 96.0 * 4.0).round() / 4.0);
            }
        }
        None => {}
    }
    xft_dpi.map(|d| clamp_scale(d / 96.0)).unwrap_or(1.0)
}

/// `ui_scale` at the top of `appearance.toml` (before any table).
pub fn parse_setting(toml: &str) -> Option<ScaleSetting> {
    for line in toml.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            return None;
        }
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        if k.trim() != "ui_scale" {
            continue;
        }
        let v = v.split('#').next().unwrap_or("").trim().trim_matches('"');
        if v.eq_ignore_ascii_case("auto") {
            return Some(ScaleSetting::Auto);
        }
        return v.parse::<f32>().ok().map(ScaleSetting::Factor);
    }
    None
}

/// `Xft.dpi` in an X resource database string.
pub fn parse_xft_dpi(resources: &str) -> Option<f32> {
    resources
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            (k.trim() == "Xft.dpi").then(|| v.trim().parse::<f32>().ok())?
        })
        .filter(|d| (24.0..=960.0).contains(d))
}

/// `Xft.dpi` of the X resources on the root window, if set.
pub fn xft_dpi(c: &RustConnection, screen: usize) -> Option<f32> {
    let root = c.setup().roots[screen].root;
    let r = c
        .get_property(
            false,
            root,
            AtomEnum::RESOURCE_MANAGER,
            AtomEnum::STRING,
            0,
            1 << 16,
        )
        .ok()?
        .reply()
        .ok()?;
    parse_xft_dpi(&String::from_utf8_lossy(&r.value))
}

/// The DPI of the primary monitor (else the first) from its physical
/// width (RandR 1.5 monitors).
pub fn physical_dpi(c: &RustConnection, screen: usize) -> Option<f32> {
    use x11rb::protocol::randr::ConnectionExt as _;
    let root = c.setup().roots[screen].root;
    let r = c.randr_get_monitors(root, true).ok()?.reply().ok()?;
    let m = r
        .monitors
        .iter()
        .find(|m| m.primary)
        .or_else(|| r.monitors.first())?;
    (m.width_in_millimeters >= 40)
        .then(|| m.width as f32 * 25.4 / m.width_in_millimeters as f32)
        .filter(|d| (48.0..=600.0).contains(d))
}

/// Find the scale on this connection and use it from now on. Returns it.
pub fn detect_scale(c: &RustConnection, screen: usize) -> f32 {
    let env = std::env::var("NIRU_UI_SCALE").ok();
    let setting = if env.is_none() {
        std::fs::read_to_string(crate::theme::config_home().join("niruwm/appearance.toml"))
            .ok()
            .and_then(|t| parse_setting(&t))
    } else {
        None
    };
    let xft = if env.is_none() && setting.is_none() {
        xft_dpi(c, screen)
    } else {
        None
    };
    let s = scale_from(env.as_deref(), setting, xft, || physical_dpi(c, screen));
    set_scale(s);
    s
}

// ------------------------------------------------------------ focus ring

/// The focus ring: this many pixels wide, this far outside the focused
/// thing, with this corner radius (all before scaling).
pub const FOCUS_RING_WIDTH: i32 = 2;
pub const FOCUS_RING_GAP: i32 = 2;
pub const FOCUS_RING_RADIUS: i32 = 5;

/// The rectangle the focus ring of `r` is drawn on.
pub fn focus_ring_rect(r: Rect) -> Rect {
    let g = px(FOCUS_RING_GAP);
    Rect::new(r.x - g, r.y - g, r.w + 2 * g, r.h + 2 * g)
}

/// Draw the focus ring around `r` in the accent colour.
pub fn focus_ring(cv: &mut Canvas, r: Rect, p: &Palette) {
    cv.round_frame(
        focus_ring_rect(r),
        px(FOCUS_RING_RADIUS),
        p.accent,
        px(FOCUS_RING_WIDTH),
    );
}

// ----------------------------------------------------------------- cards

/// A raised card (dialogs, the help overlay, toasts): the surface colour,
/// a one-pixel border, rounded corners.
pub fn card(cv: &mut Canvas, r: Rect, p: &Palette) {
    let rad = px(8);
    cv.round_fill(r, rad, p.surface);
    cv.round_frame(r, rad, p.border, px(1).max(1));
}

// ---------------------------------------------------------------- toasts

/// What a toast says, which sets its marker colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Success,
    Warning,
    Error,
}

impl Tone {
    pub fn color(self, p: &Palette) -> u32 {
        match self {
            Tone::Info => p.accent,
            Tone::Success => p.success,
            Tone::Warning => p.warning,
            Tone::Error => p.error,
        }
    }
}

/// How long a toast stays: a few seconds, errors longer.
pub fn toast_duration(t: Tone) -> std::time::Duration {
    std::time::Duration::from_millis(match t {
        Tone::Error | Tone::Warning => 6000,
        _ => 3000,
    })
}

/// Where a toast of `w` by `h` goes in `area`: centred, near the bottom.
pub fn toast_rect(area: Rect, w: i32, h: i32) -> Rect {
    let w = w.min(area.w - 2 * px(16)).max(0);
    Rect::new(area.x + (area.w - w) / 2, area.bottom() - px(24) - h, w, h)
}

/// The rectangle the toast with `msg` covers (to mark it dirty).
pub fn toast_bounds(f_text: &mut Text, font_px: f32, area: Rect, msg: &str) -> Rect {
    let size = f_text.size(font_px * scale());
    let (w, h) = toast_size(f_text, size, msg);
    toast_rect(area, w, h)
}

fn toast_size(t: &mut Text, size: crate::text::Size, msg: &str) -> (i32, i32) {
    let pad = px(14);
    (
        t.width(msg, size) + 2 * pad + px(10),
        size.height + 2 * px(9),
    )
}

/// Draw a toast with `msg` in `area` (normally the whole window).
pub fn toast(f: &mut Frame, area: Rect, msg: &str, tone: Tone) {
    let p = &f.theme.palette;
    let size = f.text.size(f.theme.font_px * scale());
    let (w, h) = toast_size(f.text, size, msg);
    let r = toast_rect(area, w, h);
    if !f.cv.sees(&r) {
        return;
    }
    card(f.cv, r, p);
    let pad = px(14);
    let dot = px(6);
    f.cv.round_fill(
        Rect::new(r.x + pad, r.y + (r.h - dot) / 2, dot, dot),
        dot / 2,
        tone.color(p),
    );
    let tx = r.x + pad + px(10);
    let msg = f.text.ellipsize(msg, size, r.right() - pad - tx);
    f.text.draw(
        f.cv,
        tx,
        r.y + (r.h - size.height) / 2,
        &msg,
        size,
        p.foreground,
    );
}

// ---------------------------------------------------------- empty states

/// "No notes yet: press Ctrl+N to write one" (`to` may be empty:
/// "No notes yet: press Ctrl+N").
pub fn empty_text(what: &str, key: &str, to: &str) -> String {
    if to.is_empty() {
        format!("No {what} yet: press {key}")
    } else {
        format!("No {what} yet: press {key} to {to}")
    }
}

/// An empty view: `line` centred in `area` and an optional `hint` below
/// it, muted.
pub fn empty_state(f: &mut Frame, area: Rect, line: &str, hint: Option<&str>) {
    let p = &f.theme.palette;
    let size = f.text.size(f.theme.font_px * scale());
    let gap = px(6);
    let total = size.height + hint.map_or(0, |_| gap + size.height);
    let mut y = area.y + (area.h - total) / 2;
    for (s, c) in [(Some(line), p.foreground), (hint, p.muted)] {
        let Some(s) = s else { continue };
        let s = f.text.ellipsize(s, size, area.w - 2 * px(16));
        let w = f.text.width(&s, size);
        f.text.draw(f.cv, area.x + (area.w - w) / 2, y, &s, size, c);
        y += size.height + gap;
    }
}

// ---------------------------------------------------------------- errors

/// "Could not open the file: permission denied". The reason loses a
/// trailing full stop and starts in lower case unless it is a name.
pub fn could_not(action: &str, reason: &str) -> String {
    format!("Could not {}: {}", action.trim(), tidy_reason(reason))
}

fn tidy_reason(reason: &str) -> String {
    let r = reason.trim().trim_end_matches('.').trim();
    let mut cs = r.chars();
    match (cs.next(), cs.next()) {
        // "Permission denied" -> "permission denied", "IO" stays.
        (Some(a), Some(b)) if a.is_uppercase() && b.is_lowercase() => {
            a.to_lowercase().chain(r[a.len_utf8()..].chars()).collect()
        }
        _ => r.to_string(),
    }
}

/// An error for the user: what failed, why, and what to do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub action: String,
    pub reason: String,
    pub next: Option<String>,
}

impl Problem {
    pub fn new(action: impl Into<String>, reason: impl std::fmt::Display) -> Self {
        Problem {
            action: action.into(),
            reason: reason.to_string(),
            next: None,
        }
    }

    /// The next step ("Free some space and try again").
    pub fn next(mut self, step: impl Into<String>) -> Self {
        self.next = Some(step.into());
        self
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&could_not(&self.action, &self.reason))?;
        if let Some(n) = self
            .next
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            let n = n.trim_end_matches('.');
            write!(f, ". {n}.")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_rule() {
        let none = || None;
        assert_eq!(scale_from(None, None, None, none), 1.0);
        assert_eq!(scale_from(None, None, Some(96.0), none), 1.0);
        assert_eq!(scale_from(None, None, Some(144.0), none), 1.5);
        assert_eq!(scale_from(Some("1"), None, Some(192.0), none), 1.0);
        assert_eq!(scale_from(Some("9"), None, None, none), 2.5);
        assert_eq!(scale_from(Some("x"), None, Some(192.0), none), 2.0);
        let s = Some(ScaleSetting::Factor(1.25));
        assert_eq!(scale_from(None, s, Some(192.0), none), 1.25);
        // Auto rounds the physical DPI to a quarter, and falls back to
        // Xft.dpi when RandR says nothing.
        let auto = Some(ScaleSetting::Auto);
        assert_eq!(scale_from(None, auto, None, || Some(166.0)), 1.75);
        assert_eq!(scale_from(None, auto, None, || Some(100.0)), 1.0);
        assert_eq!(scale_from(None, auto, Some(144.0), none), 1.5);
        // Physical size is never used without "auto".
        assert_eq!(scale_from(None, None, None, || Some(220.0)), 1.0);
    }

    #[test]
    fn settings_and_resources() {
        assert_eq!(
            parse_setting("ui_scale = 1.5\n"),
            Some(ScaleSetting::Factor(1.5))
        );
        assert_eq!(
            parse_setting("ui_scale = \"auto\" # x"),
            Some(ScaleSetting::Auto)
        );
        assert_eq!(parse_setting("[colors]\nui_scale = 2"), None);
        assert_eq!(parse_setting("theme = \"a\""), None);
        assert_eq!(
            parse_xft_dpi("Xft.antialias:\t1\nXft.dpi:\t144\n"),
            Some(144.0)
        );
        assert_eq!(parse_xft_dpi("Xft.dpi: 0"), None);
        assert_eq!(parse_xft_dpi(""), None);
    }

    #[test]
    fn px_follows_the_scale() {
        // The global stays 1 in tests (other tests paint with it).
        assert_eq!(px_at(10, 1.5), 15);
        assert_eq!(px_at(7, 1.0), 7);
        assert_eq!(px_at(3, 1.25), 4);
        assert_eq!(clamp_scale(f32::NAN), 1.0);
        assert_eq!(clamp_scale(0.1), 0.75);
        assert_eq!(scale(), 1.0);
    }

    #[test]
    fn words() {
        assert_eq!(
            empty_text("notes", "Ctrl+N", "write one"),
            "No notes yet: press Ctrl+N to write one"
        );
        assert_eq!(
            empty_text("files", "Ctrl+O", ""),
            "No files yet: press Ctrl+O"
        );
        assert_eq!(
            could_not("open the file", "Permission denied (os error 13)."),
            "Could not open the file: permission denied (os error 13)"
        );
        assert_eq!(
            could_not("reach it", "DNS failed"),
            "Could not reach it: DNS failed"
        );
        assert_eq!(
            Problem::new("save the note", "No space left on device")
                .next("Free some space and try again.")
                .to_string(),
            "Could not save the note: no space left on device. Free some space and try again."
        );
        assert_eq!(Problem::new("x", "y").to_string(), "Could not x: y");
    }

    #[test]
    fn toast_sits_bottom_centre() {
        let r = toast_rect(Rect::new(0, 0, 800, 600), 200, 30);
        assert_eq!((r.x, r.y, r.w, r.h), (300, 546, 200, 30));
        // Never wider than the window.
        let r = toast_rect(Rect::new(0, 0, 100, 100), 400, 30);
        assert!(r.x >= 0 && r.right() <= 100);
    }
}
