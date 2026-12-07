//! Selections beyond plain text: files (`text/uri-list` and
//! `x-special/gnome-copied-files`), pictures (`image/png`) and any other
//! target, on the CLIPBOARD, PRIMARY or the drag selection. Data larger than
//! one request goes in pieces (ICCCM INCR) both ways.
//!
//! - [`Offer`]: what a selection owner serves, target by target, built with
//!   [`Offer::text`], [`Offer::files`] or [`Offer::png`].
//! - [`X::own_selection`], [`X::serve`], [`X::request_selection`] and
//!   [`X::receive`]: own, answer, ask and read, with INCR.
//! - [`file_uri`], [`uri_list`], [`gnome_copied_files`], [`paths_text`] and
//!   [`parse_uri_list`]: the file list formats file managers and browsers
//!   use.
use crate::x::{Ext, Res, X};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

// ------------------------------------------------------------ formats

/// A `file://` URI: letters, digits and `/-_.~` as they are, every other
/// byte as `%XX` (upper case), as NIRUFM has always written them.
pub fn file_uri(p: &Path) -> String {
    use std::fmt::Write as _;
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            s.push(b as char);
        } else {
            let _ = write!(s, "%{b:02X}");
        }
    }
    s
}

/// `text/uri-list`: one URI per line, each ended by CR LF.
pub fn uri_list(paths: &[PathBuf]) -> String {
    let mut s = String::new();
    for p in paths {
        s.push_str(&file_uri(p));
        s.push_str("\r\n");
    }
    s
}

/// `x-special/gnome-copied-files`: "copy" or "cut", then one URI per line
/// (no line end after the last).
pub fn gnome_copied_files(paths: &[PathBuf], cut: bool) -> String {
    let mut s = String::from(if cut { "cut" } else { "copy" });
    for p in paths {
        s.push('\n');
        s.push_str(&file_uri(p));
    }
    s
}

/// The paths as text, one per line (pasted into a terminal).
pub fn paths_text(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `%XX` escapes decoded, byte for byte; a `%` without two hex digits
/// stays as it is.
pub fn percent_decode(s: &[u8]) -> Vec<u8> {
    let hex = |b: u8| (b as char).to_digit(16);
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' && i + 2 < s.len() {
            if let (Some(h), Some(l)) = (hex(s[i + 1]), hex(s[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

/// Local paths from `text/uri-list` or `x-special/gnome-copied-files`, and
/// whether the files were cut (a first line "cut"; "copy" or none: copied).
/// Lines are trimmed; empty lines and `#` comments are skipped;
/// `file://host/path` keeps the path (the host is empty, `localhost` or the
/// machine's name); a bare absolute path is taken as it is; other URIs
/// (`http://`) are skipped.
pub fn parse_uri_list(data: &[u8]) -> (Vec<PathBuf>, bool) {
    use std::os::unix::ffi::OsStrExt;
    let mut cut = false;
    let mut v = Vec::new();
    for (i, line) in data.split(|b| *b == b'\n').enumerate() {
        let line = line.trim_ascii();
        if i == 0 && (line == b"cut" || line == b"copy") {
            cut = line == b"cut";
            continue;
        }
        if line.is_empty() || line.starts_with(b"#") {
            continue;
        }
        if let Some(rest) = line.strip_prefix(b"file://") {
            let Some(at) = rest.iter().position(|b| *b == b'/') else {
                continue;
            };
            let bytes = percent_decode(&rest[at..]);
            v.push(PathBuf::from(std::ffi::OsStr::from_bytes(&bytes)));
        } else if line.starts_with(b"/") {
            v.push(PathBuf::from(std::ffi::OsStr::from_bytes(line)));
        }
    }
    (v, cut)
}

// ------------------------------------------------------------ offers

/// What a selection owner serves: targets in the order `TARGETS` lists
/// them, each with the property type it is written with and its bytes
/// (shared between targets that carry the same bytes).
#[derive(Clone, Debug, Default)]
pub struct Offer {
    items: Vec<(Atom, Atom, Rc<[u8]>)>,
}

impl Offer {
    pub fn new() -> Self {
        Offer::default()
    }

    /// Serve `body` as `target`, written with property type `kind`.
    pub fn add(&mut self, target: Atom, kind: Atom, body: Vec<u8>) -> &mut Self {
        self.items.push((target, kind, Rc::from(body)));
        self
    }

    /// Serve the bytes of an earlier target as `target` too (no copy).
    pub fn alias(&mut self, target: Atom, kind: Atom, of: Atom) -> &mut Self {
        if let Some(b) = self.items.iter().find(|i| i.0 == of).map(|i| i.2.clone()) {
            self.items.push((target, kind, b));
        }
        self
    }

    /// Plain text: `UTF8_STRING` and `STRING` (what NIRUKIT's text
    /// clipboard has always offered).
    pub fn text(a: &Ext, s: &str) -> Self {
        let mut o = Offer::new();
        o.add(a.utf8, a.utf8, s.as_bytes().to_vec());
        o.alias(AtomEnum::STRING.into(), AtomEnum::STRING.into(), a.utf8);
        o
    }

    /// Text that also answers the old `TEXT` target (as `STRING`), as
    /// NIRUPRODRIVE does for links.
    pub fn text_with_text(a: &Ext, s: &str) -> Self {
        let mut o = Offer::text(a, s);
        o.alias(a.text, AtomEnum::STRING.into(), a.utf8);
        o
    }

    /// Files, copied or cut: `x-special/gnome-copied-files`,
    /// `text/uri-list`, and the paths as text (`UTF8_STRING`, `STRING`),
    /// in that order, as NIRUFM offers them.
    pub fn files(a: &Ext, paths: &[PathBuf], cut: bool) -> Self {
        let mut o = Offer::new();
        o.add(
            a.gnome_copied,
            a.gnome_copied,
            gnome_copied_files(paths, cut).into_bytes(),
        );
        o.add(a.uri_list, a.uri_list, uri_list(paths).into_bytes());
        o.add(a.utf8, a.utf8, paths_text(paths).into_bytes());
        o.alias(AtomEnum::STRING.into(), AtomEnum::STRING.into(), a.utf8);
        o
    }

    /// A picture as PNG bytes (`image/png`).
    pub fn png(a: &Ext, png: Vec<u8>) -> Self {
        let mut o = Offer::new();
        o.add(a.png, a.png, png);
        o
    }

    /// The targets, without `TARGETS` itself.
    pub fn targets(&self) -> impl Iterator<Item = Atom> + '_ {
        self.items.iter().map(|i| i.0)
    }

    /// The property type and bytes of `target`.
    pub fn get(&self, target: Atom) -> Option<(Atom, &[u8])> {
        self.items
            .iter()
            .find(|i| i.0 == target)
            .map(|i| (i.1, &i.2[..]))
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn body(&self, target: Atom) -> Option<(Atom, Rc<[u8]>)> {
        self.items
            .iter()
            .find(|i| i.0 == target)
            .map(|i| (i.1, i.2.clone()))
    }
}

// ------------------------------------------------------------ state

/// Bytes sent in one INCR piece.
pub const INCR_CHUNK: usize = 256 * 1024;

/// An INCR answer being sent: the next piece goes when the requestor
/// deletes the property.
struct Out {
    requestor: Window,
    prop: Atom,
    kind: Atom,
    body: Rc<[u8]>,
    sent: usize,
    started: Instant,
}

/// An INCR answer being read.
struct In {
    win: Window,
    prop: Atom,
    selection: Atom,
    target: Atom,
    data: Vec<u8>,
}

/// The selection state of a connection: what this program offers, and
/// INCR transfers on the way.
#[derive(Default)]
pub struct Clip {
    offers: Vec<(Atom, Offer)>,
    out: Vec<Out>,
    inc: Vec<In>,
    /// Requests made and not answered yet: (window, property, selection,
    /// target).
    asked: Vec<(Window, Atom, Atom, Atom)>,
    /// Data above this many bytes goes with INCR (None: what fits in one
    /// request). For tests.
    pub incr_above: Option<usize>,
    /// The size of one INCR piece (None: [`INCR_CHUNK`]). For tests.
    pub chunk: Option<usize>,
}

/// An answer that came to [`X::request_selection`].
#[derive(Debug)]
pub struct Received {
    pub selection: Atom,
    pub target: Atom,
    /// The property type the owner wrote.
    pub kind: Atom,
    /// None: the owner refused (or there is none).
    pub data: Option<Vec<u8>>,
}

/// What [`X::receive`] made of an event.
#[derive(Debug)]
pub enum Recv {
    /// A piece of an INCR answer was read; more follows.
    Pending,
    Done(Received),
}

// ------------------------------------------------------------ X side

impl X {
    /// Own `selection` with the main window and serve `offer` on it.
    pub fn own_selection(&mut self, selection: Atom, offer: Offer) -> Res<()> {
        self.own_selection_with(self.win, selection, offer)
    }

    /// Own `selection` with `win` (any window of this program) and serve
    /// `offer` on it.
    pub fn own_selection_with(&mut self, win: Window, selection: Atom, offer: Offer) -> Res<()> {
        self.set_offer(selection, offer);
        self.c
            .set_selection_owner(win, selection, x11rb::CURRENT_TIME)?;
        self.c.flush()?;
        Ok(())
    }

    /// Serve `offer` on `selection` without asking to own it (the drag
    /// selection, owned when a drag starts).
    pub fn set_offer(&mut self, selection: Atom, offer: Offer) {
        let o = &mut self.clip.offers;
        o.retain(|(s, _)| *s != selection);
        o.push((selection, offer));
    }

    /// Stop serving `selection` (a SelectionClear, a drag that ended).
    pub fn clear_offer(&mut self, selection: Atom) {
        self.clip.offers.retain(|(s, _)| *s != selection);
    }

    /// What is served on `selection`.
    pub fn offer(&self, selection: Atom) -> Option<&Offer> {
        self.clip
            .offers
            .iter()
            .find(|(s, _)| *s == selection)
            .map(|(_, o)| o)
    }

    /// Whether one of this program's windows owns `selection` (a round
    /// trip).
    pub fn owns(&self, selection: Atom) -> bool {
        self.c
            .get_selection_owner(selection)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some_and(|r| {
                r.owner != x11rb::NONE && (r.owner == self.win || self.is_sub(r.owner))
            })
    }

    /// Answer a paste request from what is offered on its selection. False
    /// when nothing is offered there (the request is left to the caller).
    pub fn serve(&mut self, e: &SelectionRequestEvent) -> bool {
        let Some(offer) = self.offer(e.selection).cloned() else {
            return false;
        };
        let _ = self.answer_offer(e, &offer);
        true
    }

    /// Answer a paste request with `offer`: `TARGETS`, a target of the
    /// offer (in one property, or with INCR when it does not fit), or a
    /// refusal.
    pub fn answer_offer(&mut self, e: &SelectionRequestEvent, offer: &Offer) -> Res<()> {
        let targets = self.atoms.targets;
        let mut prop = if e.property == x11rb::NONE {
            e.target
        } else {
            e.property
        };
        if e.target == targets {
            let mut t = vec![targets];
            t.extend(offer.targets());
            self.c
                .change_property32(PropMode::REPLACE, e.requestor, prop, AtomEnum::ATOM, &t)?;
        } else if let Some((kind, body)) = offer.body(e.target) {
            if body.len() > self.incr_above() {
                self.start_incr(e.requestor, prop, kind, body)?;
            } else {
                self.c
                    .change_property8(PropMode::REPLACE, e.requestor, prop, kind, &body)?;
            }
        } else {
            prop = x11rb::NONE;
        }
        self.notify_selection(e, prop)
    }

    /// Tell a requestor its answer is in `prop` (NONE: refused).
    pub fn notify_selection(&self, e: &SelectionRequestEvent, prop: Atom) -> Res<()> {
        let ev = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: e.time,
            requestor: e.requestor,
            selection: e.selection,
            target: e.target,
            property: prop,
        };
        self.c
            .send_event(false, e.requestor, EventMask::NO_EVENT, ev)?;
        self.c.flush()?;
        Ok(())
    }

    fn incr_above(&self) -> usize {
        self.clip
            .incr_above
            .unwrap_or_else(|| self.c.maximum_request_bytes().saturating_sub(64).max(4096))
    }

    fn chunk(&self) -> usize {
        self.clip
            .chunk
            .unwrap_or(INCR_CHUNK)
            .min(self.incr_above())
            .max(1)
    }

    fn start_incr(&mut self, requestor: Window, prop: Atom, kind: Atom, body: Rc<[u8]>) -> Res<()> {
        // Transfers whose requestor went away never finish: forget them.
        self.clip
            .out
            .retain(|o| o.started.elapsed() < Duration::from_secs(60));
        self.clip
            .out
            .retain(|o| !(o.requestor == requestor && o.prop == prop));
        // The requestor's property deletions say when to send the next
        // piece. One of our own windows keeps the events it has.
        if self.is_own(requestor) {
            self.want_property_events(requestor)?;
        } else {
            self.c.change_window_attributes(
                requestor,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )?;
        }
        let incr = self.ext().incr;
        self.c.change_property32(
            PropMode::REPLACE,
            requestor,
            prop,
            incr,
            &[body.len() as u32],
        )?;
        self.clip.out.push(Out {
            requestor,
            prop,
            kind,
            body,
            sent: 0,
            started: Instant::now(),
        });
        Ok(())
    }

    /// The next INCR piece when a requestor deleted the property. True
    /// when the event belonged to such a transfer.
    pub fn serve_incr(&mut self, ev: &Event) -> bool {
        let Event::PropertyNotify(e) = ev else {
            return false;
        };
        if e.state != Property::DELETE {
            return false;
        }
        let Some(i) = self
            .clip
            .out
            .iter()
            .position(|o| o.requestor == e.window && o.prop == e.atom)
        else {
            return false;
        };
        let chunk = self.chunk();
        let o = &mut self.clip.out[i];
        let end = (o.sent + chunk).min(o.body.len());
        let piece = o.body[o.sent..end].to_vec();
        let (requestor, prop, kind) = (o.requestor, o.prop, o.kind);
        let last = piece.is_empty();
        o.sent = end;
        let _ = self
            .c
            .change_property8(PropMode::REPLACE, requestor, prop, kind, &piece);
        if last {
            // The empty piece ends it.
            self.clip.out.remove(i);
            if !self.is_own(requestor) && !self.clip.out.iter().any(|o| o.requestor == requestor) {
                let _ = self.c.change_window_attributes(
                    requestor,
                    &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
                );
            }
        }
        let _ = self.c.flush();
        true
    }

    /// Send data above `n` bytes with INCR (None: what does not fit in
    /// one request, the default).
    pub fn set_incr_above(&mut self, n: Option<usize>) {
        self.clip.incr_above = n;
    }

    /// INCR transfers being sent (for tests and traces).
    pub fn incr_sending(&self) -> usize {
        self.clip.out.len()
    }

    /// Ask the owner of `selection` for `target`, answered into a property
    /// of the main window (`_NIRUKIT_SELECTION`; the drag selection uses
    /// `_NIRUKIT_DND`). The answer comes through [`X::receive`].
    pub fn request_selection(&mut self, selection: Atom, target: Atom, time: u32) -> Res<()> {
        self.request_selection_on(self.win, selection, target, time)
    }

    /// [`X::request_selection`] into a property of window `win`.
    pub fn request_selection_on(
        &mut self,
        win: Window,
        selection: Atom,
        target: Atom,
        time: u32,
    ) -> Res<()> {
        let ext = self.ext();
        let prop = if selection == ext.xdnd_selection {
            ext.dnd_prop
        } else {
            self.atoms.sel_prop
        };
        // INCR answers need the property change events of the window.
        self.want_property_events(win)?;
        self.clip.inc.retain(|i| !(i.win == win && i.prop == prop));
        self.clip.asked.retain(|a| !(a.0 == win && a.1 == prop));
        self.clip.asked.push((win, prop, selection, target));
        self.c
            .convert_selection(win, selection, target, prop, time)?;
        self.c.flush()?;
        Ok(())
    }

    /// Read an answer to [`X::request_selection`]: a SelectionNotify, or a
    /// piece of an INCR answer (PropertyNotify). `only`: just answers that
    /// land in this property (`_NIRUKIT_DND` for drops), so two readers
    /// do not take each other's answers. None: not such an event.
    pub fn receive(&mut self, ev: &Event, only: Option<Atom>) -> Option<Recv> {
        if self.clip.asked.is_empty() && self.clip.inc.is_empty() {
            return None;
        }
        match ev {
            Event::SelectionNotify(e) => {
                let i = self.clip.asked.iter().position(|a| {
                    a.0 == e.requestor
                        && a.2 == e.selection
                        && a.3 == e.target
                        && only.is_none_or(|p| p == a.1)
                })?;
                let (win, prop, selection, target) = self.clip.asked.remove(i);
                if e.property == x11rb::NONE {
                    return Some(Recv::Done(Received {
                        selection,
                        target,
                        kind: x11rb::NONE,
                        data: None,
                    }));
                }
                let incr = self.ext().incr;
                let r = self.read_prop(win, prop);
                match r {
                    Some((kind, _)) if kind == incr => {
                        // Reading (and deleting) the INCR property asked
                        // for the first piece.
                        self.clip.inc.push(In {
                            win,
                            prop,
                            selection,
                            target,
                            data: Vec::new(),
                        });
                        Some(Recv::Pending)
                    }
                    Some((kind, data)) => Some(Recv::Done(Received {
                        selection,
                        target,
                        kind,
                        data: Some(data),
                    })),
                    None => Some(Recv::Done(Received {
                        selection,
                        target,
                        kind: x11rb::NONE,
                        data: None,
                    })),
                }
            }
            Event::PropertyNotify(e) if e.state == Property::NEW_VALUE => {
                let i = self.clip.inc.iter().position(|i| {
                    i.win == e.window && i.prop == e.atom && only.is_none_or(|p| p == i.prop)
                })?;
                let (win, prop) = (self.clip.inc[i].win, self.clip.inc[i].prop);
                let (kind, piece) = self
                    .read_prop(win, prop)
                    .unwrap_or((x11rb::NONE, Vec::new()));
                if piece.is_empty() {
                    let d = self.clip.inc.remove(i);
                    return Some(Recv::Done(Received {
                        selection: d.selection,
                        target: d.target,
                        kind,
                        data: Some(d.data),
                    }));
                }
                self.clip.inc[i].data.extend_from_slice(&piece);
                Some(Recv::Pending)
            }
            _ => None,
        }
    }

    /// Read and delete a property whole: its type and bytes.
    fn read_prop(&self, win: Window, prop: Atom) -> Option<(Atom, Vec<u8>)> {
        let r = self
            .c
            .get_property(true, win, prop, AtomEnum::ANY, 0, u32::MAX / 4)
            .ok()?
            .reply()
            .ok()?;
        if r.type_ == x11rb::NONE {
            return None;
        }
        // Format 32 (INCR's size, atoms) comes in this machine's byte
        // order: the bytes are given as they are.
        Some((r.type_, r.value))
    }

    fn is_own(&self, win: Window) -> bool {
        win == self.win || self.is_sub(win)
    }

    /// Add PropertyChange to the events of `win` (keeping the others).
    pub fn want_property_events(&mut self, win: Window) -> Res<()> {
        let has = if win == self.win {
            self.kind == crate::x::Kind::Normal
        } else {
            self.sub(win)
                .is_some_and(|s| s.kind == crate::x::SubKind::Normal)
        };
        if has {
            return Ok(());
        }
        let mask = self.c.get_window_attributes(win)?.reply()?.your_event_mask;
        if !mask.contains(EventMask::PROPERTY_CHANGE) {
            self.c.change_window_attributes(
                win,
                &ChangeWindowAttributesAux::new().event_mask(mask | EventMask::PROPERTY_CHANGE),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_escape_like_nirufm() {
        assert_eq!(
            file_uri(Path::new("/home/u/My Files/ö-a_b.~c")),
            "file:///home/u/My%20Files/%C3%B6-a_b.~c"
        );
        assert_eq!(file_uri(Path::new("/a#b%c")), "file:///a%23b%25c");
    }

    #[test]
    fn uri_list_and_gnome_lists_are_written_as_before() {
        let p = vec![PathBuf::from("/a b"), PathBuf::from("/c")];
        assert_eq!(uri_list(&p), "file:///a%20b\r\nfile:///c\r\n");
        assert_eq!(
            gnome_copied_files(&p, false),
            "copy\nfile:///a%20b\nfile:///c"
        );
        assert_eq!(
            gnome_copied_files(&p, true),
            "cut\nfile:///a%20b\nfile:///c"
        );
        assert_eq!(paths_text(&p), "/a b\n/c");
        assert_eq!(gnome_copied_files(&[], true), "cut");
    }

    #[test]
    fn uri_lists_become_paths() {
        let (v, cut) =
            parse_uri_list(b"file:///home/u/a%20b.txt\r\nfile://host/x/%C3%B6\n# c\nhttp://x/y\n");
        assert!(!cut);
        assert_eq!(
            v,
            vec![PathBuf::from("/home/u/a b.txt"), PathBuf::from("/x/ö")]
        );
        let (v, _) =
            parse_uri_list(b"file://localhost/tmp/y.pdf\n  /plain/path  \n\nfile:nohost\n");
        assert_eq!(
            v,
            vec![PathBuf::from("/tmp/y.pdf"), PathBuf::from("/plain/path")]
        );
    }

    #[test]
    fn gnome_lists_say_cut_or_copy() {
        let (v, cut) = parse_uri_list(b"cut\nfile:///a%20b\nfile:///c");
        assert!(cut);
        assert_eq!(v, vec![PathBuf::from("/a b"), PathBuf::from("/c")]);
        let (v, cut) = parse_uri_list(b"copy\nfile:///c\n");
        assert!(!cut);
        assert_eq!(v, vec![PathBuf::from("/c")]);
        // "cut" is a flag only on the first line.
        let (v, cut) = parse_uri_list(b"file:///c\ncut\n");
        assert!(!cut);
        assert_eq!(v.len(), 1);
    }

    #[test]
    fn written_lists_read_back() {
        use std::os::unix::ffi::OsStrExt;
        let odd = PathBuf::from(std::ffi::OsStr::from_bytes(b"/x/\xff\x01 %41#?"));
        let p = vec![PathBuf::from("/home/u/Bilder/ä ö.png"), odd];
        assert_eq!(parse_uri_list(uri_list(&p).as_bytes()), (p.clone(), false));
        assert_eq!(
            parse_uri_list(gnome_copied_files(&p, true).as_bytes()),
            (p.clone(), true)
        );
    }

    #[test]
    fn bad_escapes_stay() {
        assert_eq!(percent_decode(b"a%zzb%4"), b"a%zzb%4".to_vec());
        assert_eq!(percent_decode(b"%41%e4%C3%B6"), b"A\xe4\xc3\xb6".to_vec());
        // No panic on a multi-byte character after %.
        assert_eq!(percent_decode("%é".as_bytes()), "%é".as_bytes().to_vec());
    }

    fn ext() -> Ext {
        Ext {
            utf8: 1,
            incr: 2,
            text: 3,
            uri_list: 4,
            gnome_copied: 5,
            png: 6,
            ..Ext::default()
        }
    }

    #[test]
    fn offers_list_targets_in_order() {
        let a = ext();
        let s: Atom = AtomEnum::STRING.into();
        let o = Offer::files(&a, &[PathBuf::from("/a")], true);
        assert_eq!(o.targets().collect::<Vec<_>>(), vec![5, 4, 1, s]);
        assert_eq!(o.get(5), Some((5, &b"cut\nfile:///a"[..])));
        assert_eq!(o.get(4), Some((4, &b"file:///a\r\n"[..])));
        assert_eq!(o.get(s), Some((s, &b"/a"[..])));
        assert_eq!(o.get(6), None);
        let t = Offer::text_with_text(&a, "hej");
        assert_eq!(t.targets().collect::<Vec<_>>(), vec![1, s, 3]);
        assert_eq!(t.get(3), Some((s, &b"hej"[..])));
        let p = Offer::png(&a, vec![1, 2, 3]);
        assert_eq!(p.targets().collect::<Vec<_>>(), vec![6]);
        assert!(Offer::new().is_empty());
    }
}
