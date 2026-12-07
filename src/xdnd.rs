//! Drag and drop between programs (XDND version 5), both ways, as NIRUFM,
//! NIRUPRODRIVE and NIRUEDITVIEW have done it with real file managers,
//! browsers and desktops:
//!
//! - [`Msg`]: the six XDND client messages, decoded and encoded.
//! - [`Target`]: a window that takes drops ([`X::set_xdnd_aware`]); the
//!   app says per position whether it would take the drop and with which
//!   action, then fetches the data and finishes.
//! - [`Source`]: a drag out of a window: the drop target under the
//!   pointer, enter, position and leave, the drop, and the data served
//!   from an [`Offer`] on `XdndSelection` (INCR for large data).
//! - [`Label`] and [`label_canvas`]: the small window beside the pointer
//!   that says what a drag carries and what a drop would do.
use crate::canvas::{Canvas, Rect};
use crate::clip::{Offer, Recv};
use crate::text::{Size, Text};
use crate::x::{Ext, Res, SubKind, SubSpec, X};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

/// The XDND version spoken (and set in `XdndAware`).
pub const VERSION: u32 = 5;

/// An XDND client message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Msg {
    /// The pointer came over the target. `more`: the source has more
    /// than three types in `XdndTypeList`.
    Enter {
        source: Window,
        version: u32,
        more: bool,
        types: [Atom; 3],
    },
    /// The pointer moved (root coordinates) with the action the source
    /// asks for.
    Position {
        source: Window,
        root: (i16, i16),
        time: u32,
        action: Atom,
    },
    /// The target's answer: would it take the drop, should positions keep
    /// coming even inside `rect`, and with which action.
    Status {
        target: Window,
        accept: bool,
        want_positions: bool,
        rect: (i16, i16, u16, u16),
        action: Atom,
    },
    Leave {
        source: Window,
    },
    Drop {
        source: Window,
        time: u32,
    },
    /// The target is done with the drop.
    Finished {
        target: Window,
        ok: bool,
        action: Atom,
    },
}

impl Msg {
    /// A client message of type `kind` with `d` as its data, if XDND.
    pub fn decode(a: &Ext, kind: Atom, d: [u32; 5]) -> Option<Msg> {
        if kind == 0 {
            return None;
        }
        Some(if kind == a.xdnd_enter {
            Msg::Enter {
                source: d[0],
                version: d[1] >> 24,
                more: d[1] & 1 == 1,
                types: [d[2], d[3], d[4]],
            }
        } else if kind == a.xdnd_position {
            Msg::Position {
                source: d[0],
                root: ((d[2] >> 16) as i16, (d[2] & 0xffff) as i16),
                time: d[3],
                action: d[4],
            }
        } else if kind == a.xdnd_status {
            Msg::Status {
                target: d[0],
                accept: d[1] & 1 == 1,
                want_positions: d[1] & 2 == 2,
                rect: (
                    (d[2] >> 16) as i16,
                    (d[2] & 0xffff) as i16,
                    (d[3] >> 16) as u16,
                    (d[3] & 0xffff) as u16,
                ),
                action: d[4],
            }
        } else if kind == a.xdnd_leave {
            Msg::Leave { source: d[0] }
        } else if kind == a.xdnd_drop {
            Msg::Drop {
                source: d[0],
                time: d[2],
            }
        } else if kind == a.xdnd_finished {
            Msg::Finished {
                target: d[0],
                ok: d[1] & 1 == 1,
                action: d[2],
            }
        } else {
            return None;
        })
    }

    /// The message type and data.
    pub fn encode(&self, a: &Ext) -> (Atom, [u32; 5]) {
        let xy = |x: i16, y: i16| ((x as u16 as u32) << 16) | y as u16 as u32;
        match *self {
            Msg::Enter {
                source,
                version,
                more,
                types,
            } => (
                a.xdnd_enter,
                [
                    source,
                    (version << 24) | u32::from(more),
                    types[0],
                    types[1],
                    types[2],
                ],
            ),
            Msg::Position {
                source,
                root,
                time,
                action,
            } => (
                a.xdnd_position,
                [source, 0, xy(root.0, root.1), time, action],
            ),
            Msg::Status {
                target,
                accept,
                want_positions,
                rect,
                action,
            } => (
                a.xdnd_status,
                [
                    target,
                    u32::from(accept) | (u32::from(want_positions) << 1),
                    xy(rect.0, rect.1),
                    ((rect.2 as u32) << 16) | rect.3 as u32,
                    action,
                ],
            ),
            Msg::Leave { source } => (a.xdnd_leave, [source, 0, 0, 0, 0]),
            Msg::Drop { source, time } => (a.xdnd_drop, [source, 0, time, 0, 0]),
            Msg::Finished { target, ok, action } => {
                (a.xdnd_finished, [target, u32::from(ok), action, 0, 0])
            }
        }
    }
}

impl X {
    /// Mark `win` as taking drops (`XdndAware`, version 5).
    pub fn set_xdnd_aware(&mut self, win: Window) -> Res<()> {
        let a = self.ext().xdnd_aware;
        self.c
            .change_property32(PropMode::REPLACE, win, a, AtomEnum::ATOM, &[VERSION])?;
        Ok(())
    }

    /// Send an XDND message to window `to`.
    pub fn send_xdnd(&mut self, to: Window, m: &Msg) {
        let (kind, data) = m.encode(&self.ext());
        let ev = ClientMessageEvent::new(32, to, kind, data);
        let _ = self.c.send_event(false, to, EventMask::NO_EVENT, ev);
        let _ = self.c.flush();
    }

    /// The XDND message in a client message event, if it is one.
    pub fn xdnd_msg(&mut self, ev: &Event) -> Option<(Window, Msg)> {
        let Event::ClientMessage(e) = ev else {
            return None;
        };
        if e.format != 32 {
            return None;
        }
        Msg::decode(&self.ext(), e.type_, e.data.as_data32()).map(|m| (e.window, m))
    }

    /// The XDND-aware window under a root position and its version (at
    /// most 5): the top-level window or one of its children, as NIRUFM
    /// has always looked for it.
    pub fn xdnd_target(&mut self, x: i16, y: i16) -> Option<(Window, u32)> {
        let aware = self.ext().xdnd_aware;
        let mut w = self.root;
        for _ in 0..16 {
            let r = self
                .c
                .translate_coordinates(self.root, w, x, y)
                .ok()?
                .reply()
                .ok()?;
            if r.child == x11rb::NONE {
                return None;
            }
            w = r.child;
            let v = self
                .c
                .get_property(false, w, aware, AtomEnum::ATOM, 0, 1)
                .ok()
                .and_then(|c| c.reply().ok())
                .and_then(|r| r.value32().and_then(|mut v| v.next()));
            if let Some(v) = v {
                return Some((w, v.min(VERSION)));
            }
        }
        None
    }

    /// The types a drag offers: the three in its enter message, or its
    /// `XdndTypeList` when it has more.
    pub fn xdnd_types(&mut self, source: Window, inline: &[Atom; 3], more: bool) -> Vec<Atom> {
        if !more {
            return inline.iter().copied().filter(|t| *t != 0).collect();
        }
        let list = self.ext().xdnd_type_list;
        self.c
            .get_property(false, source, list, AtomEnum::ATOM, 0, 64)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|i| i.collect()))
            .unwrap_or_default()
    }
}

// ------------------------------------------------------------ target

/// What a drop target hears ([`Target::handle`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropEv {
    /// A drag came over `win` (one of this program's aware windows). Its
    /// types are in [`Target::types`].
    Enter { win: Window },
    /// The pointer is at `(x, y)` of the window (root `root`); the source
    /// asks for `action`. Answer with [`Target::status`].
    Position {
        win: Window,
        x: i32,
        y: i32,
        root: (i16, i16),
        action: Atom,
    },
    /// The drag left without a drop.
    Leave,
    /// The drop: fetch the data ([`Target::fetch`]) or refuse
    /// ([`Target::finish`] with false).
    Drop { time: u32 },
    /// The data asked for with [`Target::fetch`] (None: the source
    /// refused). Answer with [`Target::finish`].
    Data { target: Atom, data: Option<Vec<u8>> },
}

/// The receiving side of drags: one drag at a time.
#[derive(Clone, Debug, Default)]
pub struct Target {
    /// The source window of the drag over us.
    pub source: Option<Window>,
    pub version: u32,
    /// The types the drag offers.
    pub types: Vec<Atom>,
    /// The window of ours the drag is over.
    pub win: Window,
    /// The last action the source asked for.
    pub action: Atom,
}

impl Target {
    pub fn new() -> Self {
        Target::default()
    }

    /// Whether the drag offers `t` (`text/uri-list`, say).
    pub fn offers(&self, t: Atom) -> bool {
        self.types.contains(&t)
    }

    /// Handle an XDND message to one of our windows, or the drop's data
    /// arriving (also in INCR pieces). None: not a drop event.
    pub fn handle(&mut self, x: &mut X, ev: &Event) -> Option<DropEv> {
        let ext = x.ext();
        if let Some(r) = x.receive(ev, Some(ext.dnd_prop)) {
            return match r {
                Recv::Pending => None,
                Recv::Done(r) => Some(DropEv::Data {
                    target: r.target,
                    data: r.data,
                }),
            };
        }
        let (win, m) = x.xdnd_msg(ev)?;
        match m {
            Msg::Enter {
                source,
                version,
                more,
                types,
            } => {
                self.types = x.xdnd_types(source, &types, more);
                self.source = Some(source);
                self.version = version;
                self.win = win;
                self.action = 0;
                Some(DropEv::Enter { win })
            }
            Msg::Position {
                source,
                root,
                action,
                ..
            } => {
                if self.source != Some(source) {
                    return None;
                }
                self.action = action;
                self.win = win;
                let (wx, wy) = x.to_window(win, root.0, root.1);
                Some(DropEv::Position {
                    win,
                    x: wx,
                    y: wy,
                    root,
                    action,
                })
            }
            Msg::Leave { source } => {
                if self.source != Some(source) {
                    return None;
                }
                self.source = None;
                Some(DropEv::Leave)
            }
            Msg::Drop { source, time } => {
                if self.source != Some(source) {
                    return None;
                }
                Some(DropEv::Drop { time })
            }
            // Messages to a drag source.
            Msg::Status { .. } | Msg::Finished { .. } => None,
        }
    }

    /// Answer a position: would a drop here be taken, should positions
    /// keep coming (the answer changes within the window), and the action.
    pub fn status(&self, x: &mut X, accept: bool, want_positions: bool, action: Atom) {
        let Some(src) = self.source else { return };
        x.send_xdnd(
            src,
            &Msg::Status {
                target: self.win,
                accept,
                want_positions,
                rect: (0, 0, 0, 0),
                action,
            },
        );
    }

    /// Ask the source for the dropped data as `target` (`text/uri-list`);
    /// it comes as [`DropEv::Data`]. `time` is the drop's.
    pub fn fetch(&self, x: &mut X, target: Atom, time: u32) {
        let sel = x.ext().xdnd_selection;
        let _ = x.request_selection_on(self.win, sel, target, time);
    }

    /// Tell the source the drop is done (or refused), and forget the drag.
    pub fn finish(&mut self, x: &mut X, ok: bool, action: Atom) {
        if let Some(src) = self.source.take() {
            x.send_xdnd(
                src,
                &Msg::Finished {
                    target: self.win,
                    ok,
                    action: if ok { action } else { 0 },
                },
            );
        }
    }
}

// ------------------------------------------------------------ source

/// Where a drag is ([`Source::motion`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// Over one of the windows the app handles itself (given to
    /// [`Source::start`]).
    Internal(Window),
    /// Over another XDND-aware window.
    Other(Window),
    Nothing,
}

/// How a drag ended ([`Source::release`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Released {
    Internal(Window),
    /// Dropped on another window; its [`SourceEv::Finished`] follows, and
    /// the data is served until then.
    Dropped(Window),
    /// The window under the pointer would not take it.
    Refused,
    Nowhere,
}

/// What a drag source hears ([`Source::handle`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceEv {
    /// The target under the pointer answered: would it take the drop.
    Status { accept: bool, action: Atom },
    /// The target is done with the drop.
    Finished { ok: bool, action: Atom },
}

/// A drag out of one of this program's windows.
#[derive(Clone, Debug, Default)]
pub struct Source {
    /// The window the drag started from (it owns `XdndSelection`).
    pub from: Window,
    /// The aware window under the pointer and its XDND version.
    pub target: Option<(Window, u32)>,
    /// Whether that window said it would take the drop.
    pub accepted: bool,
    /// The action it would take it with.
    pub action: Atom,
    types: Vec<Atom>,
    internal: Vec<Window>,
    /// After a drop: the window whose Finished is awaited.
    dropped: Option<Window>,
    active: bool,
}

impl Source {
    /// Start dragging from `from`: own `XdndSelection` with it and serve
    /// `offer` there; announce `types` (in `XdndTypeList`, and the first
    /// three in the enter message); hold the pointer. Over `internal`
    /// windows no XDND message is sent: the app handles drops on its own
    /// windows itself.
    pub fn start(
        x: &mut X,
        from: Window,
        types: &[Atom],
        offer: Offer,
        internal: &[Window],
    ) -> Self {
        let a = x.ext();
        x.set_offer(a.xdnd_selection, offer);
        let _ =
            x.c.set_selection_owner(from, a.xdnd_selection, x11rb::CURRENT_TIME);
        let _ = x.c.change_property32(
            PropMode::REPLACE,
            from,
            a.xdnd_type_list,
            AtomEnum::ATOM,
            types,
        );
        x.grab_drag(from);
        Source {
            from,
            target: None,
            accepted: false,
            action: 0,
            types: types.to_vec(),
            internal: internal.to_vec(),
            dropped: None,
            active: true,
        }
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// The pointer moved to root `(rx, ry)`, asking for `action` (copy, or
    /// move with Shift): leave the old target, enter a new one, tell the
    /// target where the pointer is.
    pub fn motion(&mut self, x: &mut X, rx: i16, ry: i16, action: Atom) -> Over {
        if !self.active {
            return Over::Nothing;
        }
        let target = x.xdnd_target(rx, ry);
        let from = self.from;
        if self.target.map(|t| t.0) != target.map(|t| t.0) {
            if let Some((w, _)) = self.target.filter(|t| !self.internal.contains(&t.0)) {
                x.send_xdnd(w, &Msg::Leave { source: from });
            }
            if let Some((w, v)) = target.filter(|t| !self.internal.contains(&t.0)) {
                let mut t = [0u32; 3];
                for (i, a) in self.types.iter().take(3).enumerate() {
                    t[i] = *a;
                }
                x.send_xdnd(
                    w,
                    &Msg::Enter {
                        source: from,
                        version: v,
                        more: self.types.len() > 3,
                        types: t,
                    },
                );
            }
            self.target = target;
            self.accepted = false;
        }
        match target {
            Some((w, _)) if self.internal.contains(&w) => Over::Internal(w),
            Some((w, _)) => {
                x.send_xdnd(
                    w,
                    &Msg::Position {
                        source: from,
                        root: (rx, ry),
                        time: x11rb::CURRENT_TIME,
                        action,
                    },
                );
                Over::Other(w)
            }
            None => Over::Nothing,
        }
    }

    /// Handle a Status or Finished message to the drag's window.
    pub fn handle(&mut self, x: &mut X, ev: &Event) -> Option<SourceEv> {
        let (_, m) = x.xdnd_msg(ev)?;
        match m {
            Msg::Status {
                target,
                accept,
                action,
                ..
            } if self.active && self.target.is_some_and(|t| t.0 == target) => {
                self.accepted = accept;
                self.action = action;
                Some(SourceEv::Status { accept, action })
            }
            Msg::Finished { target, ok, action } if self.dropped == Some(target) => {
                self.dropped = None;
                let sel = x.ext().xdnd_selection;
                x.clear_offer(sel);
                Some(SourceEv::Finished { ok, action })
            }
            _ => None,
        }
    }

    /// The button was let go: drop on an accepting target (the data stays
    /// served until it finishes), leave a refusing one.
    pub fn release(&mut self, x: &mut X) -> Released {
        if !self.active {
            return Released::Nowhere;
        }
        self.active = false;
        x.ungrab();
        let from = self.from;
        let sel = x.ext().xdnd_selection;
        match self.target {
            Some((w, _)) if self.internal.contains(&w) => {
                x.clear_offer(sel);
                Released::Internal(w)
            }
            Some((w, _)) if self.accepted => {
                x.send_xdnd(
                    w,
                    &Msg::Drop {
                        source: from,
                        time: x11rb::CURRENT_TIME,
                    },
                );
                self.dropped = Some(w);
                Released::Dropped(w)
            }
            Some((w, _)) => {
                x.send_xdnd(w, &Msg::Leave { source: from });
                x.clear_offer(sel);
                Released::Refused
            }
            None => {
                x.clear_offer(sel);
                Released::Nowhere
            }
        }
    }

    /// Esc: nothing is dropped.
    pub fn cancel(&mut self, x: &mut X) {
        if !self.active {
            return;
        }
        self.active = false;
        x.ungrab();
        if let Some((w, _)) = self.target.filter(|t| !self.internal.contains(&t.0)) {
            x.send_xdnd(w, &Msg::Leave { source: self.from });
        }
        let sel = x.ext().xdnd_selection;
        x.clear_offer(sel);
    }
}

// ------------------------------------------------------------ label

/// The window beside the pointer during a drag: made on first use and
/// kept unmapped between drags.
#[derive(Clone, Debug, Default)]
pub struct Label {
    pub win: Option<Window>,
    /// The text shown (the picture is sent again only when it changes).
    pub text: String,
}

impl Label {
    /// Show the label at root `(x, y)`: with a new picture `cv`, or (None)
    /// the one it has, just moved.
    pub fn show(&mut self, x: &mut X, rx: i32, ry: i32, cv: Option<&Canvas>) {
        if self.win.is_none() {
            self.win = x
                .open_sub(&SubSpec {
                    kind: SubKind::Label,
                    pos: (0, 0),
                    size: (1, 1),
                    title: "",
                })
                .ok();
        }
        let Some(w) = self.win else { return };
        let size = cv.map(|c| (c.tile.w as u32, c.tile.h as u32));
        x.show_sub(w, Some((rx, ry)), size);
        if let Some(cv) = cv {
            x.put_canvas(w, cv);
        }
    }

    pub fn hide(&mut self, x: &mut X) {
        if let Some(w) = self.win {
            x.hide_sub(w);
        }
        self.text.clear();
    }
}

/// NIRUFM's drag label: `text` on the surface colour in an accent frame,
/// with an accent pixel block on the left like a cursor; `ink` for the
/// text (muted when the drop would do nothing). `u` is the scale's pixel
/// unit (2 at 1x).
#[allow(clippy::too_many_arguments)]
pub fn label_canvas(
    t: &mut Text,
    text: &str,
    size: Size,
    pad: i32,
    u: i32,
    surface: u32,
    accent: u32,
    ink: u32,
) -> Canvas {
    let tw = t.width(text, size);
    let (cw, ch) = (tw + 2 * pad + 3 * u, size.height + pad);
    let mut cv = Canvas::new(cw, ch);
    cv.fill(Rect::new(0, 0, cw, ch), surface);
    cv.frame(Rect::new(0, 0, cw, ch), accent, 1);
    cv.fill(Rect::new(u, u, u, ch - 2 * u), accent);
    t.draw(
        &mut cv,
        pad + 2 * u,
        (ch - size.height) / 2,
        text,
        size,
        ink,
    );
    cv
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ext() -> Ext {
        Ext {
            xdnd_enter: 10,
            xdnd_position: 11,
            xdnd_status: 12,
            xdnd_leave: 13,
            xdnd_drop: 14,
            xdnd_finished: 15,
            xdnd_copy: 20,
            xdnd_move: 21,
            uri_list: 30,
            utf8: 31,
            ..Ext::default()
        }
    }

    #[test]
    fn messages_are_encoded_as_the_apps_sent_them() {
        let a = ext();
        // NIRUFM's enter: version in the top byte, two types inline.
        let m = Msg::Enter {
            source: 7,
            version: 5,
            more: false,
            types: [30, 31, 0],
        };
        assert_eq!(m.encode(&a), (10, [7, 5 << 24, 30, 31, 0]));
        // A position: root x in the high half, y in the low half.
        let m = Msg::Position {
            source: 7,
            root: (300, 40),
            time: 0,
            action: 20,
        };
        assert_eq!(m.encode(&a), (11, [7, 0, (300 << 16) | 40, 0, 20]));
        // NIRUFM's status: accept, and keep sending positions.
        let m = Msg::Status {
            target: 9,
            accept: true,
            want_positions: true,
            rect: (0, 0, 0, 0),
            action: 21,
        };
        assert_eq!(m.encode(&a), (12, [9, 3, 0, 0, 21]));
        // NIRUPRODRIVE's refusal.
        let m = Msg::Status {
            target: 9,
            accept: false,
            want_positions: false,
            rect: (0, 0, 0, 0),
            action: 0,
        };
        assert_eq!(m.encode(&a), (12, [9, 0, 0, 0, 0]));
        assert_eq!(Msg::Leave { source: 7 }.encode(&a), (13, [7, 0, 0, 0, 0]));
        assert_eq!(
            Msg::Drop {
                source: 7,
                time: 99
            }
            .encode(&a),
            (14, [7, 0, 99, 0, 0])
        );
        assert_eq!(
            Msg::Finished {
                target: 9,
                ok: true,
                action: 20
            }
            .encode(&a),
            (15, [9, 1, 20, 0, 0])
        );
    }

    #[test]
    fn messages_read_back() {
        let a = ext();
        let all = [
            Msg::Enter {
                source: 1,
                version: 3,
                more: true,
                types: [30, 31, 32],
            },
            Msg::Position {
                source: 1,
                root: (-5, 1080),
                time: 1234,
                action: 21,
            },
            Msg::Status {
                target: 2,
                accept: true,
                want_positions: false,
                rect: (10, -20, 300, 400),
                action: 20,
            },
            Msg::Leave { source: 1 },
            Msg::Drop { source: 1, time: 5 },
            Msg::Finished {
                target: 2,
                ok: false,
                action: 0,
            },
        ];
        for m in all {
            let (k, d) = m.encode(&a);
            assert_eq!(Msg::decode(&a, k, d), Some(m));
        }
        assert_eq!(Msg::decode(&a, 99, [0; 5]), None);
        assert_eq!(Msg::decode(&Ext::default(), 0, [0; 5]), None);
    }

    #[test]
    fn foreign_messages_decode() {
        // A GTK enter with the "more types" bit and version 5.
        let a = ext();
        let m = Msg::decode(&a, 10, [0x1400007, (5 << 24) | 1, 0, 0, 0]);
        assert_eq!(
            m,
            Some(Msg::Enter {
                source: 0x1400007,
                version: 5,
                more: true,
                types: [0, 0, 0]
            })
        );
        // A position at root (1919, 1079).
        let m = Msg::decode(&a, 11, [5, 0, (1919 << 16) | 1079, 77, 21]);
        assert_eq!(
            m,
            Some(Msg::Position {
                source: 5,
                root: (1919, 1079),
                time: 77,
                action: 21
            })
        );
    }
}
