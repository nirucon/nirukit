//! The event loop: one X window, live theme reload, and no work while
//! idle. It sleeps in poll() on the X connection, an eventfd the worker
//! thread writes to, and inotify on the configuration folders; there is no
//! regular wake-up at all (the app asks for a tick only while it waits). Redraws go tile by tile: the app
//! names the rectangles that changed, and each is drawn into the shared
//! memory tile and sent. Hidden or fully covered, nothing is drawn.
//!
//! An app may own further windows ([`crate::x::X::open_sub`]): pop-ups,
//! a drag label, a tray icon, a second window. The shell keeps their size
//! and damage, paints the damaged ones through [`App::paint_window`] and
//! gives their input to the `sub_` methods; the main window's handling is
//! as before. [`App::update`] is where the app uses the X side (opens and
//! shows windows, owns selections, drags) after its state changed.
use crate::canvas::{Canvas, Rect};
use crate::clip::{Offer, Recv};
use crate::text::Text;
use crate::theme::{self, Theme};
use crate::x::{Kind, Pointer, Res, Spec, X};
use std::os::fd::AsRawFd;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, KeyButMask, Visibility, Window};
use x11rb::protocol::Event;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Redraw {
    None,
    /// Only what the app lists in `dirty`.
    Partial,
    Full,
}

#[derive(Clone, Debug)]
pub struct KeyEv {
    pub sym: u32,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// Super (Mod4).
    pub logo: bool,
    /// The keysym the key types without Shift or AltGr.
    pub base: u32,
    pub ch: Option<char>,
}

/// The modifier keys held at a pointer event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// Super (Mod4).
    pub logo: bool,
}

impl Mods {
    fn of(state: KeyButMask) -> Self {
        Mods {
            ctrl: state.contains(KeyButMask::CONTROL),
            shift: state.contains(KeyButMask::SHIFT),
            alt: state.contains(KeyButMask::MOD1),
            logo: state.contains(KeyButMask::MOD4),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Mouse {
    Press { x: i32, y: i32, button: u8 },
    Motion { x: i32, y: i32 },
    Leave,
}

pub struct Frame<'a> {
    pub cv: &'a mut Canvas,
    pub text: &'a mut Text,
    pub theme: &'a Theme,
}

pub trait App {
    /// Draw everything that falls into the canvas's tile.
    fn paint(&mut self, f: &mut Frame);
    /// The rectangles that changed since the last paint.
    fn dirty(&mut self, out: &mut Vec<Rect>);
    fn resize(&mut self, w: i32, h: i32);
    /// Called before every redraw: colours, sizes and layout.
    fn prepare(&mut self, text: &mut Text, theme: &Theme);
    fn key(&mut self, k: &KeyEv) -> Redraw;
    fn mouse(&mut self, m: Mouse) -> Redraw;
    /// The worker signalled the waker.
    fn poll(&mut self) -> Redraw;
    fn next_tick(&self) -> Option<Instant>;
    fn tick(&mut self) -> Redraw;
    /// The window became visible or hidden (unmapped, another workspace,
    /// fully covered).
    fn visible(&mut self, v: bool);
    fn title(&self) -> &str;
    fn pointer(&self) -> Pointer {
        Pointer::Arrow
    }
    fn wants_quit(&self) -> bool;
    /// A new size and position the app wants (widgets fit their content).
    fn take_geometry(&mut self) -> Option<Geometry> {
        None
    }
    fn wm_name(&mut self, _name: Option<String>) {}
    /// The window manager asked to close the window; false keeps it open
    /// (an update is running, say).
    fn close_requested(&mut self) -> bool {
        true
    }
    /// A mouse button was let go (a drag ends).
    fn release(&mut self, _x: i32, _y: i32, _button: u8) -> Redraw {
        Redraw::None
    }
    /// The next paint calls cover the whole window (else only what `dirty`
    /// listed): the place to forget what a full redraw rebuilds.
    fn full_redraw(&mut self) {}
    /// Text to put on the CLIPBOARD (taken once; the shell answers pastes).
    fn take_copy(&mut self) -> Option<String> {
        None
    }
    /// True once to ask the CLIPBOARD owner for text ([`App::pasted`]).
    fn take_paste(&mut self) -> bool {
        false
    }
    /// Text arrived from the CLIPBOARD.
    fn pasted(&mut self, _text: &str) -> Redraw {
        Redraw::None
    }
    /// True once to ask the window manager to raise and focus the window.
    fn take_raise(&mut self) -> bool {
        false
    }
    /// Once, to ask the window manager for full screen (true) or to leave
    /// it (false).
    fn take_fullscreen(&mut self) -> Option<bool> {
        None
    }
    /// The modifier keys held at a button press or release, told right
    /// before [`App::mouse`] or [`App::release`] (Ctrl+click, Shift+click).
    fn pointer_mods(&mut self, _m: Mods) {}
    /// New window icons (taken once): for an app whose icon follows more
    /// than the desktop palette that [`Opts::icon`] is given.
    fn take_icon(&mut self) -> Option<Icons> {
        None
    }
    fn quit(&mut self) {}
    /// A watched folder changed (a configuration file was written).
    fn files_changed(&mut self) -> Redraw {
        Redraw::None
    }
    /// A second start asked this window to show something (a section).
    fn request(&mut self, _what: &str) -> Redraw {
        Redraw::None
    }
    /// The window gained or lost the keyboard focus.
    fn focused(&mut self, _on: bool) -> Redraw {
        Redraw::None
    }
    /// The keyboard mapping, at the start and after the layout changed:
    /// the first keycode, keysyms per keycode, every keysym.
    fn keyboard(&mut self, _min_keycode: u8, _per: u8, _keysyms: &[u32]) {}
    /// The window exists and is not mapped yet: the place for what the
    /// shell does not set up itself (more atoms, `XdndAware`).
    /// [`crate::look::scale`] is already the window's UI scale here.
    fn opened(&mut self, _x: &mut X) {}
    /// True when [`Opts::size`] and [`Opts::min`] are logical pixels: the
    /// shell reads the UI scale before it creates the window and creates it
    /// at that size times the scale, centred where [`Opts::pos`] centred
    /// the unscaled one ([`scaled_geometry`]), so the first frame already
    /// has the right size. False (the default): the sizes are device
    /// pixels, as before.
    fn logical_size(&self) -> bool {
        false
    }
    /// Every X event, before the shell looks at it. `Some` means the app
    /// handled it and the shell leaves it alone: files dropped on the
    /// window, a picture on the CLIPBOARD, keys with their raw modifier
    /// state, full screen.
    fn event(&mut self, _x: &mut X, _ev: &Event) -> Option<Redraw> {
        None
    }
    /// Once per pass of the event loop, after the events and the app's
    /// requests (`take_*`), before painting: the place to use the X side
    /// when the app's state changed (open, show or hide further windows,
    /// own a selection with an [`Offer`], ask for one with
    /// [`X::request_selection`], start or move a drag, dock a tray icon,
    /// mark a further window damaged with [`X::damage`]).
    fn update(&mut self, _x: &mut X) -> Redraw {
        Redraw::None
    }
    /// Paint the whole of further window `win` (its size is the canvas's;
    /// origin (0, 0)). False: the app paints that window itself (the
    /// shell sends nothing).
    fn paint_window(&mut self, _win: Window, _f: &mut Frame) -> bool {
        false
    }
    /// The mouse in further window `win` (window coordinates).
    fn sub_mouse(&mut self, _win: Window, _m: Mouse) -> Redraw {
        Redraw::None
    }
    /// A mouse button was let go in further window `win`.
    fn sub_release(&mut self, _win: Window, _x: i32, _y: i32, _button: u8) -> Redraw {
        Redraw::None
    }
    /// A key in further window `win` (a pop-up holds the keyboard while it
    /// is up, see [`X::grab_popup`]).
    fn sub_key(&mut self, _win: Window, _k: &KeyEv) -> Redraw {
        Redraw::None
    }
    /// The window manager asked to close further window `win`; true hides
    /// it.
    fn sub_close(&mut self, _win: Window) -> bool {
        true
    }
    /// An answer to [`X::request_selection`] on the CLIPBOARD or PRIMARY
    /// (None: refused or nothing there). Text asked with
    /// [`App::take_paste`] still comes to [`App::pasted`].
    fn pasted_data(&mut self, _selection: Atom, _target: Atom, _data: Option<Vec<u8>>) -> Redraw {
        Redraw::None
    }
    /// A file descriptor of the app's own for the loop to wait on as well
    /// (an inotify watch of the app's files), asked before every wait;
    /// [`App::fd_ready`] is called when it is readable.
    fn wake_fd(&self) -> Option<i32> {
        None
    }
    /// The descriptor of [`App::wake_fd`] is readable: read it.
    fn fd_ready(&mut self) -> Redraw {
        Redraw::None
    }
}

/// A window position (when it should move) and size.
pub type Geometry = (Option<(i32, i32)>, u32, u32);

/// Wakes the event loop from another thread.
#[derive(Clone, Copy, Debug)]
pub struct Waker(i32);

impl Waker {
    pub fn wake(&self) {
        let one: u64 = 1;
        unsafe { libc::write(self.0, &one as *const u64 as *const libc::c_void, 8) };
    }
}

static WAKE_FD: OnceLock<i32> = OnceLock::new();

pub fn waker() -> Waker {
    Waker(
        *WAKE_FD
            .get_or_init(|| unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) }),
    )
}

/// Window icons in several sizes: (width, height, ARGB pixels).
pub type Icons = Vec<(u32, u32, Vec<u32>)>;

pub struct Opts {
    pub title: &'static str,
    /// `WM_CLASS`: "name", or "name\0Class" for a different class.
    pub class: &'static str,
    pub size: (u16, u16),
    pub pos: (i32, i32),
    pub min: (i32, i32),
    pub kind: Kind,
    pub icon: fn(&theme::Palette) -> Icons,
    /// More folders to watch (the app's files_changed is called).
    pub watch: Vec<std::path::PathBuf>,
    /// The selection that marks the one running instance.
    pub claim: Option<&'static str>,
    /// A connection already made (else the shell connects).
    pub conn: Option<(x11rb::rust_connection::RustConnection, usize)>,
}

/// The property a second start sets on the running window (`_NAME_OPEN`).
pub fn request_prop() -> &'static str {
    crate::app::request_prop()
}

fn watch(ino: i32, extra: &[std::path::PathBuf]) {
    use std::os::unix::ffi::OsStrExt;
    for dir in theme::watch_dirs().iter().chain(extra) {
        if let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) {
            unsafe {
                libc::inotify_add_watch(
                    ino,
                    c.as_ptr(),
                    libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE | libc::IN_DELETE,
                )
            };
        }
    }
}

/// A poll(2) timeout for `left`, rounded up to whole milliseconds: rounded
/// down, the last fraction of a millisecond before a deadline would be a
/// zero timeout, and the loop would spin until the deadline passed.
fn poll_ms(left: Duration) -> i32 {
    let ms = left.as_nanos().div_ceil(1_000_000);
    ms.min(i32::MAX as u128) as i32
}

fn drain(fd: i32) {
    let mut buf = [0u8; 4096];
    while unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) } > 0 {}
}

/// The character a keysym types: Latin-1 directly, Unicode keysyms
/// (0x01000000 + code point), and nothing for function keys.
pub fn keysym_char(ks: u32) -> Option<char> {
    match ks {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(ks),
        0x0100_0000..=0x0110_ffff => char::from_u32(ks - 0x0100_0000),
        _ => None,
    }
}

pub fn trace_on() -> bool {
    static T: OnceLock<bool> = OnceLock::new();
    *T.get_or_init(|| crate::app::env_on("TRACE"))
}

/// Allocations made so far (counted by the binary's allocator).
pub static ALLOCS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Screen size before the window exists (to place widgets).
pub fn screen_size() -> Option<(i32, i32)> {
    let (c, n) = x11rb::connect(None).ok()?;
    let s = &c.setup().roots[n];
    Some((s.width_in_pixels as i32, s.height_in_pixels as i32))
}

/// Input in a further window, given to the app's `sub_` methods.
fn sub_input(app: &mut dyn App, x: &mut X, w: Window, ev: &Event) -> Redraw {
    match ev {
        Event::ButtonPress(e) => {
            app.pointer_mods(Mods::of(e.state));
            app.sub_mouse(
                w,
                Mouse::Press {
                    x: e.event_x as i32,
                    y: e.event_y as i32,
                    button: e.detail,
                },
            )
        }
        Event::ButtonRelease(e) => {
            app.pointer_mods(Mods::of(e.state));
            app.sub_release(w, e.event_x as i32, e.event_y as i32, e.detail)
        }
        Event::MotionNotify(e) => app.sub_mouse(
            w,
            Mouse::Motion {
                x: e.event_x as i32,
                y: e.event_y as i32,
            },
        ),
        Event::LeaveNotify(_) => app.sub_mouse(w, Mouse::Leave),
        Event::KeyPress(e) => {
            let ks = x.keysym(e.detail, e.state);
            if (0xffe1..=0xffee).contains(&ks) || ks == 0xfe03 {
                return Redraw::None;
            }
            let k = KeyEv {
                sym: ks,
                ctrl: e.state.contains(KeyButMask::CONTROL),
                shift: e.state.contains(KeyButMask::SHIFT),
                alt: e.state.contains(KeyButMask::MOD1),
                logo: e.state.contains(KeyButMask::MOD4),
                base: x.keysym(e.detail, KeyButMask::default()),
                ch: keysym_char(ks),
            };
            app.sub_key(w, &k)
        }
        Event::ClientMessage(e)
            if e.format == 32 && e.data.as_data32()[0] == x.atoms.wm_delete && app.sub_close(w) =>
        {
            x.hide_sub(w);
            Redraw::None
        }
        _ => Redraw::None,
    }
}

/// The window's size, minimum size and position at UI scale `s`, for an
/// app whose [`Opts`] sizes are logical pixels ([`App::logical_size`]):
/// size and minimum times the scale, the window's centre kept where `pos`
/// put it, and the window kept on the screen when it fits.
pub fn scaled_geometry(
    size: (u16, u16),
    min: (i32, i32),
    pos: (i32, i32),
    screen: (i32, i32),
    s: f32,
) -> ((u16, u16), (i32, i32), (i32, i32)) {
    if s == 1.0 {
        return (size, min, pos);
    }
    let px = |v: i32| crate::look::px_at(v, s);
    let w = px(size.0 as i32).clamp(1, u16::MAX as i32);
    let h = px(size.1 as i32).clamp(1, u16::MAX as i32);
    let keep = |p: i32, old: i32, new: i32, room: i32| {
        let c = p - (new - old) / 2;
        if new <= room {
            c.clamp(0, room - new)
        } else {
            c
        }
    };
    let x = keep(pos.0, size.0 as i32, w, screen.0);
    let y = keep(pos.1, size.1 as i32, h, screen.1);
    ((w as u16, h as u16), (px(min.0), px(min.1)), (x, y))
}

pub fn run(app: &mut dyn App, mut o: Opts, started: Instant) -> Res<()> {
    // The UI scale first, so the window is created at its size and the
    // first frame is painted at it (no resize right after mapping), and
    // `opened` and the first `resize` already see the right look::scale().
    let (c, screen) = match o.conn.take() {
        Some(conn) => conn,
        None => x11rb::connect(None)?,
    };
    let mut ui_scale = crate::look::detect_scale(&c, screen);
    let (size, min, pos) = if app.logical_size() {
        let s = &c.setup().roots[screen];
        let room = (s.width_in_pixels as i32, s.height_in_pixels as i32);
        scaled_geometry(o.size, o.min, o.pos, room, ui_scale)
    } else {
        (o.size, o.min, o.pos)
    };
    o.size = size;
    let spec = Spec {
        pos,
        size,
        min,
        title: o.title,
        class: o.class,
        kind: o.kind,
    };
    let mut x = X::open_with(c, screen, &spec)?;
    let request_atom = x.claim(o.claim, request_prop())?;
    app.wm_name(x.wm_name());
    let mut theme: Theme = theme::load(x.root_theme().as_deref());
    let mut text = Text::new(theme.font_path.as_deref())?;
    let _ = x.set_icon(&(o.icon)(&theme.palette));
    let mut cv = x.canvas();
    let (mut w, mut h) = (o.size.0 as i32, o.size.1 as i32);
    app.resize(w, h);
    {
        let (lo, per, syms) = x.keymap();
        app.keyboard(lo, per, syms);
    }
    app.opened(&mut x);
    x.map()?;
    let widget = o.kind != Kind::Normal;
    let wake = waker().0;
    let ino = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    if ino >= 0 {
        watch(ino, &o.watch);
    }
    let theme_atom = x.atoms.niruwm_theme;
    let xfd = x.c.stream().as_raw_fd();
    let mut redraw = Redraw::Full;
    let mut shown = false;
    let mut reload: Option<Instant> = None;
    let mut mapped = false;
    let mut obscured = false;
    let mut was_visible = false;
    let mut title = String::new();
    // What this window offers on the CLIPBOARD while it owns it.
    let mut clip_text = String::new();
    let mut frames = 0u32;
    let mut tiles_sent = 0u32;
    let mut fps_at = Instant::now();
    let mut allocs_at = ALLOCS.load(std::sync::atomic::Ordering::Relaxed);
    let mut dirty: Vec<Rect> = Vec::with_capacity(64);
    let mut tiles: Vec<Rect> = Vec::with_capacity(64);
    let mut damaged: Vec<Window> = Vec::new();
    // A text paste asked with take_paste is on the way.
    let mut text_paste = false;
    loop {
        while let Some(ev) = x.c.poll_for_event()? {
            if let Some(r) = app.event(&mut x, &ev) {
                redraw = redraw.max(r);
                continue;
            }
            // The next piece of a large answer we are sending.
            if x.serve_incr(&ev) {
                continue;
            }
            let sel_prop = x.atoms.sel_prop;
            if let Some(Recv::Done(r)) = x.receive(&ev, Some(sel_prop)) {
                if text_paste && r.selection == x.atoms.clipboard && r.target == x.atoms.utf8 {
                    text_paste = false;
                    if let Some(d) = r.data.filter(|d| !d.is_empty()) {
                        redraw = redraw.max(app.pasted(&String::from_utf8_lossy(&d)));
                    }
                } else {
                    redraw = redraw.max(app.pasted_data(r.selection, r.target, r.data));
                }
                continue;
            }
            if let Some(w) = x.sub_event(&ev) {
                redraw = redraw.max(sub_input(app, &mut x, w, &ev));
                continue;
            }
            match ev {
                Event::Expose(e) if e.count == 0 => redraw = Redraw::Full,
                Event::ConfigureNotify(e) if e.window == x.win => {
                    let (nw, nh) = (e.width as i32, e.height as i32);
                    if nw != w || nh != h {
                        w = nw;
                        h = nh;
                        app.resize(w, h);
                        redraw = Redraw::Full;
                    }
                }
                Event::MapNotify(_) => {
                    mapped = true;
                    redraw = Redraw::Full;
                    if widget {
                        x.lower();
                    }
                }
                Event::UnmapNotify(_) => mapped = false,
                Event::MappingNotify(_) => {
                    x.reload_keymap();
                    let (lo, per, syms) = x.keymap();
                    app.keyboard(lo, per, syms);
                    redraw = Redraw::Full;
                }
                Event::VisibilityNotify(e) => {
                    obscured = e.state == Visibility::FULLY_OBSCURED;
                    if widget && e.state != Visibility::FULLY_OBSCURED {
                        // NIRUWM puts a desktop window at the bottom once;
                        // keep it there.
                        x.lower();
                    }
                }
                Event::KeyPress(e) => {
                    let ks = x.keysym(e.detail, e.state);
                    if (0xffe1..=0xffee).contains(&ks) || ks == 0xfe03 {
                        continue;
                    }
                    let k = KeyEv {
                        sym: ks,
                        ctrl: e.state.contains(KeyButMask::CONTROL),
                        shift: e.state.contains(KeyButMask::SHIFT),
                        alt: e.state.contains(KeyButMask::MOD1),
                        logo: e.state.contains(KeyButMask::MOD4),
                        base: x.keysym(e.detail, KeyButMask::default()),
                        ch: keysym_char(ks),
                    };
                    redraw = redraw.max(app.key(&k));
                }
                Event::ButtonPress(e) => {
                    app.pointer_mods(Mods::of(e.state));
                    redraw = redraw.max(app.mouse(Mouse::Press {
                        x: e.event_x as i32,
                        y: e.event_y as i32,
                        button: e.detail,
                    }));
                }
                Event::ButtonRelease(e) => {
                    app.pointer_mods(Mods::of(e.state));
                    redraw = redraw.max(app.release(e.event_x as i32, e.event_y as i32, e.detail));
                }
                Event::MotionNotify(e) => {
                    redraw = redraw.max(app.mouse(Mouse::Motion {
                        x: e.event_x as i32,
                        y: e.event_y as i32,
                    }));
                    x.set_pointer(app.pointer());
                }
                Event::LeaveNotify(_) => redraw = redraw.max(app.mouse(Mouse::Leave)),
                Event::ClientMessage(e) => {
                    if e.format == 32
                        && e.data.as_data32()[0] == x.atoms.wm_delete
                        && app.close_requested()
                    {
                        app.quit();
                        return Ok(());
                    }
                }
                Event::SelectionNotify(e) => {
                    if e.property != x11rb::NONE {
                        if let Some(t) = x.take_selection() {
                            redraw = redraw.max(app.pasted(&t));
                        }
                    }
                }
                Event::SelectionRequest(e) => {
                    if !x.serve(&e) {
                        let _ = x.answer_text(&e, &clip_text);
                    }
                }
                Event::SelectionClear(e) => {
                    x.clear_offer(e.selection);
                    if e.selection == x.atoms.clipboard {
                        clip_text.clear();
                    }
                }
                Event::PropertyNotify(e) if e.window == x.root && e.atom == theme_atom => {
                    reload = Some(Instant::now());
                }
                Event::PropertyNotify(e)
                    if e.window == x.root
                        && e.atom
                            == u32::from(x11rb::protocol::xproto::AtomEnum::RESOURCE_MANAGER) =>
                {
                    // Xft.dpi may have changed: every dimension follows.
                    let s = crate::look::detect_scale(&x.c, x.screen_no());
                    if s != ui_scale {
                        ui_scale = s;
                        app.resize(w, h);
                        redraw = Redraw::Full;
                    }
                }
                Event::PropertyNotify(e) if e.window == x.win && Some(e.atom) == request_atom => {
                    if let Some(what) = x.take_string(e.atom) {
                        redraw = redraw.max(app.request(&what));
                    }
                }
                Event::FocusIn(_) => redraw = redraw.max(app.focused(true)),
                Event::FocusOut(_) => redraw = redraw.max(app.focused(false)),
                _ => {}
            }
        }
        let visible = mapped && !obscured;
        if visible != was_visible {
            was_visible = visible;
            app.visible(visible);
            if trace_on() {
                eprintln!("trace|visible|{visible}");
            }
            if visible {
                redraw = Redraw::Full;
            }
        }
        if app.wants_quit() {
            app.quit();
            return Ok(());
        }
        if app.take_raise() {
            let _ = x.activate();
        }
        if let Some(on) = app.take_fullscreen() {
            let _ = x.set_fullscreen(on);
        }
        if let Some(icons) = app.take_icon() {
            let _ = x.set_icon(&icons);
        }
        if let Some(t) = app.take_copy() {
            let offer = Offer::text(&x.ext(), &t);
            clip_text = t;
            let clipboard = x.atoms.clipboard;
            let _ = x.own_selection(clipboard, offer);
        }
        if app.take_paste() {
            let (clipboard, utf8) = (x.atoms.clipboard, x.atoms.utf8);
            text_paste = x
                .request_selection(clipboard, utf8, x11rb::CURRENT_TIME)
                .is_ok();
        }
        redraw = redraw.max(app.update(&mut x));
        // Further windows that need painting: whole, small, put at once.
        x.take_damaged(&mut damaged);
        for w in damaged.drain(..) {
            let Some(&s) = x.sub(w) else { continue };
            let mut scv = Canvas::new(s.w, s.h);
            let painted = {
                let mut f = Frame {
                    cv: &mut scv,
                    text: &mut text,
                    theme: &theme,
                };
                app.paint_window(w, &mut f)
            };
            if painted {
                x.put_canvas(w, &scv);
            }
        }
        if let Some((pos, gw, gh)) = app.take_geometry() {
            x.move_resize(pos, gw, gh);
        }
        let now = Instant::now();
        if reload.is_some_and(|t| now >= t) {
            reload = None;
            let new = theme::load(x.root_theme().as_deref());
            if new != theme {
                if new.font_path != theme.font_path || new.font_px != theme.font_px {
                    if let Ok(t) = Text::new(new.font_path.as_deref()) {
                        text = t;
                    }
                }
                theme = new;
                app.resize(w, h);
                let _ = x.set_icon(&(o.icon)(&theme.palette));
                if trace_on() {
                    eprintln!(
                        "trace|theme|{}|{:06x}",
                        theme.name, theme.palette.background
                    );
                }
                redraw = Redraw::Full;
            }
        }
        if app.next_tick().is_some_and(|t| now >= t) {
            redraw = redraw.max(app.tick());
        }
        if redraw != Redraw::None && (visible || !shown) {
            app.prepare(&mut text, &theme);
            if let Some((pos, gw, gh)) = app.take_geometry() {
                x.move_resize(pos, gw, gh);
            }
            dirty.clear();
            if redraw == Redraw::Full || !shown {
                app.full_redraw();
                dirty.push(Rect::new(0, 0, w, h));
                // Forget the partial list: everything is drawn.
                let mut scratch = std::mem::take(&mut tiles);
                app.dirty(&mut scratch);
                scratch.clear();
                tiles = scratch;
            } else {
                app.dirty(&mut dirty);
            }
            redraw = Redraw::None;
            tiles.clear();
            for r in &dirty {
                let r = r.intersect(&Rect::new(0, 0, w, h));
                X::tiles(r, &mut tiles);
            }
            let t_paint = Instant::now();
            let a0 = ALLOCS.load(std::sync::atomic::Ordering::Relaxed);
            let mut paint_us = 0u128;
            let mut paint_allocs = 0u64;
            let mut offset = 0usize;
            let mut syncs = 0;
            for t in &tiles {
                let px = (t.w * t.h).max(0) as usize;
                // Pack tiles into the shared segment; wait for the server
                // only when it is full.
                if x.has_shm() && offset + px > crate::x::TILE_PIXELS {
                    x.sync()?;
                    syncs += 1;
                    offset = 0;
                }
                let mut packed = if x.has_shm() {
                    x.canvas_at(offset)
                } else {
                    None
                };
                let cvr = packed.as_mut().unwrap_or(&mut cv);
                cvr.set_tile(*t);
                let tp = Instant::now();
                let ap = ALLOCS.load(std::sync::atomic::Ordering::Relaxed);
                {
                    let mut f = Frame {
                        cv: cvr,
                        text: &mut text,
                        theme: &theme,
                    };
                    app.paint(&mut f);
                }
                paint_us += tp.elapsed().as_micros();
                paint_allocs += ALLOCS.load(std::sync::atomic::Ordering::Relaxed) - ap;
                x.present(cvr, offset)?;
                offset += px;
                tiles_sent += 1;
            }
            if x.has_shm() && !tiles.is_empty() {
                x.sync()?;
                syncs += 1;
            }
            if trace_on() {
                eprintln!(
                    "trace|frame|tiles|{}|syncs|{syncs}|paint_us|{paint_us}|total_us|{}|paint_allocs|{paint_allocs}|allocs|{}",
                    tiles.len(),
                    t_paint.elapsed().as_micros(),
                    ALLOCS.load(std::sync::atomic::Ordering::Relaxed) - a0
                );
            }
            frames += 1;
            if app.title() != title {
                let _ = x.set_title(app.title());
                title.clear();
                title.push_str(app.title());
            }
            if !shown {
                shown = true;
                if crate::app::env_on("TIMING") {
                    eprintln!(
                        "{}: first frame after {:.1} ms",
                        crate::app::name(),
                        started.elapsed().as_secs_f64() * 1000.0
                    );
                }
            }
            continue;
        } else if !visible {
            redraw = Redraw::None;
        }
        if trace_on() && fps_at.elapsed() >= Duration::from_secs(1) {
            let a = ALLOCS.load(std::sync::atomic::Ordering::Relaxed);
            eprintln!(
                "trace|fps|{frames}|tiles|{tiles_sent}|allocs|{}",
                a - allocs_at
            );
            allocs_at = a;
            frames = 0;
            tiles_sent = 0;
            fps_at = Instant::now();
        }
        x.c.flush()?;
        let mut timeout: i32 = -1;
        let mut at = |t: Instant| {
            let ms = poll_ms(t.saturating_duration_since(Instant::now()));
            timeout = if timeout < 0 { ms } else { timeout.min(ms) };
        };
        if let Some(t) = reload {
            at(t);
        }
        if let Some(t) = app.next_tick() {
            at(t.max(Instant::now()));
        }
        let mut fds = [
            libc::pollfd {
                fd: xfd,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: wake,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: ino,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                // A negative descriptor is left out by poll().
                fd: app.wake_fd().unwrap_or(-1),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        if fds[1].revents & libc::POLLIN != 0 {
            drain(wake);
            redraw = redraw.max(app.poll());
        }
        if fds[3].revents & libc::POLLIN != 0 {
            redraw = redraw.max(app.fd_ready());
        }
        if ino >= 0 && fds[2].revents & libc::POLLIN != 0 {
            drain(ino);
            watch(ino, &o.watch);
            reload = Some(Instant::now() + Duration::from_millis(150));
            redraw = redraw.max(app.files_changed());
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn scaled_geometry_keeps_the_centre_and_the_screen() {
        let g = super::scaled_geometry;
        // Scale 1: exactly what the app asked for.
        assert_eq!(
            g((800, 600), (400, 300), (560, 240), (1920, 1080), 1.0),
            ((800, 600), (400, 300), (560, 240))
        );
        // Scale 2 on a 4K screen: twice the size, the same centre.
        assert_eq!(
            g((800, 600), (400, 300), (1520, 780), (3840, 2160), 2.0),
            ((1600, 1200), (800, 600), (1120, 480))
        );
        // Too far right or up for the bigger window: pulled back on screen.
        assert_eq!(
            g((400, 300), (0, 0), (3600, -10), (3840, 2160), 1.5),
            ((600, 450), (0, 0), (3240, 0))
        );
        // Bigger than the screen: centred where it was, not clamped.
        assert_eq!(
            g((1000, 800), (0, 0), (0, 0), (1280, 800), 2.0).0,
            (2000, 1600)
        );
    }

    use super::*;

    #[test]
    fn poll_timeout_rounds_up_so_the_loop_does_not_spin() {
        assert_eq!(poll_ms(Duration::ZERO), 0);
        assert_eq!(poll_ms(Duration::from_nanos(1)), 1);
        assert_eq!(poll_ms(Duration::from_micros(999)), 1);
        assert_eq!(poll_ms(Duration::from_millis(1)), 1);
        assert_eq!(poll_ms(Duration::from_micros(1001)), 2);
        assert_eq!(poll_ms(Duration::from_millis(150)), 150);
        assert_eq!(poll_ms(Duration::from_secs(u64::MAX)), i32::MAX);
    }
}
