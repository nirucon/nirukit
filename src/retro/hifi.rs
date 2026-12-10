//! The `hifi` scene: a 1970s hi-fi rack in the theme's colours, an
//! original design (no real make or model).
//!
//! The upper unit is a stereo amplifier with two backlit analog VU meters,
//! LEFT and RIGHT, driven by NIRUAUVI's per-channel levels through real
//! meter ballistics ([`super::levels::Needle`]), each with a PEAK lamp. The
//! lower unit is a cassette deck: the cassette behind its smoked window
//! turns its reels only while music plays, the tape counter's wheels roll
//! with it and the PLAY key stays down. In silence everything comes to rest
//! and nothing is drawn.
//!
//! The scene is drawn in its own units ([`UW`] x [`UH`]) at `s` pixels a
//! unit. Everything still is drawn once into a base picture; a frame then
//! redraws only the rectangles whose moving parts changed (a needle's sweep,
//! a hub, a counter wheel, a lamp), so a resting rack costs nothing.

use super::levels::{self, Lamp, Needle, Sample};
use super::paint::{self, mix, sd_circle, sd_rrect, sd_segment, sd_taper, smooth, Img, Rect};
use super::text::TextRenderer;
use std::f32::consts::PI;

/// The scene's size in units.
pub const UW: f32 = 1000.0;
pub const UH: f32 = 800.0;
/// At most this many pixels a unit.
pub const MAX_SCALE: f32 = 1.5;

const RECEIVER: (f32, f32, f32, f32) = (20.0, 16.0, 980.0, 408.0);
const DECK: (f32, f32, f32, f32) = (20.0, 428.0, 980.0, 784.0);
/// The meter windows (bezel outside), left and right.
const METERS: [(f32, f32, f32, f32); 2] = [(74.0, 52.0, 482.0, 312.0), (518.0, 52.0, 926.0, 312.0)];
/// Inset of the lit face inside a meter window.
const BEZEL: f32 = 12.0;
/// The needle's pivot below the face's bottom edge, its length and the
/// angle of the scale's ends from vertical (degrees).
const PIVOT_DROP: f32 = 38.0;
const NEEDLE_LEN: f32 = 238.0;
const SWING: f32 = 47.0;
/// PEAK lamps, under each meter's right corner.
const LAMPS: [(f32, f32); 2] = [(458.0, 346.0), (902.0, 346.0)];
const LAMP_R: f32 = 7.0;
const POWER_LAMP: (f32, f32) = (96.0, 346.0);
/// The cassette window, the shell, its label and the reel window.
const WINDOW: (f32, f32, f32, f32) = (70.0, 462.0, 566.0, 752.0);
const SHELL: (f32, f32, f32, f32) = (96.0, 480.0, 540.0, 738.0);
const LABEL: (f32, f32, f32, f32) = (122.0, 496.0, 514.0, 600.0);
const TAPE_WINDOW: (f32, f32, f32, f32) = (176.0, 612.0, 460.0, 688.0);
const HUBS: [(f32, f32); 2] = [(228.0, 650.0), (408.0, 650.0)];
const HUB_R: f32 = 25.0;
/// The tape packs on the hubs at the start: the supply reel full.
const PACK: [f32; 2] = [62.0, 34.0];
const COUNTER: (f32, f32, f32, f32) = (622.0, 478.0, 742.0, 528.0);
const KEYS_Y: (f32, f32) = (676.0, 742.0);
const KEYS_X: (f32, f32) = (600.0, 936.0);
const KEY_COUNT: usize = 6;
const PLAY_KEY: usize = 1;
const PLAY_LAMP: (f32, f32) = (950.0, 500.0);

/// Tape speed in reel turns a second at the hub (spin is faster on the
/// emptier reel): the take-up hub turns about this fast.
const TAPE_TURNS: f32 = 0.55;
/// Counter units a second of play.
const COUNT_RATE: f32 = 0.9;
/// How fast the transport reaches speed and stops (seconds).
const SPIN_UP: f32 = 0.35;
const SPIN_DOWN: f32 = 0.22;

/// The scene's colours, from the theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Colours {
    pub bg: u32,
    pub fg: u32,
    pub muted: u32,
    pub border: u32,
    pub accent: u32,
    pub warning: u32,
    /// The meters' backlight.
    pub lamp: u32,
    /// The brushed face of both units.
    pub metal: u32,
    /// Engraving on the face.
    pub ink: u32,
}

impl Colours {
    pub fn new(pal: &super::palette::Palette, warning: u32) -> Self {
        let bg = pal.background;
        let fg = pal.foreground;
        let accent = paint::accent(pal.focus, fg, bg);
        // A warm incandescent light behind the theme's accent.
        let lamp = mix(mix(accent, 0xffc56a, 0.55), 0xfff4dc, 0.18);
        let dark_theme = paint::luma(bg) < 110.0;
        let metal = if dark_theme {
            mix(mix(bg, pal.muted, 0.17), 0x0a0a0a, 0.1)
        } else {
            mix(bg, 0x1a1a1a, 0.82)
        };
        let ink = mix(metal, if dark_theme { fg } else { 0xe8e8e8 }, 0.72);
        Self {
            bg,
            fg,
            muted: pal.muted,
            border: pal.border,
            accent,
            warning,
            lamp,
            metal,
            ink,
        }
    }
}

/// What the scene shows at one moment, quantised so that equal values draw
/// the same pixels.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Look {
    /// The needles on the scale, in 1/8192 of [`Needle::STOP`].
    pub needles: [u16; 2],
    /// The PEAK lamps, 0..32.
    pub lamps: [u8; 2],
    /// The hubs' turn, in 1/2048 of a turn.
    pub hubs: [u16; 2],
    /// The tape counter in 1/32 of a unit (three wheels, 000 to 999).
    pub counter: u32,
    /// The PLAY key is down and its lamp lit.
    pub playing: bool,
    /// A failed attempt: the lamps glow in the warning colour.
    pub wrong: bool,
    /// The cassette label's second line: the tune that plays, if known.
    pub label: String,
}

/// The rack's moving parts between frames.
#[derive(Clone, Debug, Default)]
pub struct Rack {
    needles: [Needle; 2],
    lamps: [Lamp; 2],
    /// Transport speed 0..1, hub angles in turns, the counter.
    speed: f32,
    hubs: [f32; 2],
    counter: f32,
}

/// What the lock or screensaver tells the rack.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts {
    /// The levels now (zero without NIRUAUVI).
    pub sample: Sample,
    /// Music plays (the reels turn).
    pub playing: bool,
    pub wrong: bool,
    /// The appearance contract's reduced motion or the battery saver: the
    /// needles and reels keep still.
    pub reduced: bool,
}

impl Rack {
    /// A rack whose tape has played `seconds` before (the screensaver and
    /// the lock start part way into the tape, so the packs differ).
    pub fn new(seed: u32) -> Self {
        Self {
            counter: (seed % 400) as f32 + 40.0,
            hubs: [paint::hash01(seed), paint::hash01(seed ^ 0x55)],
            ..Self::default()
        }
    }

    /// Move everything on by `dt` seconds. Returns the look and whether
    /// anything still moves (a frame is due again).
    pub fn step(&mut self, facts: &Facts, label: &str, dt: f32) -> (Look, bool) {
        let dt = dt.clamp(0.0, 0.25);
        let mut moving = false;
        for c in 0..2 {
            let target = if facts.reduced {
                0.0
            } else {
                levels::deflection(facts.sample.rms[c])
            };
            moving |= self.needles[c].step(target, dt);
            let peak = if facts.reduced {
                0.0
            } else {
                facts.sample.peak[c]
            };
            moving |= self.lamps[c].step(peak, dt);
        }
        let want = if facts.playing && !facts.reduced {
            1.0
        } else {
            0.0
        };
        if self.speed != want {
            let rate = if want > self.speed {
                1.0 / SPIN_UP
            } else {
                1.0 / SPIN_DOWN
            };
            self.speed = if want > self.speed {
                (self.speed + rate * dt).min(want)
            } else {
                (self.speed - rate * dt).max(want)
            };
            moving = true;
        }
        if self.speed > 0.0 {
            // Constant tape speed: the fuller reel turns slower.
            let (rl, rr) = self.packs();
            let v = TAPE_TURNS * HUB_R * 1.7 * dt * smooth(self.speed);
            self.hubs[0] = (self.hubs[0] + v / rl).rem_euclid(1.0);
            self.hubs[1] = (self.hubs[1] + v / rr).rem_euclid(1.0);
            self.counter = (self.counter + COUNT_RATE * dt * smooth(self.speed)).rem_euclid(1000.0);
            moving = true;
        }
        let q = |x: f32| (x.clamp(0.0, Needle::STOP) / Needle::STOP * 8192.0).round() as u16;
        let look = Look {
            needles: [q(self.needles[0].x), q(self.needles[1].x)],
            lamps: [
                (self.lamps[0].glow * 32.0).round() as u8,
                (self.lamps[1].glow * 32.0).round() as u8,
            ],
            hubs: [
                (self.hubs[0] * 2048.0).round() as u16 % 2048,
                (self.hubs[1] * 2048.0).round() as u16 % 2048,
            ],
            counter: (self.counter * 32.0).round() as u32 % 32000,
            playing: facts.playing && !facts.reduced || self.speed > 0.0,
            wrong: facts.wrong,
            label: label.to_string(),
        };
        (look, moving)
    }

    /// The tape packs' radii, which change slowly as the tape plays.
    fn packs(&self) -> (f32, f32) {
        let played = (self.counter / 1000.0).clamp(0.0, 1.0);
        let area = PACK[0] * PACK[0] + PACK[1] * PACK[1] - 2.0 * HUB_R * HUB_R;
        let left = (HUB_R * HUB_R + area * (1.0 - played) * 0.86).sqrt();
        let right = (HUB_R * HUB_R + area * played * 0.86 + 60.0).sqrt();
        (left.max(HUB_R + 2.0), right.max(HUB_R + 2.0))
    }
}

/// A meter's face and the parts in front of the needle.
#[derive(Clone, Debug)]
struct Meter {
    /// The face rectangle in pixels.
    rect: Rect,
    /// The pivot in scene pixels.
    pivot: (f32, f32),
    /// The face with its printed scale, lit.
    face: Img,
    /// What lies over the needle (the pivot cover, glass glare) and its
    /// opacity.
    over: Img,
    alpha: Vec<f32>,
}

/// The scene drawn at one size.
pub struct Scene {
    pub s: f32,
    pub w: i32,
    pub h: i32,
    colours: Colours,
    base: Img,
    meters: [Meter; 2],
    label_font: TextRenderer,
    hand_font: TextRenderer,
    digit_font: TextRenderer,
    /// The counter's digit strip: 0..9 then 0 again, one cell each.
    digits: Img,
    frame: Option<(Look, Img)>,
}

impl Scene {
    pub fn new(s: f32, colours: Colours, font: &TextRenderer) -> Self {
        let s = s.max(0.05);
        let w = (UW * s).ceil() as i32;
        let h = (UH * s).ceil() as i32;
        let mut label_font = font.at_size((15.0 * s).max(7.0));
        let mut big_font = font.at_size((34.0 * s).max(9.0));
        let hand_font = font.at_size((19.0 * s).max(8.0));
        let mut digit_font = font.at_size((30.0 * s).max(8.0));
        let mut base = Img::new(w, h, colours.bg);
        draw_rack(&mut base, s, &colours, &mut label_font, &mut big_font);
        let meters = [0, 1].map(|i| meter(&base, s, &colours, i, &mut label_font));
        let digits = digit_strip(s, &colours, &mut digit_font);
        Self {
            s,
            w,
            h,
            colours,
            base,
            meters,
            label_font,
            hand_font,
            digit_font,
            digits,
            frame: None,
        }
    }

    pub fn size(&self) -> Rect {
        (0, 0, self.w, self.h)
    }

    fn px(&self, r: (f32, f32, f32, f32)) -> Rect {
        let s = self.s;
        let x0 = (r.0 * s).floor() as i32;
        let y0 = (r.1 * s).floor() as i32;
        (
            x0,
            y0,
            (r.2 * s).ceil() as i32 - x0,
            (r.3 * s).ceil() as i32 - y0,
        )
    }

    fn needle_tip(&self, m: usize, value: u16) -> ((f32, f32), (f32, f32)) {
        let s = self.s;
        let (px, py) = self.meters[m].pivot;
        let x = f32::from(value) / 8192.0 * Needle::STOP;
        let ang = (-SWING + 2.0 * SWING * x).to_radians();
        let len = NEEDLE_LEN * s;
        ((px, py), (px + ang.sin() * len, py - ang.cos() * len))
    }

    /// The band of the face a needle at `value` covers, with its shadow.
    fn needle_box(&self, m: usize, value: u16) -> Rect {
        let (a, b) = self.needle_tip(m, value);
        let pad = 6.0 * self.s + 3.0;
        let x0 = a.0.min(b.0) - pad;
        let x1 = a.0.max(b.0) + pad + 3.0 * self.s;
        let y0 = b.1.min(a.1) - pad;
        let y1 = a.1.max(b.1) + pad;
        let r = (
            x0.floor() as i32,
            y0.floor() as i32,
            (x1 - x0).ceil() as i32 + 1,
            (y1 - y0).ceil() as i32 + 1,
        );
        let face = self.meters[m].rect;
        let clipped = paint::clip((r.0 - face.0, r.1 - face.1, r.2, r.3), face.2, face.3);
        (clipped.0 + face.0, clipped.1 + face.1, clipped.2, clipped.3)
    }

    fn lamp_box(&self, at: (f32, f32)) -> Rect {
        let r = (LAMP_R + 9.0) * self.s;
        self.px((
            at.0 * 1.0 - r / self.s,
            at.1 - r / self.s,
            at.0 + r / self.s,
            at.1 + r / self.s,
        ))
    }

    fn hub_box(&self, i: usize) -> Rect {
        let (cx, cy) = HUBS[i];
        let r = HUB_R + 2.0;
        self.px((cx - r, cy - r, cx + r, cy + r))
    }

    fn counter_box(&self) -> Rect {
        self.px(COUNTER)
    }

    fn keys_box(&self) -> Rect {
        self.px((
            KEYS_X.0 - 4.0,
            KEYS_Y.0 - 6.0,
            KEYS_X.1 + 4.0,
            KEYS_Y.1 + 8.0,
        ))
    }

    fn label_box(&self) -> Rect {
        self.px((LABEL.0 + 8.0, LABEL.1 + 52.0, LABEL.2 - 8.0, LABEL.3 - 4.0))
    }

    /// The face a needle moving from `old` to `new` touches, in bands of
    /// rows: each band only as wide as the two needles (and the shadow)
    /// are there, so a moving needle redraws and uploads a thin strip,
    /// not the box around it.
    fn needle_bands(&self, m: usize, old: u16, new: u16) -> Vec<Rect> {
        let whole = paint::union(self.needle_box(m, old), self.needle_box(m, new));
        let band = (16.0 * self.s).max(8.0) as i32;
        let pad = 6.0 * self.s + 3.0 + 3.2 * self.s;
        let lines = [self.needle_tip(m, old), self.needle_tip(m, new)];
        let mut out = Vec::new();
        let mut y = whole.1;
        while y < whole.1 + whole.3 {
            let y1 = (y + band).min(whole.1 + whole.3);
            let (mut x0, mut x1) = (f32::MAX, f32::MIN);
            for (a, b) in lines {
                // Where the needle crosses the band's top and bottom.
                for yy in [y as f32 - pad, y1 as f32 + pad] {
                    let t = ((yy - a.1) / (b.1 - a.1)).clamp(0.0, 1.0);
                    let x = a.0 + (b.0 - a.0) * t;
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                }
            }
            let r = (
                (x0 - pad).floor() as i32,
                y,
                (x1 - x0 + 2.0 * pad).ceil() as i32 + 1,
                y1 - y,
            );
            let r = paint::clip((r.0 - whole.0, r.1 - whole.1, r.2, r.3), whole.2, whole.3);
            if r.2 > 0 && r.3 > 0 {
                out.push((r.0 + whole.0, r.1 + whole.1, r.2, r.3));
            }
            y = y1;
        }
        out
    }

    /// The parts that differ between `old` and `new`.
    pub fn changes(&self, old: &Look, new: &Look) -> Vec<Rect> {
        let mut out = Vec::new();
        for m in 0..2 {
            if old.needles[m] != new.needles[m] {
                out.extend(self.needle_bands(m, old.needles[m], new.needles[m]));
            }
            if old.lamps[m] != new.lamps[m] || old.wrong != new.wrong {
                out.push(self.lamp_box(LAMPS[m]));
            }
            if old.hubs[m] != new.hubs[m] {
                out.push(self.hub_box(m));
            }
        }
        if old.wrong != new.wrong {
            out.push(self.lamp_box(POWER_LAMP));
        }
        if old.counter != new.counter {
            out.push(self.counter_box());
        }
        if old.playing != new.playing {
            out.push(self.keys_box());
            out.push(self.lamp_box(PLAY_LAMP));
        }
        if old.label != new.label {
            out.push(self.label_box());
        }
        out
    }

    /// Bring the kept frame up to `look`; returns the parts that changed.
    pub fn update(&mut self, look: &Look) -> Vec<Rect> {
        let rects = match &self.frame {
            Some((old, _)) => self.changes(old, look),
            None => vec![self.size()],
        };
        let mut img = match self.frame.take() {
            Some((_, img)) => img,
            None => self.base.clone(),
        };
        for &r in &rects {
            let r = paint::clip(r, self.w, self.h);
            if r.2 <= 0 || r.3 <= 0 {
                continue;
            }
            let mut tile = Img {
                w: r.2,
                h: r.3,
                px: self.base.crop(r),
            };
            self.draw_moving(&mut tile, (r.0, r.1), look);
            img.paste(r, &tile.px);
        }
        self.frame = Some((look.clone(), img));
        rects
    }

    /// The kept frame.
    pub fn picture(&self) -> Option<&Img> {
        self.frame.as_ref().map(|(_, img)| img)
    }

    /// Draw every moving part that touches `tile`, whose top left is `at`
    /// in the scene.
    fn draw_moving(&mut self, tile: &mut Img, at: (i32, i32), look: &Look) {
        let s = self.s;
        let c = self.colours.clone();
        let t_rect = (at.0, at.1, tile.w, tile.h);
        let hit = |r: Rect| {
            r.0 < t_rect.0 + t_rect.2
                && t_rect.0 < r.0 + r.2
                && r.1 < t_rect.1 + t_rect.3
                && t_rect.1 < r.1 + r.3
        };
        let (ox, oy) = (at.0 as f32, at.1 as f32);
        // The meters: face, needle shadow and needle, then what lies over.
        for m in 0..2 {
            let face = self.meters[m].rect;
            if !hit(face) {
                continue;
            }
            let (a, b) = self.needle_tip(m, look.needles[m]);
            let meter = &self.meters[m];
            let width = (2.4 * s).max(1.2);
            // Pixels farther than this from the needle's line see neither
            // the needle nor its shadow.
            let reach = 3.2 * s * 1.2 + width * 2.2 + 2.5 * s + 2.0;
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt().max(1e-3);
            let (nx, ny) = (-dy / len, dx / len);
            for y in 0..tile.h {
                let sy = at.1 + y;
                if sy < face.1 || sy >= face.1 + face.3 {
                    continue;
                }
                for x in 0..tile.w {
                    let sx = at.0 + x;
                    if sx < face.0 || sx >= face.0 + face.2 {
                        continue;
                    }
                    let fi = ((sy - face.1) * face.2 + (sx - face.0)) as usize;
                    let lit = meter.face.px[fi];
                    let (fx, fy) = (sx as f32 + 0.5, sy as f32 + 0.5);
                    if ((fx - a.0) * nx + (fy - a.1) * ny).abs() > reach || fy > a.1 + reach {
                        let over = meter.alpha[fi];
                        tile.px[(y * tile.w + x) as usize] = if over > 0.0 {
                            mix(lit, meter.over.px[fi], over)
                        } else {
                            lit
                        };
                        continue;
                    }
                    // The needle's shadow on the face, a little right and down.
                    let off = 3.2 * s;
                    let sh = sd_taper(fx - off, fy - off * 0.6, a, b, width * 2.2, width * 1.2);
                    let mut out = mix(
                        lit,
                        mix(lit, c.bg, 0.7),
                        (0.5 - sh / (2.5 * s)).clamp(0.0, 1.0) * 0.32,
                    );
                    let d = sd_taper(fx, fy, a, b, width * 1.35, width * 0.75);
                    let needle = mix(0x16110c, c.bg, 0.15);
                    out = mix(out, needle, (0.5 - d).clamp(0.0, 1.0));
                    // The tip is red, like the meters of the time.
                    let tipd = sd_segment(
                        fx,
                        fy,
                        b,
                        (a.0 + (b.0 - a.0) * 0.86, a.1 + (b.1 - a.1) * 0.86),
                        width * 0.9,
                    );
                    out = mix(out, 0x9c2a1c, (0.5 - tipd).clamp(0.0, 1.0));
                    let over = meter.alpha[fi];
                    if over > 0.0 {
                        out = mix(out, meter.over.px[fi], over);
                    }
                    tile.px[(y * tile.w + x) as usize] = out;
                }
            }
        }
        // Lamps: PEAK (red, or the warning colour), POWER and PLAY.
        let lamp = |tile: &mut Img, at_u: (f32, f32), glow: f32, colour: u32| {
            let (cx, cy) = (at_u.0 * s - ox, at_u.1 * s - oy);
            let r = LAMP_R * s;
            let off = mix(c.metal, mix(colour, 0x000000, 0.72), 0.85);
            tile.shape(
                (cx - r, cy - r, cx + r, cy + r),
                |x, y| sd_circle(x, y, cx, cy, r),
                |x, y| {
                    let d = ((x - cx + r * 0.3).powi(2) + (y - cy + r * 0.3).powi(2)).sqrt() / r;
                    let hot = mix(colour, 0xffffff, (0.6 - d).max(0.0) * 0.9);
                    mix(off, hot, glow)
                },
                1.0,
            );
            if glow > 0.02 {
                tile.glow(
                    (cx - r, cy - r, cx + r, cy + r),
                    |x, y| sd_circle(x, y, cx, cy, r),
                    colour,
                    0.35 * glow,
                    8.0 * s,
                );
            }
        };
        for m in 0..2 {
            if hit(self.lamp_box(LAMPS[m])) {
                let (glow, colour) = if look.wrong {
                    (1.0, c.warning)
                } else {
                    (f32::from(look.lamps[m]) / 32.0, 0xff3b22)
                };
                lamp(tile, LAMPS[m], glow, colour);
            }
        }
        if hit(self.lamp_box(POWER_LAMP)) {
            let colour = if look.wrong { c.warning } else { c.lamp };
            lamp(tile, POWER_LAMP, 0.85, colour);
        }
        if hit(self.lamp_box(PLAY_LAMP)) {
            lamp(
                tile,
                PLAY_LAMP,
                if look.playing { 1.0 } else { 0.0 },
                0x52e07a,
            );
        }
        // The hubs: white plastic rings with six teeth, turning.
        for i in 0..2 {
            if !hit(self.hub_box(i)) {
                continue;
            }
            let (cx, cy) = (HUBS[i].0 * s - ox, HUBS[i].1 * s - oy);
            let r = HUB_R * s;
            let turn = f32::from(look.hubs[i]) / 2048.0 * 2.0 * PI;
            let white = mix(c.fg, 0xf4f1ea, 0.5);
            let shade = mix(white, 0x555048, 0.45);
            tile.shape(
                (cx - r, cy - r, cx + r, cy + r),
                |x, y| {
                    let d = sd_circle(x, y, cx, cy, r);
                    let hole = sd_circle(x, y, cx, cy, r * 0.62);
                    d.max(-hole)
                },
                |x, y| {
                    // Light from the upper left.
                    let k = ((x - cx) * -0.7 + (y - cy) * -0.7) / r;
                    mix(shade, white, 0.55 + 0.45 * k)
                },
                1.0,
            );
            // Six teeth pointing in, and a white mark that shows the turn.
            for k in 0..6 {
                let ang = turn + k as f32 * PI / 3.0;
                let (dx, dy) = (ang.cos(), ang.sin());
                let a = (cx + dx * r * 0.64, cy + dy * r * 0.64);
                let b = (cx + dx * r * 0.40, cy + dy * r * 0.40);
                let wt = (3.8 * s).max(1.5);
                tile.shape(
                    (
                        a.0.min(b.0) - wt,
                        a.1.min(b.1) - wt,
                        a.0.max(b.0) + wt,
                        a.1.max(b.1) + wt,
                    ),
                    |x, y| sd_segment(x, y, a, b, wt),
                    |_, _| white,
                    1.0,
                );
            }
            let ang = turn + PI / 6.0;
            let m = (cx + ang.cos() * r * 0.81, cy + ang.sin() * r * 0.81);
            tile.shape(
                (m.0 - 4.0 * s, m.1 - 4.0 * s, m.0 + 4.0 * s, m.1 + 4.0 * s),
                |x, y| sd_circle(x, y, m.0, m.1, 2.3 * s),
                |_, _| mix(c.accent, 0x000000, 0.2),
                0.9,
            );
        }
        // The counter: three wheels, the right one rolling.
        if hit(self.counter_box()) {
            let r = self.counter_box();
            let cell_w = r.2 as f32 / 3.0;
            let raw = look.counter as f32 / 32.0;
            // The units wheel clicks on: it rests on a figure and rolls to
            // the next in the last third of each count.
            let value = raw.floor() + smooth((raw.fract() - 0.66) / 0.34);
            let units = value.rem_euclid(10.0);
            // A wheel turns on only while the one below goes from 9 to 0.
            let tens_whole = (value / 10.0).floor();
            let carry1 = (units - 9.0).clamp(0.0, 1.0);
            let carry2 = if tens_whole.rem_euclid(10.0) == 9.0 {
                carry1
            } else {
                0.0
            };
            let wheels = [
                (value / 100.0).floor().rem_euclid(10.0) + carry2,
                tens_whole.rem_euclid(10.0) + carry1,
                units,
            ];
            let dh = self.digits.h as f32 / 11.0;
            for (k, wv) in wheels.iter().enumerate() {
                let x0 = r.0 + (cell_w * k as f32).round() as i32 + 3;
                let x1 = r.0 + (cell_w * (k + 1) as f32).round() as i32 - 3;
                let y0 = r.1 + 4;
                let y1 = r.1 + r.3 - 4;
                let offset = wv.rem_euclid(10.0) * dh;
                for sy in y0..y1 {
                    let ty = sy - at.1;
                    if ty < 0 || ty >= tile.h {
                        continue;
                    }
                    let v = (sy - y0) as f32 + offset - ((y1 - y0) as f32 - dh) / 2.0;
                    let dy = v.rem_euclid(self.digits.h as f32 - dh).max(0.0) as i32;
                    // Darker towards the wheel's top and bottom edges.
                    let e = ((sy - y0) as f32 / (y1 - y0).max(1) as f32 - 0.5).abs() * 2.0;
                    let k = 1.0 - e.powi(3) * 0.75;
                    for sx in x0..x1 {
                        let tx = sx - at.0;
                        if tx < 0 || tx >= tile.w {
                            continue;
                        }
                        let dx = ((sx - x0) as f32 / (x1 - x0).max(1) as f32
                            * (self.digits.w - 1) as f32) as i32;
                        let p = self.digits.get(dx, dy);
                        tile.px[(ty * tile.w + tx) as usize] = paint::scale(p, k);
                    }
                }
            }
        }
        // The transport keys; PLAY is down while music plays.
        if hit(self.keys_box()) {
            draw_keys(tile, s, &c, (ox, oy), look.playing);
        }
        // The cassette label's tune line, handwritten in the theme font.
        if hit(self.label_box()) && !look.label.is_empty() {
            let base = (LABEL.1 + 84.0) * s - oy;
            let left = (LABEL.0 + 22.0) * s - ox;
            let room = ((LABEL.2 - LABEL.0 - 44.0) * s) as i32;
            let mut measure = |t: &str| i32::from(self.hand_font.width(t));
            let text = super::quotes::wrap(&look.label, room, &mut measure)
                .into_iter()
                .next()
                .unwrap_or_default();
            let ink = 0x2b3a8c;
            let px = &mut tile.px;
            self.hand_font
                .blend_into(px, tile.w, left, base.round() as i32, &text, ink, 0.85, 0.0);
        }
    }
}

/// The still rack: both units, the scales, the cassette, the engraving.
fn draw_rack(img: &mut Img, s: f32, c: &Colours, small: &mut TextRenderer, big: &mut TextRenderer) {
    let u = |r: (f32, f32, f32, f32)| (r.0 * s, r.1 * s, r.2 * s, r.3 * s);
    // The units: brushed metal with rack ears and a chamfered edge.
    for unit in [RECEIVER, DECK] {
        let r = u(unit);
        let metal = c.metal;
        img.glow(
            r,
            |x, y| sd_rrect(x, y, r, 10.0 * s),
            0x000000,
            0.6,
            14.0 * s,
        );
        img.shape(
            r,
            |x, y| sd_rrect(x, y, r, 8.0 * s),
            |x, y| {
                // Fine horizontal brushing, and a soft top light.
                let row = (y / s.max(0.5)) as u32;
                let streak =
                    paint::hash01(row.wrapping_mul(2654435761) ^ (x / (40.0 * s)) as u32) - 0.5;
                let k = 1.0 + streak * 0.05 - ((y - r.1) / (r.3 - r.1)) * 0.12;
                paint::scale(metal, k)
            },
            1.0,
        );
        // Highlight on the top edge, shade on the bottom.
        img.shape(
            (r.0, r.1, r.2, r.1 + 3.0 * s),
            |x, y| {
                sd_rrect(
                    x,
                    y,
                    (r.0 + 6.0 * s, r.1 + 1.0 * s, r.2 - 6.0 * s, r.1 + 2.4 * s),
                    1.0,
                )
            },
            |_, _| mix(metal, 0xffffff, 0.25),
            0.8,
        );
        img.shape(
            (r.0, r.3 - 4.0 * s, r.2, r.3),
            |x, y| {
                sd_rrect(
                    x,
                    y,
                    (r.0 + 6.0 * s, r.3 - 3.0 * s, r.2 - 6.0 * s, r.3 - 1.0 * s),
                    1.0,
                )
            },
            |_, _| mix(metal, 0x000000, 0.5),
            0.8,
        );
        // Rack ears with two screws each.
        for ex in [r.0 + 14.0 * s, r.2 - 14.0 * s] {
            for ey in [r.1 + 26.0 * s, r.3 - 26.0 * s] {
                screw(img, (ex, ey), 6.5 * s, c);
            }
        }
    }
    // ---- the amplifier ----
    for m in METERS.iter() {
        let r = u(*m);
        // The bezel: a dark frame around the lit face.
        img.shape(
            r,
            |x, y| sd_rrect(x, y, r, 9.0 * s),
            |_, _| mix(c.metal, 0x000000, 0.72),
            1.0,
        );
        img.shape(
            r,
            |x, y| {
                let d = sd_rrect(x, y, r, 9.0 * s);
                (d.abs() - 1.0 * s).max(-1.0)
            },
            |_, _| mix(c.metal, 0xffffff, 0.12),
            0.7,
        );
    }
    // Engraving under the meters.
    let ink = c.ink;
    let base = 352.0 * s;
    small.blend_into(
        &mut img.px,
        img.w,
        (POWER_LAMP.0 + 16.0) * s,
        (base + 0.0) as i32,
        "POWER",
        ink,
        0.9,
        2.0 * s,
    );
    for at in LAMPS.iter() {
        let w = small.spaced_width("PEAK", 2.0 * s);
        small.blend_into(
            &mut img.px,
            img.w,
            (at.0 - 16.0) * s - w,
            base as i32,
            "PEAK",
            ink,
            0.9,
            2.0 * s,
        );
    }
    let brand = "NIRUX";
    big.blend_into(
        &mut img.px,
        img.w,
        214.0 * s,
        (370.0 * s) as i32,
        brand,
        mix(ink, c.fg, 0.4),
        1.0,
        9.0 * s,
    );
    let model = "STEREO AMPLIFIER  HF-77";
    small.blend_into(
        &mut img.px,
        img.w,
        216.0 * s,
        (394.0 * s) as i32,
        model,
        mix(ink, c.metal, 0.3),
        0.9,
        2.2 * s,
    );
    // Two knobs, between the meters' engraving.
    for kx in [600.0, 690.0] {
        knob(img, (kx * s, 360.0 * s), 15.0 * s, c);
    }
    for (kx, label) in [(600.0, "BALANCE"), (690.0, "VOLUME")] {
        let w = small.spaced_width(label, 1.0 * s);
        small.blend_into(
            &mut img.px,
            img.w,
            kx * s - w / 2.0,
            (394.0 * s) as i32,
            label,
            mix(ink, c.metal, 0.3),
            0.9,
            1.0 * s,
        );
    }
    // ---- the cassette deck ----
    let win = u(WINDOW);
    img.shape(
        win,
        |x, y| sd_rrect(x, y, win, 10.0 * s),
        |_, _| mix(c.metal, 0x000000, 0.8),
        1.0,
    );
    // The cassette: shell, screws, label, the reel window and the tape.
    let shell = u(SHELL);
    let shell_c = mix(0x1d1b19, c.border, 0.25);
    img.shape(
        shell,
        |x, y| sd_rrect(x, y, shell, 12.0 * s),
        |x, y| {
            paint::scale(
                shell_c,
                1.0 + ((x - shell.0) / (shell.2 - shell.0) - 0.5) * -0.12
                    + ((y - shell.1) / (shell.3 - shell.1)) * -0.1,
            )
        },
        1.0,
    );
    // The lower trapezoid where the heads go in.
    let trap = (130.0 * s, 700.0 * s, 506.0 * s, 738.0 * s);
    img.shape(
        trap,
        |x, y| {
            let inset = ((y - trap.1) / (trap.3 - trap.1)).clamp(0.0, 1.0) * 26.0 * s;
            let d = sd_rrect(x, y, (trap.0, trap.1, trap.2, trap.3 + 6.0 * s), 3.0 * s);
            let side = (trap.0 + inset - x).max(x - (trap.2 - inset));
            d.max(side)
        },
        |_, _| paint::scale(shell_c, 0.82),
        1.0,
    );
    for hx in [196.0, 254.0, 382.0, 440.0] {
        let hole = (hx * s - 7.0 * s, 714.0 * s, hx * s + 7.0 * s, 730.0 * s);
        img.shape(
            hole,
            |x, y| sd_rrect(x, y, hole, 2.0 * s),
            |_, _| 0x050505,
            1.0,
        );
    }
    for (sx, sy) in [
        (112.0, 496.0),
        (524.0, 496.0),
        (112.0, 722.0),
        (524.0, 722.0),
        (318.0, 724.0),
    ] {
        screw(img, (sx * s, sy * s), 4.5 * s, c);
    }
    // The label: paper with a coloured band and the title.
    let label = u(LABEL);
    let paper = mix(0xefe6d2, c.fg, 0.2);
    img.shape(
        label,
        |x, y| sd_rrect(x, y, label, 4.0 * s),
        |_, _| paper,
        1.0,
    );
    let band = (label.0, label.1 + 8.0 * s, label.2, label.1 + 40.0 * s);
    img.shape(
        band,
        |x, y| sd_rrect(x, y, band, 0.5),
        |_, _| mix(c.accent, 0x000000, 0.08),
        1.0,
    );
    small.blend_into(
        &mut img.px,
        img.w,
        label.0 + 14.0 * s,
        (label.1 + 30.0 * s) as i32,
        "NIRUX",
        0x101010,
        0.95,
        4.0 * s,
    );
    let tag = "C-60  CHROME";
    let tw = small.spaced_width(tag, 2.0 * s);
    small.blend_into(
        &mut img.px,
        img.w,
        label.2 - 14.0 * s - tw,
        (label.1 + 30.0 * s) as i32,
        tag,
        0x101010,
        0.9,
        2.0 * s,
    );
    for k in 0..2 {
        let y = label.1 + (66.0 + 22.0 * k as f32) * s;
        img.shape(
            (label.0 + 18.0 * s, y - s, label.2 - 18.0 * s, y + s),
            |x, yy| {
                sd_segment(
                    x,
                    yy,
                    (label.0 + 18.0 * s, y),
                    (label.2 - 18.0 * s, y),
                    0.8 * s,
                )
            },
            |_, _| mix(paper, 0x6a6a90, 0.45),
            0.8,
        );
    }
    let side = "A";
    small.blend_into(
        &mut img.px,
        img.w,
        label.0 + 4.0 * s,
        (label.3 - 8.0 * s) as i32,
        side,
        0x303030,
        0.8,
        0.0,
    );
    // The reel window: dark tinted plastic over the tape packs.
    let tw_r = u(TAPE_WINDOW);
    img.shape(
        tw_r,
        |x, y| sd_rrect(x, y, tw_r, 6.0 * s),
        |_, _| 0x0c0b0a,
        1.0,
    );
    let rack = Rack::new(0);
    let (pl, pr) = rack.packs();
    let tape = 0x3b2a1d;
    for (i, r) in [pl, pr].iter().enumerate() {
        let (cx, cy) = (HUBS[i].0 * s, HUBS[i].1 * s);
        let rr = r * s;
        img.shape(
            (tw_r.0, tw_r.1, tw_r.2, tw_r.3),
            |x, y| sd_circle(x, y, cx, cy, rr).max(sd_rrect(x, y, tw_r, 6.0 * s)),
            |x, y| {
                // Fine rings in the wound tape.
                let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() / s;
                paint::scale(
                    tape,
                    0.9 + 0.12 * (d * 1.7).sin() * 0.5
                        + 0.1 * ((d - HUB_R) / (*r - HUB_R)).clamp(0.0, 1.0),
                )
            },
            1.0,
        );
    }
    // The window's glare.
    img.shape(
        tw_r,
        |x, y| sd_rrect(x, y, tw_r, 6.0 * s).max(-((y - tw_r.1) - (x - tw_r.0) * 0.35 - 10.0 * s)),
        |_, _| 0xffffff,
        0.05,
    );
    // The smoked door over the cassette.
    img.shape(
        win,
        |x, y| {
            let d = sd_rrect(x, y, win, 10.0 * s);
            (d.abs() - 3.0 * s).max(-1.0)
        },
        |_, _| mix(c.metal, 0x000000, 0.4),
        1.0,
    );
    img.shape(
        win,
        |x, y| {
            sd_rrect(x, y, win, 10.0 * s)
                .max((y - win.1) - (x - win.0) * 0.55 - 26.0 * s)
                .max(-((y - win.1) - (x - win.0) * 0.55 - 10.0 * s))
        },
        |_, _| 0xffffff,
        0.022,
    );
    // The counter's housing and its label.
    let cr = u(COUNTER);
    let housing = (
        cr.0 - 5.0 * s,
        cr.1 - 5.0 * s,
        cr.2 + 5.0 * s,
        cr.3 + 5.0 * s,
    );
    img.shape(
        housing,
        |x, y| sd_rrect(x, y, housing, 4.0 * s),
        |_, _| mix(c.metal, 0x000000, 0.7),
        1.0,
    );
    small.blend_into(
        &mut img.px,
        img.w,
        cr.2 + 14.0 * s,
        (cr.1 + 20.0 * s) as i32,
        "TAPE",
        ink,
        0.9,
        2.0 * s,
    );
    small.blend_into(
        &mut img.px,
        img.w,
        cr.2 + 14.0 * s,
        (cr.1 + 40.0 * s) as i32,
        "COUNTER",
        mix(ink, c.metal, 0.3),
        0.9,
        2.0 * s,
    );
    small.blend_into(
        &mut img.px,
        img.w,
        (PLAY_LAMP.0 - 74.0) * s,
        ((PLAY_LAMP.1 + 5.0) * s) as i32,
        "PLAY",
        ink,
        0.9,
        2.0 * s,
    );
    let deck = "STEREO CASSETTE DECK  CD-3";
    small.blend_into(
        &mut img.px,
        img.w,
        622.0 * s,
        (590.0 * s) as i32,
        deck,
        mix(ink, c.metal, 0.3),
        0.9,
        2.0 * s,
    );
    let nr = "NIRUX";
    big.blend_into(
        &mut img.px,
        img.w,
        622.0 * s,
        (636.0 * s) as i32,
        nr,
        mix(ink, c.fg, 0.4),
        1.0,
        9.0 * s,
    );
    // The keys in their rest position (redrawn with the state).
    draw_keys(img, s, c, (0.0, 0.0), false);
}

/// A slotted screw head.
fn screw(img: &mut Img, at: (f32, f32), r: f32, c: &Colours) {
    let (cx, cy) = at;
    let head = mix(c.metal, 0xffffff, 0.18);
    img.shape(
        (cx - r, cy - r, cx + r, cy + r),
        |x, y| sd_circle(x, y, cx, cy, r),
        |x, y| paint::scale(head, 1.0 + ((x - cx) + (y - cy)) / r * -0.18),
        1.0,
    );
    let a = (cx - r * 0.65, cy + r * 0.25);
    let b = (cx + r * 0.65, cy - r * 0.25);
    img.shape(
        (cx - r, cy - r, cx + r, cy + r),
        |x, y| sd_segment(x, y, a, b, (r * 0.28).max(0.8)),
        |_, _| mix(c.metal, 0x000000, 0.65),
        1.0,
    );
}

/// A knurled knob with a pointer.
fn knob(img: &mut Img, at: (f32, f32), r: f32, c: &Colours) {
    let (cx, cy) = at;
    let skirt = mix(c.metal, 0x000000, 0.45);
    img.shape(
        (cx - r * 1.3, cy - r * 1.3, cx + r * 1.3, cy + r * 1.3),
        |x, y| sd_circle(x, y, cx, cy, r * 1.25),
        |_, _| skirt,
        1.0,
    );
    let cap = mix(c.metal, 0xffffff, 0.22);
    img.shape(
        (cx - r, cy - r, cx + r, cy + r),
        |x, y| sd_circle(x, y, cx, cy, r),
        |x, y| {
            let ang = (y - cy).atan2(x - cx);
            let knurl = (ang * 28.0).sin() * 0.04;
            paint::scale(cap, 1.0 + knurl - ((x - cx) + (y - cy)) / r * 0.15)
        },
        1.0,
    );
    let a = (cx, cy - r * 0.2);
    let b = (cx + r * 0.55, cy - r * 0.75);
    img.shape(
        (cx - r, cy - r, cx + r, cy + r),
        |x, y| sd_segment(x, y, a, b, (r * 0.14).max(1.0)),
        |_, _| mix(c.ink, 0xffffff, 0.3),
        1.0,
    );
}

/// The six transport keys: rewind, play, fast forward, stop, pause, record.
fn draw_keys(img: &mut Img, s: f32, c: &Colours, offset: (f32, f32), playing: bool) {
    let (ox, oy) = offset;
    let gap = 6.0 * s;
    let total = (KEYS_X.1 - KEYS_X.0) * s;
    let kw = (total - gap * (KEY_COUNT - 1) as f32) / KEY_COUNT as f32;
    // The slot the keys sit in.
    let slot = (
        KEYS_X.0 * s - 4.0 * s - ox,
        KEYS_Y.0 * s - 6.0 * s - oy,
        KEYS_X.1 * s + 4.0 * s - ox,
        KEYS_Y.1 * s + 8.0 * s - oy,
    );
    img.shape(
        slot,
        |x, y| sd_rrect(x, y, slot, 4.0 * s),
        |_, _| mix(c.metal, 0x000000, 0.75),
        1.0,
    );
    for k in 0..KEY_COUNT {
        let down = playing && k == PLAY_KEY;
        let x0 = KEYS_X.0 * s + k as f32 * (kw + gap) - ox;
        let drop = if down { 5.0 * s } else { 0.0 };
        let r = (
            x0,
            KEYS_Y.0 * s + drop - oy,
            x0 + kw,
            KEYS_Y.1 * s + drop * 0.4 - oy,
        );
        let top = if down {
            mix(c.metal, 0xffffff, 0.12)
        } else {
            mix(c.metal, 0xffffff, 0.26)
        };
        img.shape(
            r,
            |x, y| sd_rrect(x, y, r, 3.0 * s),
            |_, y| paint::scale(top, 1.0 - (y - r.1) / (r.3 - r.1) * 0.25),
            1.0,
        );
        // The key's symbol.
        let (cx, cy) = ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0 - 2.0 * s);
        let sym = if k == 5 {
            0xb2342a
        } else {
            mix(top, 0x000000, 0.72)
        };
        let z = 11.0 * s;
        let tri = |img: &mut Img, cx: f32, dir: f32| {
            img.shape(
                (cx - z, cy - z, cx + z, cy + z),
                |x, y| {
                    let px = (x - cx) * dir;
                    let e1 = -px - z * 0.6;
                    let e2 = px * 0.5 + (y - cy).abs() - z * 0.45;
                    e1.max(e2) * 0.9
                },
                |_, _| sym,
                1.0,
            );
        };
        match k {
            0 => {
                tri(img, cx - z * 0.45, -1.0);
                tri(img, cx + z * 0.45, -1.0);
            }
            1 => tri(img, cx, 1.0),
            2 => {
                tri(img, cx - z * 0.45, 1.0);
                tri(img, cx + z * 0.45, 1.0);
            }
            3 => {
                let q = (cx - z * 0.55, cy - z * 0.55, cx + z * 0.55, cy + z * 0.55);
                img.shape(q, |x, y| sd_rrect(x, y, q, 0.6 * s), |_, _| sym, 1.0);
            }
            4 => {
                for dx in [-z * 0.32, z * 0.32] {
                    let q = (
                        cx + dx - z * 0.14,
                        cy - z * 0.55,
                        cx + dx + z * 0.14,
                        cy + z * 0.55,
                    );
                    img.shape(q, |x, y| sd_rrect(x, y, q, 0.4 * s), |_, _| sym, 1.0);
                }
            }
            _ => {
                img.shape(
                    (cx - z, cy - z, cx + z, cy + z),
                    |x, y| sd_circle(x, y, cx, cy, z * 0.5),
                    |_, _| sym,
                    1.0,
                );
            }
        }
    }
}

/// One meter: its lit face with the printed scale, and what lies in front.
fn meter(base: &Img, s: f32, c: &Colours, i: usize, font: &mut TextRenderer) -> Meter {
    let m = METERS[i];
    let face_u = (m.0 + BEZEL, m.1 + BEZEL, m.2 - BEZEL, m.3 - BEZEL);
    let x0 = (face_u.0 * s).floor() as i32;
    let y0 = (face_u.1 * s).floor() as i32;
    let rect = (
        x0,
        y0,
        (face_u.2 * s).ceil() as i32 - x0,
        (face_u.3 * s).ceil() as i32 - y0,
    );
    let (fw, fh) = (rect.2, rect.3);
    let cx = (face_u.0 + face_u.2) / 2.0 * s - x0 as f32;
    let pivot_local = (cx, (face_u.3 + PIVOT_DROP) * s - y0 as f32);
    let mut face = Img::new(fw, fh, 0);
    // The backlight: brightest low in the middle, falling off to the sides.
    for y in 0..fh {
        for x in 0..fw {
            let dx = (x as f32 - cx) / (fw as f32 * 0.62);
            let dy = (y as f32 - fh as f32 * 0.78) / (fh as f32 * 0.95);
            let k = (1.0 - (dx * dx + dy * dy)).clamp(0.0, 1.0);
            let lit = mix(
                mix(c.lamp, c.bg, 0.42),
                mix(c.lamp, 0xffffff, 0.12),
                smooth(k),
            );
            face.px[(y * fw + x) as usize] = lit;
        }
    }
    // The scale: an arc with ticks, the red zone over 0 VU, figures.
    let print = 0x1c1510;
    let red = mix(0xc8321f, c.warning, 0.2);
    let (px, py) = pivot_local;
    let arc_r = (NEEDLE_LEN - 46.0) * s;
    let at = |frac: f32, r: f32| {
        let ang = (-SWING + 2.0 * SWING * frac).to_radians();
        (px + ang.sin() * r, py - ang.cos() * r)
    };
    let zero = levels::scale_at(0.0);
    // Arc: thin black line from -20 to 0, thick red from 0 to +3.
    let steps = 220;
    for k in 0..steps {
        let f0 =
            levels::scale_at(-20.0) + (1.0 - levels::scale_at(-20.0)) * k as f32 / steps as f32;
        let f1 = levels::scale_at(-20.0)
            + (1.0 - levels::scale_at(-20.0)) * (k + 1) as f32 / steps as f32;
        let (red_zone, w, r) = if f0 >= zero - 1e-4 {
            (true, 5.0 * s, arc_r + 3.0 * s)
        } else {
            (false, 1.6 * s, arc_r)
        };
        let (a, b) = (at(f0, r), at(f1, r));
        face.shape(
            (
                a.0.min(b.0) - w,
                a.1.min(b.1) - w,
                a.0.max(b.0) + w,
                a.1.max(b.1) + w,
            ),
            |x, y| sd_segment(x, y, a, b, w),
            |_, _| if red_zone { red } else { print },
            1.0,
        );
    }
    let marks: [(f32, &str); 11] = [
        (-20.0, "20"),
        (-10.0, "10"),
        (-7.0, "7"),
        (-5.0, "5"),
        (-3.0, "3"),
        (-2.0, "2"),
        (-1.0, "1"),
        (0.0, "0"),
        (1.0, "1"),
        (2.0, "2"),
        (3.0, "3"),
    ];
    let mut figures = font.at_size((17.0 * s).max(7.0));
    for (vu, text) in marks {
        let f = levels::scale_at(vu);
        let colour = if vu > 0.0 { red } else { print };
        let (a, b) = (at(f, arc_r - 2.0 * s), at(f, arc_r + 14.0 * s));
        let w = if vu == 0.0 { 2.6 * s } else { 1.8 * s };
        face.shape(
            (
                a.0.min(b.0) - w,
                a.1.min(b.1) - w,
                a.0.max(b.0) + w,
                a.1.max(b.1) + w,
            ),
            |x, y| sd_segment(x, y, a, b, w),
            |_, _| colour,
            1.0,
        );
        let (tx, ty) = at(f, arc_r + 32.0 * s);
        let sign = if vu > 0.0 {
            "+"
        } else if vu < 0.0 {
            "-"
        } else {
            ""
        };
        let shown = format!("{sign}{text}");
        let tw2 = f32::from(figures.width(&shown));
        figures.blend_into(
            &mut face.px,
            fw,
            tx - tw2 / 2.0,
            (ty + 6.0 * s) as i32,
            &shown,
            colour,
            0.92,
            0.0,
        );
    }
    // Minor ticks between -20 and -10.
    for vu in [-15.0f32, -12.0] {
        let f = levels::scale_at(vu);
        let (a, b) = (at(f, arc_r - 1.0 * s), at(f, arc_r + 8.0 * s));
        face.shape(
            (
                a.0.min(b.0) - 2.0,
                a.1.min(b.1) - 2.0,
                a.0.max(b.0) + 2.0,
                a.1.max(b.1) + 2.0,
            ),
            |x, y| sd_segment(x, y, a, b, 1.2 * s),
            |_, _| print,
            1.0,
        );
    }
    // The percentage arc inside, and "VU".
    let pr = arc_r - 26.0 * s;
    for k in 0..=10 {
        let f = k as f32 / 10.0 * levels::scale_at(0.0) + 0.0;
        let f = f.max(levels::scale_at(-20.0));
        let (a, b) = (at(f, pr), at(f, pr + 6.0 * s));
        face.shape(
            (
                a.0.min(b.0) - 2.0,
                a.1.min(b.1) - 2.0,
                a.0.max(b.0) + 2.0,
                a.1.max(b.1) + 2.0,
            ),
            |x, y| sd_segment(x, y, a, b, 1.0 * s),
            |_, _| mix(print, c.lamp, 0.35),
            1.0,
        );
    }
    let mut vu_font = font.at_size((40.0 * s).max(9.0));
    let vw = vu_font.spaced_width("VU", 3.0 * s);
    vu_font.blend_into(
        &mut face.px,
        fw,
        px - vw / 2.0,
        (fh as f32 * 0.74) as i32,
        "VU",
        print,
        0.9,
        3.0 * s,
    );
    let name = if i == 0 { "LEFT" } else { "RIGHT" };
    let mut small = font.at_size((13.0 * s).max(6.0));
    let nw = small.spaced_width(name, 3.0 * s);
    small.blend_into(
        &mut face.px,
        fw,
        px - nw / 2.0,
        (fh as f32 * 0.86) as i32,
        name,
        mix(print, c.lamp, 0.25),
        0.9,
        3.0 * s,
    );
    // In front: the pivot's cover and the glass's glare, and the rounded
    // corners show the bezel.
    let mut over = Img::new(fw, fh, 0);
    let mut alpha = vec![0.0f32; (fw * fh) as usize];
    let cover = mix(c.metal, 0x000000, 0.6);
    let corner = 6.0 * s;
    for y in 0..fh {
        for x in 0..fw {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let i = (y * fw + x) as usize;
            // The cover: a dark half disc rising from the bottom edge.
            let d = sd_circle(fx, fy, px, fh as f32 + 26.0 * s, 70.0 * s);
            let a_cover = (0.5 - d).clamp(0.0, 1.0);
            // Glare: a soft diagonal band.
            let g = ((fx * 0.5 - fy) / (fh as f32) + 0.35).abs();
            let a_glare = (1.0 - g / 0.12).clamp(0.0, 1.0) * 0.08;
            // The corners: the bezel's pixels from the base.
            let dc = sd_rrect(fx, fy, (0.0, 0.0, fw as f32, fh as f32), corner);
            let a_corner = (0.5 + dc).clamp(0.0, 1.0);
            let bezel = base.get(rect.0 + x, rect.1 + y);
            let mut col = 0xffffff;
            let mut a = a_glare;
            if a_cover > 0.0 {
                col = mix(
                    col,
                    cover,
                    if a > 0.0 {
                        a_cover / (a_cover + a)
                    } else {
                        1.0
                    },
                );
                a = a + a_cover * (1.0 - a);
            }
            if a_corner > 0.0 {
                col = mix(col, bezel, a_corner);
                a = a + a_corner * (1.0 - a);
            }
            over.px[i] = col;
            alpha[i] = a.min(1.0);
        }
    }
    Meter {
        rect,
        pivot: (pivot_local.0 + x0 as f32, pivot_local.1 + y0 as f32),
        face,
        over,
        alpha,
    }
}

/// The counter wheels' strip: the digits 0 to 9 and 0 again, stacked.
fn digit_strip(s: f32, c: &Colours, font: &mut TextRenderer) -> Img {
    let cw = (34.0 * s).ceil().max(6.0) as i32;
    let ch = (42.0 * s).ceil().max(8.0) as i32;
    let mut img = Img::new(cw, ch * 11, 0);
    let wheel = mix(0x101010, c.metal, 0.3);
    let figure = mix(0xf2efe6, c.fg, 0.3);
    for k in 0..11 {
        let r = (0, k * ch, cw, ch);
        img.fill(r, |_, _| wheel);
        let t = format!("{}", k % 10);
        let w = f32::from(font.width(&t));
        font.blend_into(
            &mut img.px,
            cw,
            (cw as f32 - w) / 2.0,
            k * ch + (ch as f32 * 0.78) as i32,
            &t,
            figure,
            1.0,
            0.0,
        );
    }
    img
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
        let pal = super::super::palette::Palette::default();
        Colours::new(&pal, 0xd7b36a)
    }

    fn playing(rms: f32) -> Facts {
        Facts {
            sample: Sample {
                rms: [rms, rms * 0.8],
                peak: [rms * 2.0, rms],
                stereo: true,
                caught_up: true,
            },
            playing: true,
            ..Facts::default()
        }
    }

    #[test]
    fn silence_rests_and_stops() {
        let mut rack = Rack::new(1);
        let (look, moving) = rack.step(&Facts::default(), "", 0.016);
        assert!(!moving);
        assert_eq!(look.needles, [0, 0]);
        assert!(!look.playing);
        let (again, moving) = rack.step(&Facts::default(), "", 0.016);
        assert!(!moving);
        assert_eq!(look, again);
    }

    #[test]
    fn music_moves_needles_and_reels() {
        let mut rack = Rack::new(1);
        let (first, _) = rack.step(&playing(0.2), "", 0.016);
        let mut look = first.clone();
        for _ in 0..30 {
            look = rack.step(&playing(0.2), "", 0.016).0;
        }
        assert!(look.needles[0] > look.needles[1], "left louder");
        assert!(look.playing);
        assert_ne!(look.hubs, first.hubs);
        // The emptier take-up reel turns faster.
        let d = |a: u16, b: u16| (i32::from(b) - i32::from(a)).rem_euclid(2048);
        assert!(d(first.hubs[1], look.hubs[1]) > d(first.hubs[0], look.hubs[0]));
        // Music stops: the transport stops, the needles fall and rest.
        let mut moving = true;
        let mut n = 0;
        while moving && n < 200 {
            (look, moving) = rack.step(&Facts::default(), "", 0.016);
            n += 1;
        }
        assert!(!moving && n < 100, "{n}");
        assert_eq!(look.needles, [0, 0]);
        assert!(!look.playing);
    }

    #[test]
    fn reduced_motion_keeps_still() {
        let mut rack = Rack::new(1);
        let f = Facts {
            reduced: true,
            ..playing(0.3)
        };
        let (look, moving) = rack.step(&f, "", 0.016);
        assert!(!moving);
        assert_eq!(look.needles, [0, 0]);
    }

    #[test]
    fn a_resting_rack_draws_nothing_and_a_needle_little() {
        let Some(font) = font() else {
            return;
        };
        let mut scene = Scene::new(0.6, colours(), &font);
        let mut rack = Rack::new(3);
        let (a, _) = rack.step(&Facts::default(), "", 0.016);
        assert_eq!(scene.update(&a), vec![scene.size()]);
        assert!(scene.update(&a).is_empty());
        let mut b = a.clone();
        b.needles[0] = 2000;
        let rects = scene.update(&b);
        assert!(!rects.is_empty());
        let area: i32 = rects.iter().map(|r| r.2 * r.3).sum();
        assert!(area < scene.w * scene.h / 8, "{rects:?}");
        // A small move redraws a thin strip, and the picture is the same
        // as one drawn whole.
        let mut c = b.clone();
        c.needles[0] = 2100;
        let rects = scene.update(&c);
        let area: i32 = rects.iter().map(|r| r.2 * r.3).sum();
        let face = scene.meters[0].rect;
        assert!(area < face.2 * face.3 / 3, "{area} of {}", face.2 * face.3);
        let mut whole = Scene::new(0.6, colours(), &font);
        whole.update(&c);
        assert_eq!(scene.picture(), whole.picture());
        scene.update(&b);
        // The needle darkens the face where it lies.
        let (pivot, tip) = scene.needle_tip(0, 2000);
        let mid = (
            pivot.0 + (tip.0 - pivot.0) * 0.6,
            pivot.1 + (tip.1 - pivot.1) * 0.6,
        );
        let p = scene.picture().unwrap().get(mid.0 as i32, mid.1 as i32);
        assert!(paint::luma(p) < 160.0, "{p:06x}");
    }

    /// Pictures for looking at: `HIFI_PREVIEW=dir cargo test --features
    /// retro --release hifi::tests::preview -- --ignored`.
    #[test]
    #[ignore]
    fn preview() {
        let Some(dir) = std::env::var_os("HIFI_PREVIEW") else {
            return;
        };
        let Some(font) = font() else {
            return;
        };
        let s: f32 = std::env::var("HIFI_SCALE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0);
        for (name, pal) in super::super::scene_palettes() {
            let mut scene = Scene::new(s, Colours::new(&pal, 0xd7b36a), &font);
            let mut rack = Rack::new(7);
            let mut look = rack.step(&Facts::default(), "", 0.0).0;
            scene.update(&look);
            let dir = std::path::PathBuf::from(&dir);
            std::fs::write(
                dir.join(format!("hifi-{name}-rest.ppm")),
                scene.picture().unwrap().ppm(),
            )
            .unwrap();
            for _ in 0..40 {
                look = rack.step(&playing(0.17), "NIRUX - Ginnungagap", 0.016).0;
            }
            scene.update(&look);
            std::fs::write(
                dir.join(format!("hifi-{name}-play.ppm")),
                scene.picture().unwrap().ppm(),
            )
            .unwrap();
        }
    }
}
