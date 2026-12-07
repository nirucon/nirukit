//! An on-screen overlay: a small picture at the bottom centre of the
//! monitor the pointer is on, above every window, that clicks pass through
//! and that never takes the focus (a recording pill, a notice).
//!
//! The picture is premultiplied ARGB in floating point, drawn into a 32-bit
//! window: with a compositor the edges are smooth and the body may be
//! translucent; without one the window is shaped to the opaque pixels. It
//! lives on the caller's connection, so a service with its own event loop
//! can show it without a second connection or a thread.
use crate::text::Text;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ClipOrdering, ColormapAlloc, ConfigureWindowAux, ConnectionExt, CreateGCAux,
    CreateWindowAux, EventMask, ImageFormat, PropMode, Rectangle, StackMode, VisualClass, Window,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// A colour with straight alpha, each part 0..=1.
pub type Rgba = [f32; 4];

/// `0x00RRGGBB` and an alpha as an [`Rgba`].
pub fn rgba(c: u32, a: f32) -> Rgba {
    [
        ((c >> 16) & 0xff) as f32 / 255.0,
        ((c >> 8) & 0xff) as f32 / 255.0,
        (c & 0xff) as f32 / 255.0,
        a,
    ]
}

/// A premultiplied ARGB picture.
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; 4]>,
}

impl Picture {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![[0.0; 4]; w * h],
        }
    }

    /// Paint `c` over pixel (x, y) with `coverage` 0..=1.
    pub fn blend(&mut self, x: usize, y: usize, c: Rgba, coverage: f32) {
        if x >= self.w || y >= self.h {
            return;
        }
        let a = (c[3] * coverage).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let d = &mut self.px[y * self.w + x];
        for i in 0..3 {
            d[i] = c[i] * a + d[i] * (1.0 - a);
        }
        d[3] = a + d[3] * (1.0 - a);
    }

    /// An anti-aliased rounded rectangle (a signed distance per pixel).
    pub fn rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        let (x0, y0) = (x.floor().max(0.0) as usize, y.floor().max(0.0) as usize);
        let (x1, y1) = (
            ((x + w).ceil() as usize).min(self.w),
            ((y + h).ceil() as usize).min(self.h),
        );
        let r = r.min(w / 2.0).min(h / 2.0);
        for py in y0..y1 {
            for px in x0..x1 {
                let cx = px as f32 + 0.5;
                let cy = py as f32 + 0.5;
                let qx = (cx - (x + w / 2.0)).abs() - (w / 2.0 - r);
                let qy = (cy - (y + h / 2.0)).abs() - (h / 2.0 - r);
                let outside =
                    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
                let coverage = (0.5 - outside).clamp(0.0, 1.0);
                self.blend(px, py, c, coverage);
            }
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        self.rounded_rect(cx - r, cy - r, 2.0 * r, 2.0 * r, r, c);
    }

    /// Text laid out precisely ([`Text::draw_precise`]) from `x` on the
    /// baseline. Returns the width.
    pub fn text(&mut self, text: &Text, size: f32, x: f32, baseline: f32, s: &str, c: Rgba) -> f32 {
        text.draw_precise(x, baseline, s, size, |px, py, cov| {
            if px >= 0 && py >= 0 {
                self.blend(px as usize, py as usize, c, cov);
            }
        })
    }

    /// Bytes for `PutImage`: BGRA little-endian, premultiplied; `opaque`
    /// un-premultiplies onto full alpha (a shaped window without a
    /// compositor).
    pub fn bytes(&self, opaque: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            let a = if opaque { 1.0 } else { p[3] };
            let (r, g, b) = if opaque && p[3] > 0.0 {
                (p[0] / p[3], p[1] / p[3], p[2] / p[3])
            } else {
                (p[0], p[1], p[2])
            };
            out.extend_from_slice(&[
                (b.clamp(0.0, 1.0) * 255.0) as u8,
                (g.clamp(0.0, 1.0) * 255.0) as u8,
                (r.clamp(0.0, 1.0) * 255.0) as u8,
                (a.clamp(0.0, 1.0) * 255.0) as u8,
            ]);
        }
        out
    }
}

/// The overlay window.
pub struct Overlay {
    win: Window,
    gc: u32,
    depth: u8,
    translucent: bool,
    shown: bool,
    size: (u16, u16),
    pos: (i16, i16),
}

fn argb_visual(conn: &RustConnection, screen: usize) -> Option<u32> {
    conn.setup().roots[screen]
        .allowed_depths
        .iter()
        .filter(|d| d.depth == 32)
        .flat_map(|d| d.visuals.iter())
        .find(|v| v.class == VisualClass::TRUE_COLOR)
        .map(|v| v.visual_id)
}

impl Overlay {
    /// Create the window (not mapped). `title` is its `WM_NAME`, `class`
    /// its `WM_CLASS` ("instance\0class"), `size` the size it starts with.
    pub fn new(
        conn: &RustConnection,
        screen: usize,
        title: &str,
        class: &str,
        size: (u16, u16),
    ) -> Result<Self, String> {
        let root = conn.setup().roots[screen].root;
        let win = conn.generate_id().map_err(|e| e.to_string())?;
        let gc = conn.generate_id().map_err(|e| e.to_string())?;
        // Every atom in one round trip.
        let names = [
            format!("_NET_WM_CM_S{screen}"),
            "_NET_WM_WINDOW_TYPE".to_string(),
            "_NET_WM_WINDOW_TYPE_NOTIFICATION".to_string(),
        ];
        let cookies: Vec<_> = names
            .iter()
            .map(|n| conn.intern_atom(false, n.as_bytes()).ok())
            .collect();
        let atoms: Vec<Option<u32>> = cookies
            .into_iter()
            .map(|c| c.and_then(|c| c.reply().ok()).map(|r| r.atom))
            .collect();
        let translucent = atoms[0]
            .and_then(|a| conn.get_selection_owner(a).ok()?.reply().ok())
            .map(|r| r.owner != x11rb::NONE)
            .unwrap_or(false);
        let (depth, visual_id, aux) = match argb_visual(conn, screen) {
            Some(v) => {
                let cmap = conn.generate_id().map_err(|e| e.to_string())?;
                conn.create_colormap(ColormapAlloc::NONE, cmap, root, v)
                    .map_err(|e| e.to_string())?;
                (
                    32u8,
                    v,
                    CreateWindowAux::new()
                        .background_pixel(0)
                        .border_pixel(0)
                        .colormap(cmap),
                )
            }
            None => (
                conn.setup().roots[screen].root_depth,
                conn.setup().roots[screen].root_visual,
                CreateWindowAux::new().background_pixel(0),
            ),
        };
        let aux = aux.override_redirect(1).event_mask(EventMask::EXPOSURE);
        conn.create_window(
            depth,
            win,
            root,
            0,
            0,
            size.0,
            size.1,
            0,
            WindowClass::INPUT_OUTPUT,
            visual_id,
            &aux,
        )
        .map_err(|e| e.to_string())?;
        conn.create_gc(gc, win, &CreateGCAux::new())
            .map_err(|e| e.to_string())?;
        // Clicks pass through to the window below.
        let _ = conn.shape_rectangles(
            shape::SO::SET,
            shape::SK::INPUT,
            ClipOrdering::UNSORTED,
            win,
            0,
            0,
            &[],
        );
        let _ = conn.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            title.as_bytes(),
        );
        let _ = conn.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            format!("{class}\0").as_bytes(),
        );
        if let (Some(ty), Some(notification)) = (atoms[1], atoms[2]) {
            let _ =
                conn.change_property32(PropMode::REPLACE, win, ty, AtomEnum::ATOM, &[notification]);
        }
        Ok(Self {
            win,
            gc,
            depth,
            translucent: translucent && depth == 32,
            shown: false,
            size,
            pos: (0, 0),
        })
    }

    /// True when a compositor blends the picture (draw it translucent).
    pub fn translucent(&self) -> bool {
        self.translucent
    }

    /// Bottom centre of the monitor the pointer is on.
    fn place(conn: &RustConnection, screen: usize, w: u16, h: u16) -> (i16, i16) {
        let s = &conn.setup().roots[screen];
        let root = s.root;
        // Both questions in one round trip.
        let pointer = conn.query_pointer(root);
        let monitors = conn.randr_get_monitors(root, true);
        let pointer = pointer
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|p| (p.root_x, p.root_y))
            .unwrap_or((0, 0));
        let mut area = (0i16, 0i16, s.width_in_pixels, s.height_in_pixels);
        if let Ok(Ok(monitors)) = monitors.map(|c| c.reply()) {
            let mut best = None;
            for m in &monitors.monitors {
                let inside = pointer.0 >= m.x
                    && pointer.0 < m.x + m.width as i16
                    && pointer.1 >= m.y
                    && pointer.1 < m.y + m.height as i16;
                if inside {
                    best = Some((m.x, m.y, m.width, m.height));
                    break;
                }
                if m.primary && best.is_none() {
                    best = Some((m.x, m.y, m.width, m.height));
                }
            }
            if let Some(b) = best {
                area = b;
            }
        }
        let x = area.0 as i32 + (area.2 as i32 - w as i32) / 2;
        let y = area.1 as i32 + area.3 as i32 - h as i32 - (area.3 as i32 / 14).clamp(40, 120);
        (x as i16, y as i16)
    }

    /// Show `pic`: placed (again) when it first shows or changes size,
    /// raised, mapped and drawn.
    pub fn show(&mut self, conn: &RustConnection, screen: usize, pic: &Picture) {
        let (w, h) = (pic.w as u16, pic.h as u16);
        if !self.shown || self.size != (w, h) {
            let pos = Self::place(conn, screen, w, h);
            let _ = conn.configure_window(
                self.win,
                &ConfigureWindowAux::new()
                    .x(pos.0 as i32)
                    .y(pos.1 as i32)
                    .width(w as u32)
                    .height(h as u32)
                    .stack_mode(StackMode::ABOVE),
            );
            self.size = (w, h);
            self.pos = pos;
            if !self.translucent {
                self.shape(conn, pic);
            }
        }
        if !self.shown {
            let _ = conn.map_window(self.win);
            self.shown = true;
        }
        self.draw(conn, pic);
        let _ = conn.flush();
    }

    fn shape(&self, conn: &RustConnection, pic: &Picture) {
        let mut rects = Vec::new();
        for y in 0..pic.h {
            let row = &pic.px[y * pic.w..(y + 1) * pic.w];
            let first = row.iter().position(|p| p[3] >= 0.5);
            let last = row.iter().rposition(|p| p[3] >= 0.5);
            if let (Some(a), Some(b)) = (first, last) {
                rects.push(Rectangle {
                    x: a as i16,
                    y: y as i16,
                    width: (b - a + 1) as u16,
                    height: 1,
                });
            }
        }
        let _ = conn.shape_rectangles(
            shape::SO::SET,
            shape::SK::BOUNDING,
            ClipOrdering::UNSORTED,
            self.win,
            0,
            0,
            &rects,
        );
    }

    fn draw(&self, conn: &RustConnection, pic: &Picture) {
        let data = pic.bytes(!self.translucent);
        let _ = conn.put_image(
            ImageFormat::Z_PIXMAP,
            self.win,
            self.gc,
            pic.w as u16,
            pic.h as u16,
            0,
            0,
            0,
            self.depth,
            &data,
        );
    }

    pub fn hide(&mut self, conn: &RustConnection) {
        if self.shown {
            let _ = conn.unmap_window(self.win);
            let _ = conn.flush();
            self.shown = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pill_is_clear_at_its_corners_and_solid_in_the_middle() {
        let mut p = Picture::new(100, 40);
        p.rounded_rect(0.0, 0.0, 100.0, 40.0, 20.0, rgba(0x336699, 1.0));
        p.circle(20.0, 20.0, 6.0, rgba(0xff0000, 0.5));
        assert!(p.px[0][3] < 0.05);
        let mid = p.px[20 * 100 + 50];
        assert!((mid[3] - 1.0).abs() < 1e-6);
        assert!((mid[2] - 0x99 as f32 / 255.0).abs() < 1e-6);
        let dot = p.px[20 * 100 + 20];
        assert!((dot[0] - (0.5 + 0.5 * 0x33 as f32 / 255.0)).abs() < 1e-5);
        let b = p.bytes(false);
        assert_eq!(b.len(), 100 * 40 * 4);
        assert_eq!(&b[(20 * 100 + 50) * 4..][..4], &[0x99, 0x66, 0x33, 0xff]);
        // Opaque: the half-covered edge is un-premultiplied.
        let o = p.bytes(true);
        assert_eq!(o[3], 0xff);
    }
}
