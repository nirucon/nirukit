//! The NIRUX logo in shaded chrome letters, the title logo of the NIRUX
//! games (NIRUX III, NIRUX IV) and of NIRULOGIN's `chrome` look, for every
//! program that shows it (NIRULOCK and NIRUSCREENSAVER's `haxxrain`, and
//! later NIRULOGIN, which still carries its own copy).
//!
//! The logo is pixel art: a grid of 4 x 6 logical pixels per letter cell,
//! each logical pixel an `s` x `s` block on screen. The upper half of the
//! letters is neutral polished metal, the lower half a ramp of the theme's
//! accent (the NIRUX amber when the accent is grey), with a bevel (light
//! upper left edges, dark lower right ones), a dark outline and a drop
//! shadow. A glint, a bright diagonal band, can sweep across it.
//!
//! Everything here is plain colour arithmetic on `0xRRGGBB` values, so it
//! needs no X server and no cargo feature.

/// The NIRUX letters on a grid (from the NIRUX IV logo).
pub const LOGO: [&str; 7] = [
    "###...###..#####..########...###...###..###...###",
    "####..###...###...###...###..###...###...###.###.",
    "#####.###...###...###...###..###...###....#####..",
    "###.#####...###...########...###...###.....###...",
    "###..####...###...###.###....###...###....#####..",
    "###...###...###...###..###...###...###...###.###.",
    "###...###..#####..###...###...#######...###...###",
];
pub const CELL_W: i32 = 4;
pub const CELL_H: i32 = 6;
/// The letters in logical pixels.
pub const LOGO_W: i32 = 49 * CELL_W;
pub const LOGO_H: i32 = 7 * CELL_H;
/// The drop shadow reaches this far right and down of the letters.
pub const SHADOW: i32 = 3;
/// The whole logo in logical pixels: the outline (one pixel on every
/// side), the letters and the shadow. Grid position (`gx`, `gy`) is letter
/// pixel (`gx - 1`, `gy - 1`).
pub const GRID_W: i32 = LOGO_W + SHADOW + 2;
pub const GRID_H: i32 = LOGO_H + SHADOW + 2;
/// A glint band is this many logical pixels wide (plus a half-bright pixel
/// on each side).
pub const GLINT_W: i32 = 4;
/// How far a glint position `g` reaches: letter columns `g - 1` up to
/// `g + GLINT_REACH` (the band leans: it moves one column right every two
/// rows down).
pub const GLINT_REACH: i32 = GLINT_W + (LOGO_H - 1) / 2;
/// The glint's positions run from this to [`GLINT_END`].
pub const GLINT_START: i32 = -LOGO_H / 2 - 2;
pub const GLINT_END: i32 = LOGO_W + 2;

/// `a` to `b` by `t` (0..1), per channel.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| -> u32 {
        let x = ((a >> shift) & 255) as f32;
        let y = ((b >> shift) & 255) as f32;
        ((x + (y - x) * t).round() as u32).min(255) << shift
    };
    ch(16) | ch(8) | ch(0)
}

/// Towards black (`t` < 0) or white (`t` > 0).
pub fn shade(c: u32, t: f32) -> u32 {
    if t < 0.0 {
        mix(c, 0x000000, -t)
    } else {
        mix(c, 0xffffff, t)
    }
}

/// HSL saturation, 0..1.
pub fn saturation(c: u32) -> f32 {
    let (r, g, b) = (
        ((c >> 16) & 255) as f32 / 255.0,
        ((c >> 8) & 255) as f32 / 255.0,
        (c & 255) as f32 / 255.0,
    );
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    if max - min < 1e-6 {
        return 0.0;
    }
    (max - min) / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6)
}

/// Relative luminance, 0..1 (sRGB weights, no gamma).
pub fn lightness(c: u32) -> f32 {
    let (r, g, b) = (
        ((c >> 16) & 255) as f32,
        ((c >> 8) & 255) as f32,
        (c & 255) as f32,
    );
    (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0
}

/// The accent the chrome is coloured with: the theme's, or the NIRUX amber
/// when the theme's accent is grey (Niru Noir), as in NIRUX AUDIO and
/// NIRULOGIN.
pub fn colourful(accent: u32) -> u32 {
    if saturation(accent) < 0.18 {
        0xe8a848
    } else {
        accent
    }
}

fn filled(r: i32, c: i32) -> bool {
    r >= 0
        && c >= 0
        && (r as usize) < LOGO.len()
        && (c as usize) < LOGO[0].len()
        && LOGO[r as usize].as_bytes()[c as usize] == b'#'
}

/// Whether letter pixel (`lx`, `ly`) is part of a letter.
pub fn lit(lx: i32, ly: i32) -> bool {
    lx >= 0 && ly >= 0 && filled(ly / CELL_H, lx / CELL_W)
}

/// The logical pixel size for a logo about as large as NIRULOGIN's on a
/// `width` x `height` monitor (at most 62 % of the width and 20 % of the
/// height), 1 to 8.
pub fn pixel_size(width: u32, height: u32) -> i32 {
    let by_w = (width as f32 * 0.62 / GRID_W as f32).floor() as i32;
    let by_h = (height as f32 * 0.2 / GRID_H as f32).floor() as i32;
    by_w.min(by_h).clamp(1, 8)
}

/// The logo's colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Pal {
    /// One colour per letter row, top to bottom.
    pub ramp: [u32; LOGO_H as usize],
    pub edge_light: u32,
    pub edge_dark: u32,
    pub outline: u32,
    pub shadow: u32,
    /// [`colourful`] of the theme's accent.
    pub accent: u32,
}

impl Pal {
    /// From the theme: what the logo stands on (`ground`) and its accent.
    pub fn new(ground: u32, foreground: u32, accent: u32) -> Self {
        let light = lightness(ground) > 0.55;
        let accent = colourful(accent);
        let tint = |v: u32| mix((v << 16) | (v << 8) | v, accent, 0.06);
        let (w, l, g, d) = (tint(246), tint(196), tint(146), tint(96));
        let outline = if light {
            shade(foreground, -0.55)
        } else {
            shade(ground, -0.8)
        };
        let brown = shade(accent, -0.55);
        let red = shade(accent, -0.2);
        let orange = accent;
        let yellow = shade(accent, 0.45);
        let lred = shade(accent, 0.2);
        let purple = mix(shade(accent, -0.4), outline, 0.4);
        let ramp = [
            w, w, w, l, l, l, g, g, g, l, l, w, w, l, g, d, g, l, w, w, outline, brown, red, red,
            orange, orange, yellow, yellow, orange, red, red, red, brown, brown, red, lred, lred,
            red, brown, brown, purple, purple,
        ];
        Self {
            ramp,
            edge_light: mix(0xffffff, accent, 0.04),
            edge_dark: brown,
            outline,
            shadow: mix(shade(accent, -0.7), 0x3c2878, 0.35),
            accent,
        }
    }
}

/// One logical pixel of the logo grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Px {
    /// The colour at rest.
    pub rest: u32,
    /// Inside the glint band and at its edge (the same as `rest` for an
    /// outline, shadow or bevel pixel, which the glint leaves alone).
    pub glint: u32,
    pub glint_edge: u32,
    /// A letter pixel (not outline or shadow).
    pub letter: bool,
}

/// The logo as a grid of [`GRID_W`] x [`GRID_H`] logical pixels, `None`
/// where it is transparent.
#[derive(Clone, Debug, PartialEq)]
pub struct Logo {
    pub px: Vec<Option<Px>>,
}

impl Logo {
    pub fn new(pal: &Pal) -> Self {
        let mut px = vec![None; (GRID_W * GRID_H) as usize];
        let at = |gx: i32, gy: i32| (gy * GRID_W + gx) as usize;
        let plain = |c: u32| Px {
            rest: c,
            glint: c,
            glint_edge: c,
            letter: false,
        };
        // Shadow, then the outline over it, then the letters over both.
        for ly in 0..LOGO_H {
            for lx in 0..LOGO_W {
                if lit(lx, ly) {
                    px[at(lx + 1 + SHADOW, ly + 1 + SHADOW)] = Some(plain(pal.shadow));
                }
            }
        }
        for ly in 0..LOGO_H {
            for lx in 0..LOGO_W {
                if lit(lx, ly) {
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            px[at(lx + 1 + dx, ly + 1 + dy)] = Some(plain(pal.outline));
                        }
                    }
                }
            }
        }
        for ly in 0..LOGO_H {
            let (r, py) = (ly / CELL_H, ly % CELL_H);
            for lx in 0..LOGO_W {
                if !lit(lx, ly) {
                    continue;
                }
                let (c, pxl) = (lx / CELL_W, lx % CELL_W);
                let col = pal.ramp[ly as usize];
                let bevel = if (pxl == CELL_W - 1 && !filled(r, c + 1))
                    || (py == CELL_H - 1 && !filled(r + 1, c))
                {
                    Some(pal.edge_dark)
                } else if (pxl == 0 && !filled(r, c - 1)) || (py == 0 && !filled(r - 1, c)) {
                    Some(pal.edge_light)
                } else {
                    None
                };
                px[at(lx + 1, ly + 1)] = Some(match bevel {
                    Some(b) => Px {
                        rest: b,
                        glint: b,
                        glint_edge: b,
                        letter: true,
                    },
                    None => Px {
                        rest: col,
                        glint: pal.edge_light,
                        glint_edge: mix(col, pal.edge_light, 0.5),
                        letter: true,
                    },
                });
            }
        }
        Self { px }
    }

    /// Grid pixel (`gx`, `gy`) with the glint at `glint` (a letter column,
    /// see [`glint_at`]), or `None` where the logo is transparent.
    pub fn colour(&self, gx: i32, gy: i32, glint: Option<i32>) -> Option<u32> {
        if gx < 0 || gy < 0 || gx >= GRID_W || gy >= GRID_H {
            return None;
        }
        let p = self.px[(gy * GRID_W + gx) as usize]?;
        if !p.letter {
            return Some(p.rest);
        }
        Some(match glint {
            Some(g) => {
                let d = (gx - 1) - (gy - 1) / 2 - g;
                if (0..GLINT_W).contains(&d) {
                    p.glint
                } else if d == -1 || d == GLINT_W {
                    p.glint_edge
                } else {
                    p.rest
                }
            }
            None => p.rest,
        })
    }

    /// Draw the logo into a `w`-pixel-wide picture (`0xRRGGBB` row by row)
    /// with grid pixel (0, 0) at (`x0`, `y0`), `s` pixels a logical pixel.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_into(&self, buf: &mut [u32], w: i32, x0: i32, y0: i32, s: i32, glint: Option<i32>) {
        if w <= 0 {
            return;
        }
        let h = buf.len() as i32 / w;
        for gy in 0..GRID_H {
            for gx in 0..GRID_W {
                let Some(c) = self.colour(gx, gy, glint) else {
                    continue;
                };
                for y in (y0 + gy * s).max(0)..(y0 + (gy + 1) * s).min(h) {
                    let row = (y * w) as usize;
                    for x in (x0 + gx * s).max(0)..(x0 + (gx + 1) * s).min(w) {
                        buf[row + x as usize] = c;
                    }
                }
            }
        }
    }
}

/// The glint's letter column `t` (0..1) of the way through its sweep.
pub fn glint_at(t: f32) -> i32 {
    GLINT_START + (t.clamp(0.0, 1.0) * (GLINT_END - GLINT_START) as f32) as i32
}

/// The grid columns (first, last inclusive) a glint at `g` can change.
pub fn glint_columns(g: i32) -> (i32, i32) {
    (g.max(0), (g + GLINT_REACH + 1).min(GRID_W - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logo_spells_nirux_on_a_rectangular_grid() {
        assert!(LOGO.iter().all(|r| r.len() == LOGO[0].len()));
        assert!(lit(0, 0) && !lit(4 * 4, 0));
        assert!(!lit(-1, 0) && !lit(0, LOGO_H));
    }

    #[test]
    fn the_logo_fits_and_grows_with_the_monitor() {
        assert_eq!(pixel_size(800, 600), 2);
        assert!(pixel_size(1920, 1080) >= 4);
        assert!(pixel_size(3840, 2160) <= 8);
        for (w, h) in [(800, 600), (1366, 768), (1920, 1080), (2560, 1440)] {
            assert!(GRID_W * pixel_size(w, h) <= w as i32, "{w}x{h}");
        }
    }

    #[test]
    fn a_grey_accent_turns_amber_and_a_colour_stays() {
        assert_eq!(colourful(0x5a5a60), 0xe8a848);
        assert_eq!(colourful(0x88c0d0), 0x88c0d0);
        let nord = Pal::new(0x000000, 0xeceff4, 0x88c0d0);
        assert_eq!(nord.accent, 0x88c0d0);
        // The lower half of the letters follows the accent.
        assert_eq!(nord.ramp[24], 0x88c0d0);
    }

    #[test]
    fn letters_outline_and_shadow_layer_in_order() {
        let logo = Logo::new(&Pal::new(0, 0xe5e5e5, 0x88c0d0));
        let pal = Pal::new(0, 0xe5e5e5, 0x88c0d0);
        // Top left of the N: a bevel's light edge.
        assert_eq!(logo.colour(1, 1, None), Some(pal.edge_light));
        // Its outline above and left.
        assert_eq!(logo.colour(0, 0, None), Some(pal.outline));
        // Far right bottom: shadow only.
        assert_eq!(logo.colour(GRID_W - 2, GRID_H - 2, None), Some(pal.shadow));
        // Between the letters, transparent.
        assert_eq!(logo.colour(1 + 41, 1, None), None);
    }

    #[test]
    fn the_glint_lights_a_lean_band_inside_its_columns() {
        let pal = Pal::new(0, 0xe5e5e5, 0x88c0d0);
        let logo = Logo::new(&pal);
        let g = 20;
        let (first, last) = glint_columns(g);
        let mut lit_any = false;
        for gy in 0..GRID_H {
            for gx in 0..GRID_W {
                let rest = logo.colour(gx, gy, None);
                let now = logo.colour(gx, gy, Some(g));
                if rest != now {
                    assert!((first..=last).contains(&gx), "({gx}, {gy})");
                    lit_any = true;
                }
            }
        }
        assert!(lit_any);
        assert!(glint_at(0.0) == GLINT_START && glint_at(1.0) == GLINT_END);
    }

    #[test]
    fn drawn_at_a_size_it_covers_its_blocks() {
        let logo = Logo::new(&Pal::new(0, 0xe5e5e5, 0x88c0d0));
        let (w, h, s) = (GRID_W * 2, GRID_H * 2, 2);
        let mut buf = vec![0x123456; (w * h) as usize];
        logo.draw_into(&mut buf, w, 0, 0, s, None);
        assert_eq!(buf[0], logo.colour(0, 0, None).unwrap());
        assert_eq!(buf[(3 * w + 3) as usize], logo.colour(1, 1, None).unwrap());
    }
}
