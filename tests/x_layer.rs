//! The X layer against a real X server: drag and drop between two windows,
//! selections with INCR (also with xclip), a fake system tray, and further
//! windows run by the shell. They need a private display and run only when
//! NIRUKIT_XVFB is set (tools/xvfb-tests.sh starts Xvfb and sets it):
//!
//!     tools/xvfb-tests.sh 80
use nirukit::canvas::Rect;
use nirukit::clip::{parse_uri_list, Offer, Recv};
use nirukit::shell::{self, App, Frame, KeyEv, Mouse, Redraw};
use nirukit::text::Text;
use nirukit::theme::Theme;
use nirukit::tray::{Tray, TrayEv};
use nirukit::x::{Kind, Spec, SubKind, SubSpec, X};
use nirukit::xdnd::{DropEv, Over, Released, Source, SourceEv, Target};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

fn on() -> bool {
    let on = std::env::var_os("NIRUKIT_XVFB").is_some();
    if !on {
        eprintln!("skipped: NIRUKIT_XVFB is not set (tools/xvfb-tests.sh)");
    }
    on
}

fn open(title: &str, pos: (i32, i32), size: (u16, u16)) -> X {
    let x = X::open(&Spec {
        pos,
        size,
        min: (1, 1),
        title,
        class: "nirukit-test",
        kind: Kind::Normal,
    })
    .expect("open a window");
    x.map().unwrap();
    x
}

/// Events until `f` says done (or panic after 10 s).
fn pump(x: &mut X, mut f: impl FnMut(&mut X, Event) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        x.c.flush().unwrap();
        while let Some(ev) = x.c.poll_for_event().unwrap() {
            if f(x, ev) {
                return;
            }
        }
        assert!(Instant::now() < end, "timed out waiting for X events");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn atom(c: &impl Connection, name: &str) -> Atom {
    c.intern_atom(false, name.as_bytes())
        .unwrap()
        .reply()
        .unwrap()
        .atom
}

fn pixel(c: &impl Connection, win: Window, x: i16, y: i16) -> u32 {
    let r = c
        .get_image(ImageFormat::Z_PIXMAP, win, x, y, 1, 1, !0)
        .unwrap()
        .reply()
        .unwrap();
    u32::from_ne_bytes([r.data[0], r.data[1], r.data[2], r.data[3]]) & 0xffffff
}

#[test]
fn xdnd_between_two_windows_of_one_program() {
    if !on() {
        return;
    }
    let mut x = open("drag from", (0, 0), (200, 150));
    let sub = x
        .open_sub(&SubSpec {
            kind: SubKind::Normal,
            pos: (300, 0),
            size: (200, 150),
            title: "drop on",
        })
        .unwrap();
    x.show_sub(sub, Some((300, 0)), None);
    x.set_xdnd_aware(sub).unwrap();
    let main = x.win;
    let mut mapped = (false, false);
    pump(&mut x, |x, ev| {
        if let Event::MapNotify(e) = &ev {
            if e.window == main {
                mapped.0 = true;
            }
        }
        x.sub_event(&ev);
        mapped.1 = x.sub(sub).is_some_and(|s| s.mapped);
        mapped.0 && mapped.1
    });
    let a = x.ext();
    let files = vec![
        PathBuf::from("/tmp/a b.txt"),
        PathBuf::from("/home/u/Bilder/ö#1.png"),
    ];
    let mut src = Source::start(
        &mut x,
        main,
        &[a.uri_list, a.utf8],
        Offer::files(&a, &files, false),
        &[],
    );
    // Over the main window: not aware, nothing there.
    assert_eq!(src.motion(&mut x, 50, 50, a.xdnd_copy), Over::Nothing);
    assert_eq!(src.motion(&mut x, 360, 70, a.xdnd_copy), Over::Other(sub));
    let mut tgt = Target::new();
    let mut got: Option<Vec<PathBuf>> = None;
    let mut seen = Vec::new();
    pump(&mut x, |x, ev| {
        if let Some(d) = tgt.handle(x, &ev) {
            seen.push(
                format!("{d:?}")
                    .split([' ', '{'])
                    .next()
                    .unwrap()
                    .to_string(),
            );
            match d {
                DropEv::Enter { win } => {
                    assert_eq!(win, sub);
                    assert!(tgt.offers(a.uri_list));
                    assert!(tgt.offers(a.utf8));
                }
                DropEv::Position {
                    win,
                    x: wx,
                    y: wy,
                    action,
                    ..
                } => {
                    assert_eq!((win, wx, wy, action), (sub, 60, 70, a.xdnd_copy));
                    tgt.status(x, true, true, action);
                }
                DropEv::Drop { time } => tgt.fetch(x, a.uri_list, time),
                DropEv::Data { target, data } => {
                    assert_eq!(target, a.uri_list);
                    let (paths, cut) = parse_uri_list(&data.unwrap());
                    assert!(!cut);
                    got = Some(paths);
                    tgt.finish(x, true, a.xdnd_copy);
                }
                DropEv::Leave => panic!("left without a drop"),
            }
            return false;
        }
        if let Some(s) = src.handle(x, &ev) {
            match s {
                SourceEv::Status { accept, action } => {
                    assert!(accept);
                    assert_eq!(action, a.xdnd_copy);
                    assert_eq!(src.release(x), Released::Dropped(sub));
                }
                SourceEv::Finished { ok, action } => {
                    assert!(ok);
                    assert_eq!(action, a.xdnd_copy);
                    return true;
                }
            }
            return false;
        }
        if let Event::SelectionRequest(e) = ev {
            assert_eq!(e.selection, a.xdnd_selection);
            assert!(x.serve(&e));
        }
        false
    });
    assert_eq!(got, Some(files));
    assert_eq!(seen, ["Enter", "Position", "Drop", "Data"]);
    // Served until finished, not after.
    assert!(x.offer(a.xdnd_selection).is_none());
}

#[test]
fn xdnd_large_drop_over_incr_between_own_windows() {
    if !on() {
        return;
    }
    let mut x = open("big from", (0, 500), (100, 100));
    let main = x.win;
    // A pop-up as the drop target: no property events of its own.
    let sub = x
        .open_sub(&SubSpec {
            kind: SubKind::Popup,
            pos: (150, 500),
            size: (100, 100),
            title: "",
        })
        .unwrap();
    x.show_sub(sub, Some((150, 500)), Some((100, 100)));
    x.set_xdnd_aware(sub).unwrap();
    x.sync().unwrap();
    x.set_incr_above(Some(4096));
    let a = x.ext();
    let octet = x.atom("application/octet-stream");
    let body: Vec<u8> = (0..1_000_003u32).map(|i| (i % 251) as u8).collect();
    let mut offer = Offer::new();
    offer.add(octet, octet, body.clone());
    let mut src = Source::start(&mut x, main, &[octet], offer, &[]);
    assert_eq!(src.motion(&mut x, 170, 520, a.xdnd_copy), Over::Other(sub));
    let mut tgt = Target::new();
    let mut got = None;
    pump(&mut x, |x, ev| {
        if x.serve_incr(&ev) {
            return false;
        }
        match tgt.handle(x, &ev) {
            Some(DropEv::Position { action, .. }) => tgt.status(x, true, false, action),
            Some(DropEv::Drop { time }) => tgt.fetch(x, octet, time),
            Some(DropEv::Data { data, .. }) => {
                got = data;
                tgt.finish(x, true, a.xdnd_copy);
            }
            _ => {}
        }
        match src.handle(x, &ev) {
            Some(SourceEv::Status { .. }) => {
                src.release(x);
            }
            Some(SourceEv::Finished { ok, .. }) => return ok,
            None => {}
        }
        if let Event::SelectionRequest(e) = ev {
            assert!(x.serve(&e));
        }
        false
    });
    assert!(got == Some(body));
    assert_eq!(x.incr_sending(), 0);
    // The pop-up's own events are as they were, with property changes.
    let m =
        x.c.get_window_attributes(sub)
            .unwrap()
            .reply()
            .unwrap()
            .your_event_mask;
    assert!(m.contains(EventMask::BUTTON_PRESS | EventMask::KEY_PRESS | EventMask::PROPERTY_CHANGE));
}

#[test]
fn xdnd_refusal_and_cancel() {
    if !on() {
        return;
    }
    let mut x = open("refuse", (0, 200), (100, 100));
    let main = x.win;
    let sub = x
        .open_sub(&SubSpec {
            kind: SubKind::Normal,
            pos: (150, 200),
            size: (100, 100),
            title: "no",
        })
        .unwrap();
    x.show_sub(sub, Some((150, 200)), None);
    x.set_xdnd_aware(sub).unwrap();
    pump(&mut x, |x, ev| {
        x.sub_event(&ev);
        x.sub(sub).is_some_and(|s| s.mapped)
    });
    x.sync().unwrap();
    let a = x.ext();
    let mut src = Source::start(&mut x, main, &[a.utf8], Offer::text(&a, "hej"), &[]);
    assert_eq!(src.motion(&mut x, 160, 210, a.xdnd_move), Over::Other(sub));
    let mut tgt = Target::new();
    pump(&mut x, |x, ev| {
        let mut leave = false;
        match tgt.handle(x, &ev) {
            Some(DropEv::Position { action, .. }) => {
                assert_eq!(action, a.xdnd_move);
                assert!(!tgt.offers(a.uri_list));
                tgt.status(x, false, false, 0);
                return false;
            }
            Some(DropEv::Leave) => leave = true,
            _ => {}
        }
        if let Some(SourceEv::Status { accept, .. }) = src.handle(x, &ev) {
            assert!(!accept);
            assert_eq!(src.release(x), Released::Refused);
            return false;
        }
        // The refused drop says goodbye.
        leave
    });
    assert!(x.offer(a.xdnd_selection).is_none());
    // A window the app handles itself gets no XDND messages.
    let mut src = Source::start(&mut x, main, &[a.utf8], Offer::text(&a, "x"), &[sub]);
    assert_eq!(
        src.motion(&mut x, 160, 210, a.xdnd_copy),
        Over::Internal(sub)
    );
    assert_eq!(src.release(&mut x), Released::Internal(sub));
    let mut src = Source::start(&mut x, main, &[a.utf8], Offer::text(&a, "x"), &[]);
    src.motion(&mut x, 160, 210, a.xdnd_copy);
    src.cancel(&mut x);
    assert!(!src.active());
}

/// A selection owner in its own thread and connection, serving `offer`
/// built by `make` on selection `sel` until told to stop.
fn owner(
    sel: &'static str,
    make: fn(&mut X) -> Offer,
    incr_above: Option<usize>,
) -> (std::sync::mpsc::Sender<()>, std::thread::JoinHandle<usize>) {
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<()>();
    let h = std::thread::spawn(move || {
        let mut x = open("owner", (600, 0), (50, 50));
        x.set_incr_above(incr_above);
        let s = atom(&x.c, sel);
        let offer = make(&mut x);
        x.own_selection(s, offer).unwrap();
        assert!(x.owns(s));
        ready_tx.send(()).unwrap();
        let mut incr_seen = 0;
        loop {
            if stop_rx.try_recv().is_ok() {
                return incr_seen;
            }
            while let Some(ev) = x.c.poll_for_event().unwrap() {
                if x.serve_incr(&ev) {
                    continue;
                }
                if let Event::SelectionRequest(e) = ev {
                    assert!(x.serve(&e) || e.selection != s);
                    incr_seen = incr_seen.max(x.incr_sending());
                }
            }
            x.c.flush().unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    ready_rx.recv().unwrap();
    (stop_tx, h)
}

/// Ask `sel` for `target`: (data, INCR pieces read).
fn ask(x: &mut X, sel: Atom, target: Atom) -> (Option<Vec<u8>>, usize) {
    x.request_selection(sel, target, x11rb::CURRENT_TIME)
        .unwrap();
    let mut pieces = 0;
    let mut out = None;
    pump(x, |x, ev| match x.receive(&ev, None) {
        Some(Recv::Pending) => {
            pieces += 1;
            false
        }
        Some(Recv::Done(r)) => {
            assert_eq!(r.target, target);
            out = Some(r.data);
            true
        }
        None => false,
    });
    (out.unwrap(), pieces)
}

fn big() -> Vec<u8> {
    // 20 MiB: more than one request (16 MiB with BIG-REQUESTS).
    (0..20 * 1024 * 1024u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
        .collect()
}

#[test]
fn selection_round_trip_with_incr() {
    if !on() {
        return;
    }
    let (stop, h) = owner(
        "NIRUKIT_TEST_A",
        |x| {
            let a = x.ext();
            let mut o = Offer::files(&a, &[PathBuf::from("/a b"), PathBuf::from("/c/ä")], true);
            o.add(a.png, a.png, big());
            o
        },
        None,
    );
    let mut x = open("asker", (700, 0), (50, 50));
    let a = x.ext();
    let sel = atom(&x.c, "NIRUKIT_TEST_A");
    let (t, _) = ask(&mut x, sel, a.targets);
    let t: Vec<u32> = t
        .unwrap()
        .chunks(4)
        .map(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let string: Atom = AtomEnum::STRING.into();
    assert_eq!(
        t,
        vec![a.targets, a.gnome_copied, a.uri_list, a.utf8, string, a.png]
    );
    let (g, pieces) = ask(&mut x, sel, a.gnome_copied);
    assert_eq!(pieces, 0);
    assert_eq!(
        g.as_deref(),
        Some(&b"cut\nfile:///a%20b\nfile:///c/%C3%A4"[..])
    );
    let (u, _) = ask(&mut x, sel, a.uri_list);
    assert_eq!(
        parse_uri_list(&u.unwrap()),
        (vec![PathBuf::from("/a b"), PathBuf::from("/c/ä")], false)
    );
    let (s, _) = ask(&mut x, sel, a.utf8);
    assert_eq!(s.as_deref(), Some(&b"/a b\n/c/\xc3\xa4"[..]));
    let t0 = Instant::now();
    let (p, pieces) = ask(&mut x, sel, a.png);
    let p = p.unwrap();
    eprintln!(
        "20 MiB image/png in {} INCR pieces, {:.0} ms",
        pieces,
        t0.elapsed().as_secs_f64() * 1000.0
    );
    assert!(pieces > 1, "large data goes with INCR");
    assert_eq!(p.len(), 20 * 1024 * 1024);
    assert!(p == big());
    // A target that is not offered is refused.
    let (n, _) = ask(&mut x, sel, a.xdnd_copy);
    assert!(n.is_none());
    stop.send(()).unwrap();
    assert!(h.join().unwrap() >= 1);
}

#[test]
fn small_incr_pieces() {
    if !on() {
        return;
    }
    // INCR with a low threshold: many pieces, ends exactly.
    let (stop, h) = owner(
        "NIRUKIT_TEST_B",
        |x| {
            let a = x.ext();
            Offer::text(&a, &"0123456789".repeat(100_000))
        },
        Some(1000),
    );
    let mut x = open("asker b", (700, 100), (50, 50));
    let a = x.ext();
    let sel = atom(&x.c, "NIRUKIT_TEST_B");
    let (d, pieces) = ask(&mut x, sel, a.utf8);
    assert_eq!(d.unwrap(), "0123456789".repeat(100_000).into_bytes());
    assert!(pieces >= 1);
    stop.send(()).unwrap();
    h.join().unwrap();
}

fn have(cmd: &str) -> bool {
    std::process::Command::new("sh")
        .args(["-c", &format!("command -v {cmd} >/dev/null")])
        .status()
        .is_ok_and(|s| s.success())
}

#[test]
fn incr_with_xclip_both_ways() {
    if !on() || !have("xclip") {
        return;
    }
    let sel_name = "CLIPBOARD";
    // We serve, xclip reads.
    let (stop, h) = owner(
        sel_name,
        |x| {
            let a = x.ext();
            Offer::png(&a, big())
        },
        None,
    );
    let out = std::process::Command::new("xclip")
        .args(["-selection", "clipboard", "-t", "image/png", "-o"])
        .output()
        .unwrap();
    stop.send(()).unwrap();
    h.join().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout.len(), 20 * 1024 * 1024);
    assert!(out.stdout == big());
    // xclip serves, we read.
    let dir = std::env::temp_dir().join(format!("nirukit-xclip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("big.png");
    std::fs::write(&f, big()).unwrap();
    let mut child = std::process::Command::new("xclip")
        .args(["-selection", "clipboard", "-t", "image/png", "-i", "-quiet"])
        .arg(&f)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut x = open("xclip reader", (700, 200), (50, 50));
    let a = x.ext();
    let end = Instant::now() + Duration::from_secs(5);
    while x
        .c
        .get_selection_owner(a.clipboard)
        .unwrap()
        .reply()
        .unwrap()
        .owner
        == x11rb::NONE
        || x.owns(a.clipboard)
    {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(200));
    let (d, pieces) = ask(&mut x, a.clipboard, a.png);
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
    let d = d.unwrap();
    eprintln!("read 20 MiB from xclip in {pieces} INCR pieces");
    assert_eq!(d.len(), 20 * 1024 * 1024);
    assert!(d == big());
    assert!(pieces > 1);
}

#[test]
fn tray_docks_in_a_fake_tray() {
    if !on() {
        return;
    }
    let mut x = open("tray app", (0, 400), (100, 50));
    let mut tray = Tray::new(&mut x, "tray test").unwrap();
    // No tray yet.
    assert!(!tray.dock(&mut x));
    let a = x.ext();
    // The fake tray: a window that owns _NET_SYSTEM_TRAY_Sn and says so.
    let (m, screen) = x11rb::connect(None).unwrap();
    let root = m.setup().roots[screen].root;
    let mw = m.generate_id().unwrap();
    m.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        mw,
        root,
        500,
        400,
        100,
        30,
        0,
        WindowClass::INPUT_OUTPUT,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new()
            .background_pixel(0)
            .event_mask(EventMask::SUBSTRUCTURE_NOTIFY),
    )
    .unwrap();
    m.map_window(mw).unwrap();
    let sel = atom(&m, &format!("_NET_SYSTEM_TRAY_S{screen}"));
    let opcode = atom(&m, "_NET_SYSTEM_TRAY_OPCODE");
    let manager = atom(&m, "MANAGER");
    assert_eq!(sel, a.tray_selection);
    m.set_selection_owner(mw, sel, x11rb::CURRENT_TIME).unwrap();
    m.send_event(
        false,
        root,
        EventMask::STRUCTURE_NOTIFY,
        ClientMessageEvent::new(32, root, manager, [0, sel, mw, 0, 0]),
    )
    .unwrap();
    m.flush().unwrap();
    // The app hears the tray start and asks it to dock the icon.
    pump(&mut x, |x, ev| tray.handle(x, &ev) == Some(TrayEv::Docked));
    assert!(tray.docked);
    let end = Instant::now() + Duration::from_secs(5);
    let icon = loop {
        if let Some(Event::ClientMessage(e)) = m.poll_for_event().unwrap() {
            if e.type_ == opcode {
                let d = e.data.as_data32();
                assert_eq!(d[1], nirukit::tray::REQUEST_DOCK);
                break d[2];
            }
        }
        assert!(Instant::now() < end, "no dock request");
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(icon, tray.win);
    // Embed it as trays do: save set, reparent, size, map.
    m.change_save_set(SetMode::INSERT, icon).unwrap();
    m.reparent_window(icon, mw, 4, 3).unwrap();
    m.configure_window(icon, &ConfigureWindowAux::new().width(24).height(24))
        .unwrap();
    m.map_window(icon).unwrap();
    m.flush().unwrap();
    let mut paints = 0;
    pump(&mut x, |x, ev| {
        if tray.handle(x, &ev) == Some(TrayEv::Paint) {
            paints += 1;
        }
        x.sub(tray.win).is_some_and(|s| s.mapped && s.w == 24)
    });
    assert!(paints >= 1);
    assert_eq!(tray.size(&x), (24, 24));
    tray.set_tooltip(&x, "tray test: idle");
    tray.paint(&mut x, |cv| {
        let (w, h) = (cv.tile.w, cv.tile.h);
        cv.fill(Rect::new(0, 0, w, h), 0x102030);
        cv.fill(Rect::new(w / 2 - 2, h / 2 - 2, 4, 4), 0xff8800);
    });
    x.sync().unwrap();
    assert_eq!(pixel(&m, mw, 4 + 12, 3 + 12), 0xff8800);
    assert_eq!(pixel(&m, mw, 4 + 1, 3 + 1), 0x102030);
    // A click on the icon, with its root position.
    let press = ButtonPressEvent {
        response_type: BUTTON_PRESS_EVENT,
        detail: 3,
        sequence: 0,
        time: 0,
        root,
        event: icon,
        child: x11rb::NONE,
        root_x: 517,
        root_y: 410,
        event_x: 13,
        event_y: 7,
        state: KeyButMask::default(),
        same_screen: true,
    };
    m.send_event(false, icon, EventMask::BUTTON_PRESS, press)
        .unwrap();
    m.flush().unwrap();
    pump(&mut x, |x, ev| {
        tray.handle(x, &ev)
            == Some(TrayEv::Click {
                button: 3,
                x: 517,
                y: 410,
            })
    });
    // The tray goes away: the icon comes back to the root, undocked.
    let _ = mw;
    // (It exits: its save set brings the icon back.)
    m.flush().unwrap();
    drop(m);
    pump(&mut x, |x, ev| {
        tray.handle(x, &ev) == Some(TrayEv::Undocked)
    });
    assert!(!tray.docked);
}

/// A shell app with a pop-up and a second window.
struct Multi {
    popup: u32,
    second: u32,
    stage: u32,
    main_presses: u32,
    sub_presses: Vec<(u32, i32, i32)>,
    painted: Vec<u32>,
    checked: Option<(u32, u32)>,
    quit: bool,
    started: Instant,
}

impl App for Multi {
    fn paint(&mut self, f: &mut Frame) {
        let t = f.cv.tile;
        f.cv.fill(t, 0x223344);
    }
    fn dirty(&mut self, _out: &mut Vec<Rect>) {}
    fn resize(&mut self, _w: i32, _h: i32) {}
    fn prepare(&mut self, _text: &mut Text, _theme: &Theme) {}
    fn key(&mut self, _k: &KeyEv) -> Redraw {
        Redraw::None
    }
    fn mouse(&mut self, m: Mouse) -> Redraw {
        if let Mouse::Press { .. } = m {
            self.main_presses += 1;
        }
        Redraw::None
    }
    fn poll(&mut self) -> Redraw {
        Redraw::None
    }
    fn next_tick(&self) -> Option<Instant> {
        Some(Instant::now() + Duration::from_millis(5))
    }
    fn tick(&mut self) -> Redraw {
        assert!(self.started.elapsed() < Duration::from_secs(10), "stuck");
        Redraw::None
    }
    fn visible(&mut self, _v: bool) {}
    fn title(&self) -> &str {
        "multi"
    }
    fn wants_quit(&self) -> bool {
        self.quit
    }
    fn sub_mouse(&mut self, win: u32, m: Mouse) -> Redraw {
        if let Mouse::Press { x, y, .. } = m {
            self.sub_presses.push((win, x, y));
        }
        Redraw::None
    }
    fn paint_window(&mut self, win: u32, f: &mut Frame) -> bool {
        let t = f.cv.tile;
        f.cv.fill(
            t,
            if win == self.popup {
                0x00ff00
            } else {
                0x0000ff
            },
        );
        self.painted.push(win);
        true
    }
    fn update(&mut self, x: &mut X) -> Redraw {
        match self.stage {
            0 => {
                self.popup = x
                    .open_sub(&SubSpec {
                        kind: SubKind::Popup,
                        pos: (0, 0),
                        size: (1, 1),
                        title: "",
                    })
                    .unwrap();
                self.second = x
                    .open_sub(&SubSpec {
                        kind: SubKind::Normal,
                        pos: (400, 300),
                        size: (120, 80),
                        title: "second",
                    })
                    .unwrap();
                x.show_sub(self.popup, Some((250, 250)), Some((60, 40)));
                x.show_sub(self.second, Some((400, 300)), None);
                self.stage = 1;
            }
            1 if self.painted.contains(&self.popup) && self.painted.contains(&self.second) => {
                x.sync().unwrap();
                self.checked = Some((
                    pixel(&x.c, self.popup, 30, 20),
                    pixel(&x.c, self.second, 60, 40),
                ));
                // A click in the pop-up goes to sub_mouse, not mouse.
                let press = ButtonPressEvent {
                    response_type: BUTTON_PRESS_EVENT,
                    detail: 1,
                    sequence: 0,
                    time: 0,
                    root: x.root,
                    event: self.popup,
                    child: x11rb::NONE,
                    root_x: 255,
                    root_y: 256,
                    event_x: 5,
                    event_y: 6,
                    state: KeyButMask::default(),
                    same_screen: true,
                };
                x.c.send_event(false, self.popup, EventMask::BUTTON_PRESS, press)
                    .unwrap();
                self.stage = 2;
            }
            2 if !self.sub_presses.is_empty() => {
                // Hidden: damage is not painted.
                x.hide_sub(self.popup);
                x.damage(self.popup);
                self.painted.clear();
                self.stage = 3;
            }
            3 => {
                self.stage = 4;
            }
            4 => self.quit = true,
            _ => {}
        }
        Redraw::None
    }
}

#[test]
fn shell_paints_further_windows() {
    if !on() {
        return;
    }
    nirukit::app::init("nirukit-test");
    let mut app = Multi {
        popup: 0,
        second: 0,
        stage: 0,
        main_presses: 0,
        sub_presses: Vec::new(),
        painted: Vec::new(),
        checked: None,
        quit: false,
        started: Instant::now(),
    };
    let opts = shell::Opts {
        title: "multi",
        class: "nirukit-test",
        size: (200, 150),
        pos: (0, 0),
        min: (1, 1),
        kind: Kind::Normal,
        icon: |_| Vec::new(),
        watch: Vec::new(),
        claim: None,
        conn: None,
    };
    shell::run(&mut app, opts, Instant::now()).unwrap();
    assert_eq!(app.checked, Some((0x00ff00, 0x0000ff)));
    assert_eq!(app.sub_presses, vec![(app.popup, 5, 6)]);
    assert_eq!(app.main_presses, 0);
    assert!(app.painted.is_empty());
}

/// A shell app that records the sizes it is told and the window's
/// geometry, then quits.
struct Sized {
    logical: bool,
    resizes: Vec<(i32, i32)>,
    scale_at_open: f32,
    geometry: Option<(u16, u16)>,
    quit: bool,
}

impl App for Sized {
    fn paint(&mut self, f: &mut Frame) {
        let t = f.cv.tile;
        f.cv.fill(t, 0x223344);
    }
    fn dirty(&mut self, _out: &mut Vec<Rect>) {}
    fn resize(&mut self, w: i32, h: i32) {
        self.resizes.push((w, h));
    }
    fn prepare(&mut self, _text: &mut Text, _theme: &Theme) {}
    fn key(&mut self, _k: &KeyEv) -> Redraw {
        Redraw::None
    }
    fn mouse(&mut self, _m: Mouse) -> Redraw {
        Redraw::None
    }
    fn poll(&mut self) -> Redraw {
        Redraw::None
    }
    fn next_tick(&self) -> Option<Instant> {
        Some(Instant::now() + Duration::from_millis(5))
    }
    fn tick(&mut self) -> Redraw {
        Redraw::None
    }
    fn visible(&mut self, _v: bool) {}
    fn title(&self) -> &str {
        "sized"
    }
    fn wants_quit(&self) -> bool {
        self.quit
    }
    fn logical_size(&self) -> bool {
        self.logical
    }
    fn opened(&mut self, _x: &mut X) {
        self.scale_at_open = nirukit::look::scale();
    }
    fn update(&mut self, x: &mut X) -> Redraw {
        if self.geometry.is_none() {
            let g = x.c.get_geometry(x.win).unwrap().reply().unwrap();
            self.geometry = Some((g.width, g.height));
        } else {
            self.quit = true;
        }
        Redraw::None
    }
}

fn sized_run(logical: bool) -> Sized {
    let mut app = Sized {
        logical,
        resizes: Vec::new(),
        scale_at_open: 0.0,
        geometry: None,
        quit: false,
    };
    let opts = shell::Opts {
        title: "sized",
        class: "nirukit-test",
        size: (200, 150),
        pos: (100, 100),
        min: (50, 40),
        kind: Kind::Normal,
        icon: |_| Vec::new(),
        watch: Vec::new(),
        claim: None,
        conn: None,
    };
    shell::run(&mut app, opts, Instant::now()).unwrap();
    app
}

#[test]
fn shell_reads_the_scale_before_the_window_exists() {
    if !on() {
        return;
    }
    nirukit::app::init("nirukit-test");
    std::env::set_var("NIRU_UI_SCALE", "2");
    let logical = sized_run(true);
    let device = sized_run(false);
    std::env::remove_var("NIRU_UI_SCALE");
    nirukit::look::set_scale(1.0);
    // The scale is known when the window is opened ...
    assert_eq!(logical.scale_at_open, 2.0);
    assert_eq!(device.scale_at_open, 2.0);
    // ... and logical sizes are created scaled: the first size the app is
    // told is the window's, with no resize after it.
    assert_eq!(logical.geometry, Some((400, 300)));
    assert_eq!(logical.resizes, vec![(400, 300)]);
    // Device pixels stay as they were.
    assert_eq!(device.geometry, Some((200, 150)));
    assert_eq!(device.resizes, vec![(200, 150)]);
}
