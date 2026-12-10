//! The `noir` scene: a 1940s film noir frame, an original composition.
//!
//! A dark office at night, seen on black and white film in the old
//! Academy ratio (1.37:1). Rain runs down the window: drops stick, slip and
//! run, leaving wet trails, while the city glows blurred behind the glass
//! and a hotel sign buzzes. Half-closed venetian blinds throw their stripes
//! on the wall, and now and then a passing car's lights sweep the stripes
//! slowly across the room. A quote is typed out on the wall, key by key,
//! with a typewriter's uneven rhythm. The picture has film grain, a soft
//! vignette, a faint flicker and the odd speck of dust.
//!
//! The frame is drawn in grey (one byte a pixel) and turned into the
//! output colour through a table at the end. It is a moving picture, so
//! every frame is drawn whole, at the film's own 24 frames a second, on an
//! even clock; with reduced motion (or the battery saver) one still frame
//! is drawn and nothing moves.

use super::paint::{self, mix, Img, Rect};
use super::text::TextRenderer;

pub const UW: f32 = 1000.0;
pub const UH: f32 = 730.0;
pub const MAX_SCALE: f32 = 1.4;
/// The film's frame rate.
pub const FPS: f32 = 24.0;

/// The window (outer frame), its panes' glass, the blinds' lower edge.
const WINDOW: (f32, f32, f32, f32) = (566.0, 64.0, 944.0, 600.0);
const FRAME_W: f32 = 16.0;
const MULLION: f32 = 12.0;
const BLINDS_TO: f32 = 236.0;
/// The desk's top edge, and the typed text's box.
const DESK_Y: f32 = 604.0;
const TEXT: (f32, f32, f32, f32) = (64.0, 120.0, 520.0, 470.0);
/// A car passes this often (seconds) and its lights take this long.
const SWEEP_EVERY: f32 = 46.0;
const SWEEP_TIME: f32 = 10.0;
/// Typing: hold the full quote, fade, pause.
const HOLD: f32 = 50.0;
const FADE: f32 = 1.6;
const PAUSE: f32 = 2.4;
/// Sliding drops on the glass.
const DROPS: usize = 14;

/// The scene's output colours: black, white and the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Colours {
    pub bg: u32,
    /// Grey 0..255 to colour.
    pub lut: Vec<u32>,
    pub warning: u32,
}

impl Colours {
    /// Black and white film: the theme gives only the white's temperature
    /// (a hint of its foreground).
    pub fn new(pal: &super::palette::Palette, warning: u32) -> Self {
        let white = mix(0xeeeeee, pal.foreground, 0.12);
        let lut = (0..256)
            .map(|v| {
                // A film's soft shoulder and toe.
                let x = v as f32 / 255.0;
                let y = x * x * (3.0 - 2.0 * x) * 0.35 + x * 0.65;
                mix(0x000000, white, y)
            })
            .collect();
        Self {
            bg: pal.background,
            lut,
            warning,
        }
    }
}

/// One drop on the glass: where, how big, how fast, and its trail.
#[derive(Clone, Debug)]
struct Drop {
    x: f32,
    y: f32,
    r: f32,
    v: f32,
    /// Running (true) or stuck, and when that changes.
    running: bool,
    until: f32,
    /// Where it has been, with when.
    trail: Vec<(f32, f32, f32)>,
    seed: u32,
}

/// What the lock or screensaver tells the scene.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts {
    /// A failed attempt: lightning.
    pub wrong: bool,
    pub reduced: bool,
}

/// The scene drawn at one size, with its moving parts.
pub struct Scene {
    pub s: f32,
    pub w: i32,
    pub h: i32,
    colours: Colours,
    /// The still picture in grey, with the vignette.
    base: Vec<u8>,
    /// The vignette alone, 0..256 (to scale moving light).
    vignette: Vec<u16>,
    /// The blinds' stripes where a car's light can fall, with the wall
    /// and the vignette: 0..255.
    stripes: Vec<u8>,
    /// The grain step last drawn (the grain changes at half the frame
    /// rate, the whole picture then; between, only what moves).
    grain_step: Option<u32>,
    /// The sweep was on last frame.
    swept: bool,
    /// Where light from the window can fall (the wall and the desk), 0..255.
    wall: Vec<u8>,
    /// Inside the glass (the drops' world), and the city behind it.
    glass: Vec<u8>,
    /// The typed text's coverage: pixel and opacity.
    ink: Vec<(u32, u8)>,
    grain: Vec<i8>,
    /// Grey level and grain to colour: 256 levels x 33 grain steps.
    toned: Vec<u32>,
    font: TextRenderer,
    /// The quote: its characters with their places and the times they
    /// are typed (seconds after the quote began).
    typed: Vec<(char, f32, f32, f32)>,
    /// How many characters are in `ink`, and its fade.
    inked: usize,
    quote_start: f32,
    quote_end: f32,
    drops: Vec<Drop>,
    last: f32,
    frame: Img,
    /// The grey frame before the colour table.
    grey: Vec<u8>,
    frames: u32,
}

impl Scene {
    pub fn new(s: f32, colours: Colours, font: &TextRenderer) -> Self {
        let s = s.max(0.05);
        let w = (UW * s).ceil() as i32;
        let h = (UH * s).ceil() as i32;
        let n = (w * h) as usize;
        let mut scene = Self {
            s,
            w,
            h,
            base: vec![0; n],
            vignette: vec![256; n],
            stripes: vec![0; n],
            grain_step: None,
            swept: false,
            wall: vec![0; n],
            glass: vec![0; n],
            ink: Vec::new(),
            grain: grain_table(),
            toned: Vec::new(),
            font: font.at_size((25.0 * s).max(7.0)),
            typed: Vec::new(),
            inked: 0,
            quote_start: 0.0,
            quote_end: f32::MAX,
            drops: Vec::new(),
            last: 0.0,
            frame: Img::new(w, h, colours.bg),
            grey: vec![0; n],
            frames: 0,
            colours,
        };
        scene.draw_still();
        scene.toned = toned(&scene.colours.lut);
        scene.drops = (0..DROPS)
            .map(|k| scene.new_drop(k as u32 * 7919 + 13, 0.0, true))
            .collect();
        scene
    }

    pub fn size(&self) -> Rect {
        (0, 0, self.w, self.h)
    }

    pub fn picture(&self) -> &Img {
        &self.frame
    }

    /// The glass of the four panes, in units.
    fn panes() -> [(f32, f32, f32, f32); 4] {
        let (x0, y0, x1, y1) = WINDOW;
        let (ix0, iy0, ix1, iy1) = (x0 + FRAME_W, y0 + FRAME_W, x1 - FRAME_W, y1 - FRAME_W);
        let mx = (ix0 + ix1) / 2.0;
        let my = (iy0 + iy1) / 2.0;
        let m = MULLION / 2.0;
        [
            (ix0, iy0, mx - m, my - m),
            (mx + m, iy0, ix1, my - m),
            (ix0, my + m, mx - m, iy1),
            (mx + m, my + m, ix1, iy1),
        ]
    }

    /// Draw the still parts in grey.
    fn draw_still(&mut self) {
        let (w, h, s) = (self.w, self.h, self.s);
        let mut room = vec![0f32; (w * h) as usize];
        // The wall: dark plaster, a little lighter towards the window.
        for y in 0..h {
            for x in 0..w {
                let (ux, uy) = (x as f32 / s, y as f32 / s);
                let tex = (paint::hash01(
                    (x as u32 / 2).wrapping_mul(73_856_093)
                        ^ (y as u32 / 2).wrapping_mul(19_349_663),
                ) - 0.5)
                    * 5.0;
                let toward = (1.0 - ((ux - 760.0).abs() / 900.0)).clamp(0.0, 1.0);
                let mut v = 20.0 + 16.0 * toward + tex - uy / UH * 6.0;
                // A picture rail along the wall.
                if (uy - 58.0).abs() < 3.0 && ux < WINDOW.0 - 10.0 {
                    v += 9.0;
                }
                room[(y * w + x) as usize] = v;
            }
        }
        // The streetlamp's stripes through the blinds, still, on the wall
        // left of the window.
        for y in 0..h {
            for x in 0..w {
                let (ux, uy) = (x as f32 / s, y as f32 / s);
                if ux > WINDOW.0 - 6.0 || uy > DESK_Y {
                    continue;
                }
                let k = blind_light(ux, uy, 300.0, 0.0);
                room[(y * w + x) as usize] += 38.0 * k;
                self.wall[(y * w + x) as usize] = 255;
            }
        }
        // The city behind the glass, blurred by the rain.
        let mut city = vec![0f32; (w * h) as usize];
        let (gx0, gy0, gx1, gy1) = WINDOW;
        for y in 0..h {
            for x in 0..w {
                let (ux, uy) = (x as f32 / s, y as f32 / s);
                if ux < gx0 || ux > gx1 || uy < gy0 || uy > gy1 {
                    continue;
                }
                // Sky: dark above, the city's glow low down.
                let glow = ((uy - gy0) / (gy1 - gy0)).powf(2.2);
                let mut v = 14.0 + 70.0 * glow;
                // Buildings: blocks of different heights with lit windows.
                let col = ((ux - gx0) / 46.0) as u32;
                let top = gy0 + 150.0 + paint::hash01(col.wrapping_mul(2_654_435_761)) * 260.0;
                if uy > top {
                    v = 18.0 + 10.0 * paint::hash01(col ^ 77);
                    let wx = ((ux - gx0) / 9.0) as u32;
                    let wy = ((uy - top) / 13.0) as u32;
                    let lit = paint::hash01(wx.wrapping_mul(97) ^ wy.wrapping_mul(131) ^ col) > 0.8;
                    let inside = (ux - gx0) % 9.0 > 3.0 && (uy - top) % 13.0 > 5.0;
                    if lit && inside {
                        v = 120.0 + 70.0 * paint::hash01(wx ^ wy);
                    }
                }
                // The hotel sign's dark board.
                let (sx, sy0, sy1) = (gx1 - 80.0, gy0 + 296.0, gy0 + 512.0);
                if (ux - sx).abs() < 20.0 && uy > sy0 && uy < sy1 {
                    v = 10.0;
                }
                city[(y * w + x) as usize] = v;
            }
        }
        blur(&mut city, w, h, (6.0 * s).max(1.0) as i32);
        blur(&mut city, w, h, (5.0 * s).max(1.0) as i32);
        // The sign's letters, H O T E L down the board, glowing.
        let mut letters = vec![0u32; (w * h) as usize];
        let mut sign_font = self.font.at_size((34.0 * s).max(8.0));
        for (k, ch) in "HOTEL".chars().enumerate() {
            let t = ch.to_string();
            let cw = f32::from(sign_font.width(&t));
            let x = (WINDOW.2 - 80.0) * s - cw / 2.0;
            let y = ((WINDOW.1 + 342.0 + k as f32 * 40.0) * s) as i32;
            sign_font.blend_into(&mut letters, w, x, y, &t, 0xffffff, 1.0, 0.0);
        }
        let mut glow: Vec<f32> = letters.iter().map(|p| (p & 255) as f32).collect();
        blur(&mut glow, w, h, (5.0 * s).max(1.0) as i32);
        for (i, c) in city.iter_mut().enumerate() {
            let sharp = (letters[i] & 255) as f32;
            *c = (*c + glow[i] * 0.55).max(sharp * 0.85);
        }
        let panes = Self::panes();
        for y in 0..h {
            for x in 0..w {
                let (ux, uy) = (x as f32 / s, y as f32 / s);
                let i = (y * w + x) as usize;
                let in_pane = panes
                    .iter()
                    .any(|p| ux >= p.0 && ux < p.2 && uy >= p.1 && uy < p.3);
                if in_pane {
                    let mut v = city[i];
                    // The blinds over the upper glass: slats with light
                    // between them.
                    if uy < BLINDS_TO {
                        let slat = ((uy - WINDOW.1) / 14.0).fract();
                        v = if slat < 0.62 {
                            12.0 + slat * 18.0
                        } else {
                            v * 0.8 + 8.0
                        };
                    } else {
                        self.glass[i] = 255;
                    }
                    // Static beads of rain on the lower glass.
                    room[i] = v;
                } else if ux >= WINDOW.0 && ux <= WINDOW.2 && uy >= WINDOW.1 && uy <= WINDOW.3 {
                    // The frame and mullions: dark painted wood, an edge lit.
                    let edge = panes
                        .iter()
                        .map(|p| dist_to_rect(ux, uy, *p))
                        .fold(f32::MAX, f32::min);
                    room[i] = 12.0 + if edge < 2.0 { 22.0 } else { 0.0 };
                }
            }
        }
        // The blinds' cord and the sill.
        for y in 0..h {
            for x in 0..w {
                let (ux, uy) = (x as f32 / s, y as f32 / s);
                let i = (y * w + x) as usize;
                if (ux - (WINDOW.0 + 30.0)).abs() < 1.2 && uy > BLINDS_TO && uy < BLINDS_TO + 120.0
                {
                    room[i] = 8.0;
                }
                if uy > WINDOW.3
                    && uy < WINDOW.3 + 9.0
                    && ux > WINDOW.0 - 14.0
                    && ux < WINDOW.2 + 14.0
                {
                    room[i] = 30.0 + (WINDOW.3 + 9.0 - uy) * 2.0;
                }
            }
        }
        // The desk, the hat and a glass, in silhouette with a rim of light.
        for y in 0..h {
            for x in 0..w {
                let (ux, uy) = (x as f32 / s, y as f32 / s);
                let i = (y * w + x) as usize;
                if uy >= DESK_Y {
                    let top = (uy - DESK_Y) < 4.0;
                    room[i] = if top { 46.0 } else { 9.0 + (UH - uy) * 0.04 };
                    self.wall[i] = if top { 255 } else { 60 };
                }
                // A fedora: a wide brim and a pinched crown with a dent.
                let dx = ux - 250.0;
                let brim = (dx / 108.0).powi(2) + ((uy - (DESK_Y - 5.0)) / 11.0).powi(2);
                let rise = ((DESK_Y - 8.0 - uy) / 64.0).clamp(0.0, 1.0);
                let half = 56.0 - 12.0 * rise;
                let top =
                    DESK_Y - 72.0 + 9.0 * (dx / 48.0).powi(2) + 7.0 * (-(dx / 13.0).powi(2)).exp();
                let crown = dx.abs() < half && uy > top && uy < DESK_Y - 6.0;
                if brim < 1.0 || crown {
                    room[i] = 6.0;
                    self.wall[i] = 0;
                    // The band, and the rim lit from the window.
                    if crown && uy > DESK_Y - 30.0 && uy < DESK_Y - 17.0 {
                        room[i] = 2.0;
                    }
                    if crown && dx > half - 4.0 {
                        room[i] = 34.0;
                    }
                    if crown && uy < top + 2.5 && dx > 0.0 {
                        room[i] = 26.0;
                    }
                    if brim < 1.0 && brim > 0.78 && dx > 20.0 && uy < DESK_Y - 4.0 {
                        room[i] = 30.0;
                    }
                }
                // A tumbler with a finger of whisky: the glass catches
                // the light at its edges and rim, the drink glows.
                let (gx, gw, gt) = (430.0, 19.0, DESK_Y - 44.0);
                let half = gw - (uy - gt) * 0.07;
                if uy > gt && uy < DESK_Y && (ux - gx).abs() < half {
                    let edge = half - (ux - gx).abs();
                    let drink = uy > DESK_Y - 20.0;
                    room[i] = if edge < 2.0 {
                        64.0
                    } else if drink {
                        44.0 + 18.0 * (1.0 - (ux - gx).abs() / half)
                    } else {
                        24.0 + 8.0 * (1.0 - (ux - gx).abs() / half)
                    };
                    if (uy - (DESK_Y - 20.0)).abs() < 1.0 || uy > DESK_Y - 4.0 {
                        room[i] = 78.0;
                    }
                    if uy < gt + 2.0 {
                        room[i] = 70.0;
                    }
                    self.wall[i] = 0;
                }
            }
        }
        // The vignette, and the picture into bytes.
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                let dx = (x as f32 / w as f32 - 0.5) * 2.0;
                let dy = (y as f32 / h as f32 - 0.5) * 2.0;
                let r2 = dx * dx * 0.8 + dy * dy;
                let k = (1.0 - 0.42 * r2).clamp(0.25, 1.0);
                self.vignette[i] = (k * 256.0) as u16;
                self.base[i] = (room[i] * k).clamp(0.0, 255.0) as u8;
            }
        }
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                if self.wall[i] == 0 {
                    continue;
                }
                let (ux, uy) = (x as f32 / s, y as f32 / s);
                let band = ((uy + ux * 0.18) / 26.0).fract();
                let k = paint::smooth((0.38 - (band - 0.5).abs()) / 0.1);
                let v = k * f32::from(self.wall[i]) * f32::from(self.vignette[i]) / 256.0;
                self.stripes[i] = v.clamp(0.0, 255.0) as u8;
            }
        }
        // Beads of rain resting on the lower glass.
        let panes = Self::panes();
        let mut beads = Vec::new();
        for k in 0..260u32 {
            let p = panes[(paint::hash(k ^ 0x51) % 4) as usize];
            let top = p.1.max(BLINDS_TO + 4.0);
            if top >= p.3 {
                continue;
            }
            let x = p.0 + 3.0 + paint::hash01(k ^ 0x77) * (p.2 - p.0 - 6.0);
            let y = top + paint::hash01(k ^ 0x99) * (p.3 - top - 3.0);
            let r = 1.2 + paint::hash01(k ^ 0x33).powi(3) * 3.8;
            beads.push((x * s, y * s, r * s));
        }
        self.grey.copy_from_slice(&self.base);
        for (x, y, r) in beads {
            self.lens(x, y, r);
        }
        self.base.copy_from_slice(&self.grey);
    }

    fn new_drop(&self, seed: u32, t: f32, anywhere: bool) -> Drop {
        let panes = Self::panes();
        let pane = panes[2 + (paint::hash(seed) % 2) as usize];
        let pane = if paint::hash01(seed ^ 5) < 0.35 {
            panes[(paint::hash(seed) % 2) as usize]
        } else {
            pane
        };
        let top = pane.1.max(BLINDS_TO + 6.0);
        let x = pane.0 + 8.0 + paint::hash01(seed ^ 11) * (pane.2 - pane.0 - 16.0);
        let y = if anywhere {
            top + paint::hash01(seed ^ 23) * (pane.3 - top) * 0.8
        } else {
            top + 4.0
        };
        Drop {
            x,
            y,
            r: 4.4 + paint::hash01(seed ^ 31) * 4.4,
            v: 0.0,
            running: false,
            until: t + 0.5 + paint::hash01(seed ^ 41) * 4.0,
            trail: Vec::new(),
            seed,
        }
    }

    /// A new quote, typed from time `t`: its lines and attribution.
    pub fn set_quote(
        &mut self,
        lines: &[String],
        attribution: Option<&str>,
        t: f32,
        at_once: bool,
    ) {
        let s = self.s;
        let adv = f32::from(self.font.width("M")).max(1.0);
        let cols = (((TEXT.2 - TEXT.0) * s) / adv).floor().max(8.0) as usize;
        let mut rows: Vec<String> = Vec::new();
        for line in lines {
            let mut cur = String::new();
            for word in line.split_whitespace() {
                let need =
                    cur.chars().count() + usize::from(!cur.is_empty()) + word.chars().count();
                if need > cols && !cur.is_empty() {
                    rows.push(std::mem::take(&mut cur));
                }
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(word);
            }
            rows.push(cur);
        }
        if let Some(by) = attribution {
            rows.push(String::new());
            let by = by.trim_start_matches("— ").trim();
            let tag = format!("-- {by}");
            let pad = cols.saturating_sub(tag.chars().count());
            rows.push(format!("{}{tag}", " ".repeat(pad)));
        }
        let line_h = 36.0 * s;
        let max_rows = (((TEXT.3 - TEXT.1) * s) / line_h).floor() as usize;
        rows.truncate(max_rows.max(1));
        // The typing rhythm: uneven, slower after a space or a stop, and a
        // pause for the carriage return.
        let mut typed = Vec::new();
        let mut at = 0.8;
        // The rhythm follows the text, so a quote types the same each time.
        let text_seed = rows
            .iter()
            .flat_map(|r| r.chars())
            .fold(0x811c_9dc5u32, |h, c| {
                (h ^ c as u32).wrapping_mul(0x0100_0193)
            });
        for (r, row) in rows.iter().enumerate() {
            for (c, ch) in row.chars().enumerate() {
                let seed = ((r as u32) << 16 ^ c as u32) ^ text_seed;
                at += 0.075 + paint::hash01(seed) * 0.085;
                if ch == ' ' {
                    at += 0.04;
                }
                if ".,;:!?".contains(ch) {
                    at += 0.14;
                }
                let x = TEXT.0 * s + c as f32 * adv;
                // A typewriter's letters sit a little unevenly.
                let jitter = (paint::hash01(seed ^ 99) - 0.5) * 1.4 * s;
                let y = TEXT.1 * s + (r as f32 + 1.0) * line_h + jitter;
                if ch != ' ' {
                    typed.push((ch, x, y, at));
                }
            }
            at += 0.55;
        }
        let last = typed.last().map_or(0.0, |c| c.3);
        self.typed = typed;
        self.inked = 0;
        self.ink.clear();
        self.quote_start = if at_once { t - last - 1.0 } else { t };
        self.quote_end = self.quote_start + last + HOLD;
    }

    /// The quote has been shown and faded: time for the next one.
    pub fn wants_quote(&self, t: f32) -> bool {
        self.typed.is_empty() || t >= self.quote_end + FADE + PAUSE
    }

    /// Ink every character typed by `t` into the coverage layer.
    fn type_up_to(&mut self, t: f32) {
        let since = t - self.quote_start;
        while self.inked < self.typed.len() && self.typed[self.inked].3 <= since {
            let (ch, x, y, _) = self.typed[self.inked];
            let seed = self.inked as u32 ^ 0x5bd1;
            // Uneven ink: some letters struck harder.
            let strength = 0.72 + paint::hash01(seed) * 0.28;
            let mut px = vec![0u32; 0];
            let gw = (f32::from(self.font.width("M")) * 1.6).ceil() as i32 + 4;
            let gh = (f32::from(self.font.line_height()) * 1.4).ceil() as i32 + 4;
            px.resize((gw * gh) as usize, 0);
            let base = (gh as f32 * 0.72) as i32;
            self.font.blend_into(
                &mut px,
                gw,
                2.0,
                base,
                &ch.to_string(),
                0xffffff,
                strength,
                0.0,
            );
            let (ox, oy) = (x.round() as i32 - 2, y.round() as i32 - base);
            for yy in 0..gh {
                for xx in 0..gw {
                    let a = (px[(yy * gw + xx) as usize] & 255) as u8;
                    if a == 0 {
                        continue;
                    }
                    let (sx, sy) = (ox + xx, oy + yy);
                    if sx < 0 || sy < 0 || sx >= self.w || sy >= self.h {
                        continue;
                    }
                    self.ink.push(((sy * self.w + sx) as u32, a));
                }
            }
            self.inked += 1;
        }
    }

    /// Move the drops on to `t`.
    fn rain(&mut self, t: f32) {
        let dt = (t - self.last).clamp(0.0, 0.1);
        self.last = t;
        let panes = Self::panes();
        for k in 0..self.drops.len() {
            let d = &mut self.drops[k];
            if t >= d.until {
                d.running = !d.running;
                let h = paint::hash01(d.seed ^ (t * 7.0) as u32);
                d.until = t + if d.running {
                    0.4 + h * 1.4
                } else {
                    0.3 + h * 2.2
                };
            }
            // Stick and slip: the speed eases towards running or stuck.
            let want = if d.running { 70.0 + d.r * 16.0 } else { 0.0 };
            d.v += (want - d.v) * (1.0 - (-dt / 0.14).exp());
            if d.v > 0.5 {
                d.y += d.v * dt;
                // A slight wander as it picks up the beads in its way.
                d.x += (paint::hash01(d.seed ^ (d.y as u32 / 9)) - 0.5) * 0.6 * dt * d.v / 30.0;
                if d.trail.last().is_none_or(|p| (d.y - p.1).abs() > 2.5) {
                    d.trail.push((d.x, d.y, t));
                }
            }
            d.trail.retain(|p| t - p.2 < 6.0);
            let bottom = panes
                .iter()
                .filter(|p| d.x >= p.0 && d.x < p.2)
                .map(|p| p.3)
                .fold(0.0, f32::max);
            let out = d.y > bottom - 2.0 || bottom == 0.0;
            if out {
                let seed = d.seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let trail = std::mem::take(&mut d.trail);
                let mut nd = self.new_drop(seed, t, false);
                nd.trail = trail;
                // The old trail stays and fades where it was.
                nd.trail.retain(|p| t - p.2 < 6.0);
                self.drops[k] = nd;
            }
        }
    }

    /// The headlights' sweep at `t`: the stripes' place (units) and
    /// strength 0..1, or none.
    pub fn sweep(t: f32) -> Option<(f32, f32)> {
        let u = (t - 8.0).rem_euclid(SWEEP_EVERY) / SWEEP_TIME;
        if !(0.0..1.0).contains(&u) || t < 8.0 {
            return None;
        }
        let strength = (u * std::f32::consts::PI).sin().powf(0.8);
        let at = -350.0 + paint::smooth(u) * 0.2 + u * 1050.0;
        Some((at, strength))
    }

    /// Draw the frame at `t` seconds. Returns the rectangles drawn (the
    /// whole picture).
    pub fn update(&mut self, t: f32, facts: &Facts) -> Vec<Rect> {
        let (w, h, s) = (self.w, self.h, self.s);
        if !facts.reduced {
            self.rain(t);
        }
        self.type_up_to(t);
        let fade = if t > self.quote_end {
            (1.0 - (t - self.quote_end) / FADE).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let frame_no = (t * FPS) as u32;
        let still = facts.reduced;
        // The grain, the flicker and the specks change every other frame;
        // the whole picture is drawn then, and between only what moves.
        let step = frame_no / 2;
        let whole = still || facts.wrong || self.grain_step != Some(step);
        self.grain_step = Some(step);
        let frame_no = step;
        // Projector flicker, and lightning on a failed attempt.
        let mut gain = if still {
            1.0
        } else {
            1.0 + (paint::hash01(frame_no ^ 0x9e37) - 0.5) * 0.035
        };
        if facts.wrong {
            let f = (t * 9.0).sin().max(0.0) * (t * 3.1).cos().abs();
            gain += f * 0.9;
        }
        let sign = if still {
            1.0
        } else {
            // The sign buzzes, and drops out now and then.
            let k = paint::hash01((t * 12.0) as u32 ^ 0x1234);
            if k < 0.03 {
                0.35
            } else {
                0.92 + k * 0.08
            }
        };
        let sweep = if still { None } else { Self::sweep(t) };
        let ink_v = (232.0 * fade) as i32;
        self.grey.copy_from_slice(&self.base);
        if sign < 1.0 {
            let (x0, y0, x1, y1) = (
                (((WINDOW.2 - 120.0) * s) as i32).clamp(0, w),
                (((WINDOW.1 + 290.0) * s) as i32).clamp(0, h),
                (((WINDOW.2 - 30.0) * s) as i32).clamp(0, w),
                (((WINDOW.1 + 520.0) * s) as i32).clamp(0, h),
            );
            let k = (0.75 + 0.25 * sign) * 256.0;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * w + x) as usize;
                    if self.glass[i] > 0 {
                        self.grey[i] = ((u32::from(self.grey[i]) * k as u32) >> 8) as u8;
                    }
                }
            }
        }
        if let Some((at, strength)) = sweep {
            self.light(at, strength);
        }
        if fade > 0.0 {
            for &(i, a) in &self.ink {
                let i = i as usize;
                let v = i32::from(self.grey[i]);
                self.grey[i] = (v + ((ink_v - v) * i32::from(a)) / 255).clamp(0, 255) as u8;
            }
        }
        if !still {
            self.draw_drops(t);
            self.streaks(frame_no);
        } else {
            self.draw_beads_still();
        }
        // Grain, flicker, the odd speck, then the colour table.
        let (gx, gy) = if still {
            (0, 0)
        } else {
            (
                paint::hash(frame_no) as usize & 255,
                paint::hash(frame_no ^ 0xabcd) as usize & 255,
            )
        };
        let speck = (!still && paint::hash01(frame_no ^ 0x77) < 0.18).then(|| {
            (
                (paint::hash01(frame_no ^ 1) * w as f32) as i32,
                (paint::hash01(frame_no ^ 2) * h as f32) as i32,
                (1.0 + paint::hash01(frame_no ^ 3) * 2.5 * s) as i32,
                paint::hash01(frame_no ^ 4) < 0.6,
            )
        });
        let level: Vec<usize> = (0..256)
            .map(|v| ((v as f32 * gain).round().clamp(0.0, 255.0) as usize) * 33)
            .collect();
        // What moves between grain steps: the glass, the typed text while
        // it types or fades, the wall while a car's light passes.
        let regions: Vec<Rect> = if whole {
            vec![self.size()]
        } else {
            let px = |r: (f32, f32, f32, f32)| {
                let x0 = ((r.0 * s) as i32).clamp(0, w);
                let y0 = ((r.1 * s) as i32).clamp(0, h);
                let x1 = ((r.2 * s).ceil() as i32).clamp(0, w);
                let y1 = ((r.3 * s).ceil() as i32).clamp(0, h);
                (x0, y0, x1 - x0, y1 - y0)
            };
            let mut r = vec![px(WINDOW)];
            let typing = self.inked < self.typed.len()
                || (t > self.quote_end && t < self.quote_end + FADE + 0.1);
            if typing {
                r.push(px((TEXT.0 - 4.0, TEXT.1, TEXT.2 + 40.0, TEXT.3)));
            }
            let sweeping = sweep.is_some();
            if sweeping || self.swept {
                r.push(px((0.0, 60.0, WINDOW.0, 570.0)));
            }
            self.swept = sweeping;
            r.retain(|q| q.2 > 0 && q.3 > 0);
            r
        };
        if whole {
            self.swept = sweep.is_some();
        }
        let lut = &self.colours.lut;
        let toned = &self.toned;
        let out = &mut self.frame.px;
        for &(rx, ry, rw, rh) in &regions {
            for y in ry as usize..(ry + rh) as usize {
                let row = ((y + gy) & 255) * 256;
                let grain = &self.grain[row..row + 256];
                let a = y * w as usize + rx as usize;
                let line = &self.grey[a..a + rw as usize];
                let dst = &mut out[a..a + rw as usize];
                for (k, (o, v)) in dst.iter_mut().zip(line).enumerate() {
                    let g = grain[(rx as usize + k + gx) & 255] as i32;
                    *o = toned[level[*v as usize] + (g.clamp(-16, 16) + 16) as usize];
                }
            }
        }
        if let Some((sx, sy, r, dark)) = speck.filter(|_| whole) {
            for yy in (sy - r).max(0)..(sy + r).min(h) {
                for xx in (sx - r).max(0)..(sx + r).min(w) {
                    if (xx - sx).pow(2) + (yy - sy).pow(2) <= r * r {
                        out[(yy * w + xx) as usize] = if dark { lut[4] } else { lut[200] };
                    }
                }
            }
        }
        self.frames += 1;
        regions
    }

    /// The headlights' stripes on the wall, left edge at `at` (units).
    fn light(&mut self, at: f32, strength: f32) {
        let (w, h, s) = (self.w, self.h, self.s);
        // The patch's soft edge across its width, in quarter units.
        let edge: Vec<f32> = (0..=1520)
            .map(|q| {
                let u = q as f32 / 4.0;
                paint::smooth(u / 40.0) * paint::smooth((380.0 - u) / 40.0)
            })
            .collect();
        let y0 = ((70.0 * s) as i32).clamp(0, h);
        let y1 = ((560.0 * s).ceil() as i32).clamp(0, h);
        for y in y0..y1 {
            let uy = y as f32 / s;
            let left = at - (uy - 120.0) * 0.55;
            let x0 = ((left * s) as i32).clamp(0, w);
            let x1 = (((left + 380.0) * s).ceil() as i32).clamp(0, w);
            let ey = paint::smooth((uy - 70.0) / 50.0)
                * paint::smooth((560.0 - uy) / 60.0)
                * strength
                * 64.0
                / 255.0;
            if ey <= 0.0 || x1 <= x0 {
                continue;
            }
            let mut q = (x0 as f32 / s - left) * 4.0;
            let dq = 4.0 / s;
            let row = (y * w) as usize;
            for x in x0 as usize..x1 as usize {
                let i = row + x;
                let k = self.stripes[i];
                if k != 0 {
                    let add = ey * edge[(q as usize).min(1520)] * f32::from(k);
                    self.grey[i] = self.grey[i].saturating_add(add as u8);
                }
                q += dq;
            }
        }
    }

    /// Rain falling outside, lit by the city: short slanted streaks.
    fn streaks(&mut self, frame: u32) {
        let (w, h, s) = (self.w, self.h, self.s);
        for k in 0..36u32 {
            let seed = frame.wrapping_mul(131) ^ k.wrapping_mul(7919);
            let x = (WINDOW.0 + 20.0 + paint::hash01(seed) * (WINDOW.2 - WINDOW.0 - 40.0)) * s;
            let y = (BLINDS_TO + paint::hash01(seed ^ 3) * (WINDOW.3 - BLINDS_TO)) * s;
            let len = (10.0 + paint::hash01(seed ^ 5) * 16.0) * s;
            let steps = len.max(1.0) as i32;
            for j in 0..steps {
                let px = (x - j as f32 * 0.25) as i32;
                let py = (y + j as f32) as i32;
                if px < 0 || py < 0 || px >= w || py >= h {
                    continue;
                }
                let i = (py * w + px) as usize;
                if self.glass[i] > 0 {
                    self.grey[i] = self.grey[i].saturating_add(14);
                }
            }
        }
    }

    /// The drops and their trails on the lower glass.
    fn draw_drops(&mut self, t: f32) {
        let (w, h, s) = (self.w, self.h, self.s);
        let drops = std::mem::take(&mut self.drops);
        for d in &drops {
            // The trail: a cleaner, darker streak where it wiped the glass.
            for p in &d.trail {
                let age = (t - p.2) / 6.0;
                let a = (1.0 - age).clamp(0.0, 1.0) * 0.35;
                let r = (d.r * 0.32 * s).max(0.8);
                let (cx, cy) = (p.0 * s, p.1 * s);
                for y in ((cy - r) as i32).max(0)..((cy + r).ceil() as i32).min(h) {
                    for x in ((cx - r) as i32).max(0)..((cx + r).ceil() as i32).min(w) {
                        let i = (y * w + x) as usize;
                        if self.glass[i] == 0 {
                            continue;
                        }
                        let dd =
                            ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                        if dd < r {
                            let v = f32::from(self.grey[i]);
                            self.grey[i] = (v * (1.0 - a * 0.5)) as u8;
                        }
                    }
                }
            }
            self.lens(d.x * s, d.y * s, d.r * s);
        }
        self.drops = drops;
    }

    /// The still picture's drops: a few at rest.
    fn draw_beads_still(&mut self) {
        let s = self.s;
        let beads: Vec<(f32, f32, f32)> = self
            .drops
            .iter()
            .map(|d| (d.x * s, d.y * s, d.r * s))
            .collect();
        for (x, y, r) in beads {
            self.lens(x, y, r);
        }
    }

    /// One drop: a small lens that shows the city upside down, a dark rim
    /// and a highlight.
    fn lens(&mut self, cx: f32, cy: f32, r: f32) {
        let (w, h) = (self.w, self.h);
        let r = r.max(1.2);
        for y in ((cy - r - 1.0) as i32).max(0)..((cy + r + 1.0).ceil() as i32).min(h) {
            for x in ((cx - r - 1.0) as i32).max(0)..((cx + r + 1.0).ceil() as i32).min(w) {
                let i = (y * w + x) as usize;
                if self.glass[i] == 0 {
                    continue;
                }
                let (dx, dy) = ((x as f32 + 0.5 - cx) / r, (y as f32 + 0.5 - cy) / r);
                let d2 = dx * dx + dy * dy * 1.15;
                if d2 > 1.0 {
                    continue;
                }
                // Mirrored: the glow from below shows in the top.
                let sy = (cy - dy * r * 3.0) as i32;
                let sx = (cx - dx * r * 3.0) as i32;
                let src = if sx >= 0 && sy >= 0 && sx < w && sy < h {
                    f32::from(self.base[(sy * w + sx) as usize])
                } else {
                    20.0
                };
                let mut v = src * 1.15 + 6.0;
                let rim = (d2 - 0.62).max(0.0) / 0.38;
                v *= 1.0 - rim * 0.65;
                let spec = ((dx + 0.35).powi(2) + (dy + 0.4).powi(2)).sqrt();
                if spec < 0.22 {
                    v += (1.0 - spec / 0.22) * 120.0;
                }
                let edge = ((1.0 - d2) * r).clamp(0.0, 1.0);
                let old = f32::from(self.grey[i]);
                self.grey[i] = (old + (v - old) * edge).clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Light through the blinds on the wall: slanted stripes in a parallelogram
/// patch whose left edge is at `at` (units). 0..1.
fn blind_light(x: f32, y: f32, at: f32, _phase: f32) -> f32 {
    // The patch: the window's shape thrown up and to the left.
    let slant = 0.55;
    let u = x - at + (y - 120.0) * slant;
    if !(0.0..380.0).contains(&u) || !(70.0..560.0).contains(&y) {
        return 0.0;
    }
    let edge = paint::smooth(u / 40.0)
        * paint::smooth((380.0 - u) / 40.0)
        * paint::smooth((y - 70.0) / 50.0)
        * paint::smooth((560.0 - y) / 60.0);
    // Slats: bright bands, slanted the other way, a little soft.
    let band = ((y + x * 0.18) / 26.0).fract();
    let stripe = paint::smooth((0.5 - (band - 0.5).abs() - 0.12) / 0.1);
    edge * stripe
}

fn dist_to_rect(x: f32, y: f32, r: (f32, f32, f32, f32)) -> f32 {
    let dx = (r.0 - x).max(0.0).max(x - r.2);
    let dy = (r.1 - y).max(0.0).max(y - r.3);
    (dx * dx + dy * dy).sqrt()
}

/// A box blur of radius `r`, horizontal then vertical.
fn blur(v: &mut [f32], w: i32, h: i32, r: i32) {
    if r <= 0 {
        return;
    }
    let mut tmp = vec![0f32; v.len()];
    let n = (2 * r + 1) as f32;
    for y in 0..h {
        let row = (y * w) as usize;
        let mut acc = 0.0;
        for x in -r..=r {
            acc += v[row + x.clamp(0, w - 1) as usize];
        }
        for x in 0..w {
            tmp[row + x as usize] = acc / n;
            acc += v[row + (x + r + 1).min(w - 1) as usize] - v[row + (x - r).max(0) as usize];
        }
    }
    for x in 0..w {
        let mut acc = 0.0;
        for y in -r..=r {
            acc += tmp[(y.clamp(0, h - 1) * w + x) as usize];
        }
        for y in 0..h {
            v[(y * w + x) as usize] = acc / n;
            acc += tmp[((y + r + 1).min(h - 1) * w + x) as usize]
                - tmp[((y - r).max(0) * w + x) as usize];
        }
    }
}

/// Every grey level with every grain step through the colour table: grain
/// is strongest in the mid greys, as on film.
fn toned(lut: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(256 * 33);
    for v in 0..256 {
        let f = v as f32 / 255.0;
        let mid = 0.45 + f * (1.0 - f) * 2.2;
        for g in -16..=16 {
            let x = (v as f32 + g as f32 * mid).clamp(0.0, 255.0) as usize;
            out.push(lut[x]);
        }
    }
    out
}

/// Film grain: a tile of noise, roughly Gaussian, about ±9 grey levels.
fn grain_table() -> Vec<i8> {
    (0..256 * 256u32)
        .map(|i| {
            let a = paint::hash01(i.wrapping_mul(3) ^ 0xdead);
            let b = paint::hash01(i.wrapping_mul(7) ^ 0xbeef);
            let c = paint::hash01(i.wrapping_mul(11) ^ 0xf00d);
            (((a + b + c) / 3.0 - 0.5) * 2.0 * 16.0) as i8
        })
        .collect()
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

    fn lines() -> Vec<String> {
        vec![
            "Cattle die, kinsmen die,".into(),
            "you yourself will also die.".into(),
        ]
    }

    #[test]
    fn the_quote_is_typed_key_by_key() {
        let Some(font) = font() else {
            return;
        };
        let mut scene = Scene::new(
            0.5,
            Colours::new(&super::super::palette::Palette::default(), 0),
            &font,
        );
        scene.set_quote(&lines(), Some("— Hávamál 77"), 0.0, false);
        assert!(!scene.wants_quote(1.0));
        scene.update(0.5, &Facts::default());
        assert_eq!(scene.inked, 0);
        scene.update(2.0, &Facts::default());
        let early = scene.inked;
        assert!(early > 0 && early < scene.typed.len());
        scene.update(30.0, &Facts::default());
        assert_eq!(scene.inked, scene.typed.len());
        // Typed in order, with gaps that vary.
        let gaps: Vec<f32> = scene.typed.windows(2).map(|p| p[1].3 - p[0].3).collect();
        assert!(gaps.iter().all(|g| *g > 0.0));
        let min = gaps.iter().cloned().fold(f32::MAX, f32::min);
        let max = gaps.iter().cloned().fold(0.0, f32::max);
        assert!(max > min * 2.0);
        assert!(scene.wants_quote(scene.quote_end + FADE + PAUSE + 0.1));
    }

    #[test]
    fn a_still_frame_is_the_same_every_time() {
        let Some(font) = font() else {
            return;
        };
        let c = Colours::new(&super::super::palette::Palette::default(), 0);
        let mut a = Scene::new(0.4, c.clone(), &font);
        let mut b = Scene::new(0.4, c, &font);
        let f = Facts {
            reduced: true,
            ..Facts::default()
        };
        a.set_quote(&lines(), None, 3.0, true);
        b.set_quote(&lines(), None, 9.0, true);
        a.update(3.0, &f);
        b.update(9.0, &f);
        assert_eq!(a.picture(), b.picture());
    }

    #[test]
    fn the_film_moves() {
        let Some(font) = font() else {
            return;
        };
        let mut scene = Scene::new(
            0.4,
            Colours::new(&super::super::palette::Palette::default(), 0),
            &font,
        );
        // Frame 240 starts a grain step: the whole picture; frame 241 only
        // what moves (the glass, the wall while the light passes).
        let first = scene.update(240.0 / FPS, &Facts::default());
        assert_eq!(first, vec![scene.size()]);
        let one = scene.picture().clone();
        let rects = scene.update(241.0 / FPS, &Facts::default());
        assert_ne!(&one, scene.picture());
        let area: i32 = rects.iter().map(|r| r.2 * r.3).sum();
        assert!(area < scene.w * scene.h * 3 / 4, "{rects:?}");
        assert_eq!(
            scene.update(242.0 / FPS, &Facts::default()),
            vec![scene.size()]
        );
        assert!(Scene::sweep(9.0).is_some() && Scene::sweep(30.0).is_none());
    }

    /// `NOIR_PREVIEW=dir cargo test --features retro --release
    /// noir::tests::preview -- --ignored`.
    #[test]
    #[ignore]
    fn preview() {
        let Some(dir) = std::env::var_os("NOIR_PREVIEW") else {
            return;
        };
        let Some(font) = font() else {
            return;
        };
        let s: f32 = std::env::var("NOIR_SCALE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0);
        let dir = std::path::PathBuf::from(dir);
        let mut scene = Scene::new(
            s,
            Colours::new(&super::super::palette::Palette::default(), 0xd7b36a),
            &font,
        );
        scene.set_quote(&lines(), Some("— Hávamál 77"), 0.0, false);
        let mut t = 0.0;
        for (k, until) in [3.0f32, 12.0, 14.0, 40.0].iter().enumerate() {
            while t < *until {
                t += 1.0 / FPS;
                scene.update(t, &Facts::default());
            }
            std::fs::write(dir.join(format!("noir-{k}.ppm")), scene.picture().ppm()).unwrap();
        }
        let started = std::time::Instant::now();
        for _ in 0..48 {
            t += 1.0 / FPS;
            scene.update(t, &Facts::default());
        }
        eprintln!(
            "noir: {:.2} ms a frame at {}x{}",
            started.elapsed().as_secs_f64() * 1000.0 / 48.0,
            scene.w,
            scene.h
        );
    }
}
