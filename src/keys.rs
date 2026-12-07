//! The suite's in-app key standard and the help overlay drawn from an
//! app's own key table.
//!
//! Every NIRUX app answers the same few keys the same way:
//!
//! | Keys | What they do |
//! | --- | --- |
//! | `?`, `F1` | Show the keys (this help overlay) |
//! | `Esc` | Close the top layer: a pop-up, the search, a dialog, then the window if the app is transient |
//! | `Ctrl+Q` | Quit |
//! | `Ctrl+W` | Close the window (quit, for an app with one window) |
//! | `/`, `Ctrl+F` | Find |
//!
//! An app lists its keys once, in a [`Keymap`]: each entry has its keys,
//! the app's own action and a line of help. The app asks the map what a key
//! means ([`Keymap::lookup`]) and the help overlay ([`Help`]) is drawn from
//! the same map, so the help text and the bindings cannot drift apart.
//! Keys an app used before the standard stay as aliases: they are simply
//! more keys of the same entry ([`Keymap::bind`] takes a list), and a key
//! written with a leading `~` works without being shown in the help.
//!
//! ```
//! use nirukit::keys::{Keymap, Standard};
//! #[derive(Clone, Copy, PartialEq, Debug)]
//! enum Act { Help, Close, Quit, Find, Open }
//! let map = Keymap::new()
//!     .standard(Standard { help: Act::Help, close: Act::Close, quit: Some(Act::Quit),
//!                          close_window: None, find: Some(Act::Find) })
//!     .section("Files")
//!     .bind("Enter, ~KP_Enter", Act::Open, "Open the selected file");
//! assert_eq!(map.keys_for(Act::Open), "Enter");
//! ```
use crate::canvas::Rect;
use crate::shell::{keysym_char, Frame, KeyEv, Mouse};

/// Keysyms of the keys the standard and most apps name.
pub mod sym {
    pub const ESCAPE: u32 = 0xff1b;
    pub const RETURN: u32 = 0xff0d;
    pub const KP_ENTER: u32 = 0xff8d;
    pub const TAB: u32 = 0xff09;
    pub const ISO_LEFT_TAB: u32 = 0xfe20;
    pub const BACKSPACE: u32 = 0xff08;
    pub const DELETE: u32 = 0xffff;
    pub const INSERT: u32 = 0xff63;
    pub const HOME: u32 = 0xff50;
    pub const LEFT: u32 = 0xff51;
    pub const UP: u32 = 0xff52;
    pub const RIGHT: u32 = 0xff53;
    pub const DOWN: u32 = 0xff54;
    pub const PAGE_UP: u32 = 0xff55;
    pub const PAGE_DOWN: u32 = 0xff56;
    pub const END: u32 = 0xff57;
    pub const MENU: u32 = 0xff67;
    pub const SPACE: u32 = 0x20;
    pub const F1: u32 = 0xffbe;
    /// `F(n)` for n in 1..=35.
    pub const fn f(n: u32) -> u32 {
        F1 + n - 1
    }
}

/// The keys of the standard, as [`Keymap::bind`] reads them.
pub const HELP_KEYS: &str = "?, F1";
pub const CLOSE_KEYS: &str = "Esc";
pub const QUIT_KEYS: &str = "Ctrl+Q";
pub const CLOSE_WINDOW_KEYS: &str = "Ctrl+W";
pub const FIND_KEYS: &str = "/, Ctrl+F";

/// The key of a [`Chord`]: a character the key types, or a named key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Sym(u32),
}

/// One key with the modifiers held.
///
/// A character without Ctrl or Alt (`?`, `/`, `N`) matches what the key
/// types, whatever Shift took to type it: `?` is Shift+/ on one layout and
/// a key of its own on another. With Ctrl or Alt a letter matches the key
/// that types it, case blind (`Ctrl+N` is Ctrl and the N key), and Shift
/// must be as written (`Ctrl+Shift+N`). Another character with Ctrl or
/// Alt matches what the key types (`Ctrl++`, whatever Shift it took) or the
/// bare key with Shift as written (`Ctrl+Shift+0` is not `Ctrl+0`). Named
/// keys (`Esc`, `F1`, `Up`) match with exactly the modifiers written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

const NAMES: &[(&str, u32)] = &[
    ("Esc", sym::ESCAPE),
    ("Escape", sym::ESCAPE),
    ("Enter", sym::RETURN),
    ("Return", sym::RETURN),
    ("KP_Enter", sym::KP_ENTER),
    ("Tab", sym::TAB),
    ("Backspace", sym::BACKSPACE),
    ("BackSpace", sym::BACKSPACE),
    ("Delete", sym::DELETE),
    ("Del", sym::DELETE),
    ("Insert", sym::INSERT),
    ("Home", sym::HOME),
    ("End", sym::END),
    ("Left", sym::LEFT),
    ("Right", sym::RIGHT),
    ("Up", sym::UP),
    ("Down", sym::DOWN),
    ("PgUp", sym::PAGE_UP),
    ("PageUp", sym::PAGE_UP),
    ("Prior", sym::PAGE_UP),
    ("PgDn", sym::PAGE_DOWN),
    ("PageDown", sym::PAGE_DOWN),
    ("Next", sym::PAGE_DOWN),
    ("Menu", sym::MENU),
    ("Space", sym::SPACE),
];

/// How a named key is written in the help.
fn sym_label(s: u32) -> String {
    match s {
        sym::ESCAPE => "Esc".into(),
        sym::RETURN => "Enter".into(),
        sym::KP_ENTER => "Keypad Enter".into(),
        sym::TAB => "Tab".into(),
        sym::BACKSPACE => "Backspace".into(),
        sym::DELETE => "Delete".into(),
        sym::INSERT => "Insert".into(),
        sym::HOME => "Home".into(),
        sym::END => "End".into(),
        sym::LEFT => "Left".into(),
        sym::RIGHT => "Right".into(),
        sym::UP => "Up".into(),
        sym::DOWN => "Down".into(),
        sym::PAGE_UP => "PgUp".into(),
        sym::PAGE_DOWN => "PgDn".into(),
        sym::MENU => "Menu".into(),
        sym::SPACE => "Space".into(),
        s if (sym::F1..sym::F1 + 35).contains(&s) => format!("F{}", s - sym::F1 + 1),
        s => format!("0x{s:x}"),
    }
}

impl Chord {
    /// `"Ctrl+Shift+N"`, `"?"`, `"F1"`, `"Esc"`, `"Ctrl++"`; None when it
    /// cannot be read.
    pub fn parse(spec: &str) -> Option<Chord> {
        let spec = spec.trim();
        if spec.is_empty() {
            return None;
        }
        // The key is after the last '+', unless the key is '+' itself.
        let (mods, key) = if let Some(m) = spec.strip_suffix("++") {
            (m, "+")
        } else if spec == "+" {
            ("", "+")
        } else {
            match spec.rfind('+') {
                Some(i) => (&spec[..i], &spec[i + 1..]),
                None => ("", spec),
            }
        };
        let mut c = Chord {
            key: Key::Sym(0),
            ctrl: false,
            shift: false,
            alt: false,
        };
        for m in mods.split('+').filter(|m| !m.is_empty()) {
            match m.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "control" => c.ctrl = true,
                "shift" => c.shift = true,
                "alt" | "mod1" => c.alt = true,
                _ => return None,
            }
        }
        let mut chars = key.chars();
        c.key = match (chars.next(), chars.next()) {
            (Some(ch), None) => {
                if c.ctrl || c.alt {
                    Key::Char(ch.to_ascii_lowercase())
                } else {
                    Key::Char(ch)
                }
            }
            _ if key.eq_ignore_ascii_case("comma") => Key::Char(','),
            _ => {
                if let Some(&(_, s)) = NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(key)) {
                    Key::Sym(s)
                } else {
                    let n: u32 = key
                        .strip_prefix('F')
                        .or_else(|| key.strip_prefix('f'))?
                        .parse()
                        .ok()?;
                    if !(1..=35).contains(&n) {
                        return None;
                    }
                    Key::Sym(sym::f(n))
                }
            }
        };
        Some(c)
    }

    /// True when the key event is this chord. Super is never part of an
    /// in-app key (it belongs to the window manager).
    pub fn matches(&self, k: &KeyEv) -> bool {
        if k.logo || k.ctrl != self.ctrl || k.alt != self.alt {
            return false;
        }
        match self.key {
            Key::Sym(s) => {
                let sym = match k.sym {
                    sym::ISO_LEFT_TAB => sym::TAB,
                    s => s,
                };
                sym == s && k.shift == self.shift
            }
            Key::Char(c) if !self.ctrl && !self.alt => k.ch == Some(c),
            Key::Char(c) => {
                let base = keysym_char(k.base).map(|b| b.to_ascii_lowercase());
                if c.is_ascii_alphabetic() {
                    base == Some(c) && k.shift == self.shift
                } else {
                    // What the key types (Ctrl++ is Ctrl+Shift+= on a US
                    // layout), or the unshifted key with Shift as written
                    // (Ctrl+Shift+0 is not Ctrl+0).
                    k.ch == Some(c) || (base == Some(c) && k.shift == self.shift)
                }
            }
        }
    }

    /// How the chord is written in the help: `Ctrl+Shift+N`, `?`, `F1`.
    pub fn label(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s.push_str("Ctrl+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        if self.shift {
            s.push_str("Shift+");
        }
        match self.key {
            Key::Char(c) if self.ctrl || self.alt => s.push(c.to_ascii_uppercase()),
            Key::Char(c) => s.push(c),
            Key::Sym(k) => s.push_str(&sym_label(k)),
        }
        s
    }
}

/// The standard actions, mapped to the app's own: [`Keymap::standard`]
/// binds them to the standard keys with the standard help text.
#[derive(Clone, Copy, Debug)]
pub struct Standard<A> {
    /// `?` and `F1`: show the keys.
    pub help: A,
    /// `Esc`: close the top layer.
    pub close: A,
    /// `Ctrl+Q` (and `Ctrl+W` when `close_window` is None): quit.
    pub quit: Option<A>,
    /// `Ctrl+W`: close this window (an app with more than one).
    pub close_window: Option<A>,
    /// `/` and `Ctrl+F`: find.
    pub find: Option<A>,
}

#[derive(Clone, Debug)]
struct Entry<A> {
    /// The chords and whether each is shown in the help.
    chords: Vec<(Chord, bool)>,
    action: A,
    help: &'static str,
    section: &'static str,
}

/// An app's key table: what each key does and the line of help for it.
#[derive(Clone, Debug)]
pub struct Keymap<A> {
    entries: Vec<Entry<A>>,
    section: &'static str,
    /// Keys that could not be read (a test checks there are none).
    bad: Vec<String>,
}

impl<A: Copy + PartialEq> Default for Keymap<A> {
    fn default() -> Self {
        Self::new()
    }
}

/// One section of the help: its name and rows of (keys, what they do).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpSection {
    pub name: &'static str,
    pub rows: Vec<(String, &'static str)>,
}

impl<A: Copy + PartialEq> Keymap<A> {
    pub fn new() -> Self {
        Keymap {
            entries: Vec::new(),
            section: "General",
            bad: Vec::new(),
        }
    }

    /// The entries that follow are shown under `name` in the help.
    pub fn section(mut self, name: &'static str) -> Self {
        self.section = name;
        self
    }

    /// Bind `keys` (comma separated, the first is the main one; `~` before
    /// a key hides it from the help; the comma key is written `Comma`) to `action`. Entries are looked up in
    /// order: the first that matches wins.
    pub fn bind(mut self, keys: &str, action: A, help: &'static str) -> Self {
        let mut chords = Vec::new();
        for k in keys.split(',').map(str::trim).filter(|k| !k.is_empty()) {
            let (shown, k) = match k.strip_prefix('~') {
                Some(rest) => (false, rest),
                None => (true, k),
            };
            match Chord::parse(k) {
                Some(c) => chords.push((c, shown)),
                None => self.bad.push(k.to_string()),
            }
        }
        self.entries.push(Entry {
            chords,
            action,
            help,
            section: self.section,
        });
        self
    }

    /// The standard keys (in the "General" section, first in the table).
    pub fn standard(mut self, s: Standard<A>) -> Self {
        let keep = self.section;
        self.section = "General";
        self = self.bind(HELP_KEYS, s.help, "Show the keys");
        self = self.bind(CLOSE_KEYS, s.close, "Close the top layer");
        if let Some(f) = s.find {
            self = self.bind(FIND_KEYS, f, "Find");
        }
        match (s.quit, s.close_window) {
            (Some(q), Some(w)) => {
                self = self.bind(CLOSE_WINDOW_KEYS, w, "Close the window");
                self = self.bind(QUIT_KEYS, q, "Quit");
            }
            (Some(q), None) => {
                self = self.bind("Ctrl+Q, Ctrl+W", q, "Quit");
            }
            (None, Some(w)) => {
                self = self.bind(CLOSE_WINDOW_KEYS, w, "Close the window");
            }
            (None, None) => {}
        }
        self.section = keep;
        self
    }

    /// The action of the first entry a key matches.
    pub fn lookup(&self, k: &KeyEv) -> Option<A> {
        self.entries
            .iter()
            .find(|e| e.chords.iter().any(|(c, _)| c.matches(k)))
            .map(|e| e.action)
    }

    /// The shown keys of an action, joined by ", " (for a hint such as
    /// "No notes yet: press Ctrl+N").
    pub fn keys_for(&self, a: A) -> String {
        self.entries
            .iter()
            .filter(|e| e.action == a)
            .flat_map(|e| e.chords.iter().filter(|c| c.1).map(|c| c.0.label()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The main key of an action (the first shown), if it has one.
    pub fn key_for(&self, a: A) -> Option<String> {
        self.entries
            .iter()
            .filter(|e| e.action == a)
            .flat_map(|e| e.chords.iter().filter(|c| c.1))
            .map(|c| c.0.label())
            .next()
    }

    /// The help, section by section, in the order of the table. Entries
    /// with no shown keys or no help text are left out.
    pub fn help(&self) -> Vec<HelpSection> {
        let mut out: Vec<HelpSection> = Vec::new();
        for e in &self.entries {
            let keys: Vec<String> = e
                .chords
                .iter()
                .filter(|c| c.1)
                .map(|c| c.0.label())
                .collect();
            if keys.is_empty() || e.help.is_empty() {
                continue;
            }
            let row = (keys.join(", "), e.help);
            match out.iter_mut().find(|s| s.name == e.section) {
                Some(s) => s.rows.push(row),
                None => out.push(HelpSection {
                    name: e.section,
                    rows: vec![row],
                }),
            }
        }
        out
    }

    /// Keys that could not be read, and chords bound to two different
    /// actions (the later one never fires). Empty for a good table; an
    /// app's test asserts it.
    pub fn problems(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .bad
            .iter()
            .map(|k| format!("unreadable key {k:?}"))
            .collect();
        for (i, e) in self.entries.iter().enumerate() {
            for (c, _) in &e.chords {
                if let Some(o) = self.entries[..i]
                    .iter()
                    .find(|o| o.action != e.action && o.chords.iter().any(|(d, _)| d == c))
                {
                    out.push(format!(
                        "{} is bound to \"{}\" and \"{}\"",
                        c.label(),
                        o.help,
                        e.help
                    ));
                }
            }
        }
        out
    }
}

/// The help overlay: a card over the window with the app's key table,
/// opened by the standard help keys and closed by them, `Esc`, `q` or a
/// click outside. It scrolls when the table is taller than the window.
#[derive(Clone, Debug, Default)]
pub struct Help {
    pub open: bool,
    scroll: i32,
    max_scroll: i32,
    page: i32,
    card: Rect,
}

impl Help {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.scroll = 0;
    }

    pub fn show(&mut self) {
        self.open = true;
        self.scroll = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    /// A key while the overlay is open: every key is taken (true) so the
    /// app underneath does not act on it. False when it is closed.
    pub fn key(&mut self, k: &KeyEv) -> bool {
        if !self.open {
            return false;
        }
        let page = (self.page - 40).max(40);
        match k.sym {
            sym::UP => self.scroll -= 40,
            sym::DOWN => self.scroll += 40,
            sym::PAGE_UP => self.scroll -= page,
            sym::PAGE_DOWN | sym::SPACE => self.scroll += page,
            sym::HOME => self.scroll = 0,
            sym::END => self.scroll = self.max_scroll,
            _ => {
                let closes = k.sym == sym::ESCAPE
                    || k.sym == sym::F1
                    || (!k.ctrl && !k.alt && matches!(k.ch, Some('?') | Some('q')))
                    || (k.ctrl && !k.alt && matches!(keysym_char(k.base), Some('q') | Some('w')));
                if closes {
                    self.open = false;
                }
            }
        }
        self.scroll = self.scroll.clamp(0, self.max_scroll);
        true
    }

    /// The mouse while the overlay is open: the wheel scrolls, a click
    /// outside the card closes it. True when it was taken.
    pub fn mouse(&mut self, m: Mouse) -> bool {
        if !self.open {
            return false;
        }
        if let Mouse::Press { x, y, button } = m {
            match button {
                4 => self.scroll = (self.scroll - 40).max(0),
                5 => self.scroll = (self.scroll + 40).min(self.max_scroll),
                1 if !self.card.contains(x, y) => self.open = false,
                _ => {}
            }
        }
        true
    }

    /// Paint the overlay over `area` (normally the whole window), when it
    /// is open. Call it last in `paint`, for every tile; when it opens,
    /// closes or scrolls, redraw the whole window.
    pub fn paint<A: Copy + PartialEq>(
        &mut self,
        f: &mut Frame,
        area: Rect,
        title: &str,
        map: &Keymap<A>,
    ) {
        if !self.open {
            return;
        }
        let sections = map.help();
        paint_help(f, area, title, &sections, self);
    }
}

fn paint_help(f: &mut Frame, area: Rect, title: &str, sections: &[HelpSection], st: &mut Help) {
    let p = &f.theme.palette;
    let px = crate::look::px;
    let s = crate::look::scale();
    let body = f.text.size(f.theme.font_px * s);
    let head = f.text.size((f.theme.font_px + 3.0) * s);
    let line = body.height + px(6);
    let pad = px(20);
    let gap = px(24);
    // The widest keys and lines decide the card's width.
    let (mut keys_w, mut help_w, mut rows) = (0, 0, 0);
    for sec in sections {
        for (k, h) in &sec.rows {
            keys_w = keys_w.max(f.text.width(k, body));
            help_w = help_w.max(f.text.width(h, body));
            rows += 1;
        }
    }
    let hint = "Esc closes";
    let title_w = f.text.width(title, head);
    let content_w = (keys_w + gap + help_w).max(title_w);
    let content_h = head.height + px(6) + sections.len() as i32 * (px(8) + line) + rows * line;
    let footer = px(8) + body.height;
    let margin = px(24);
    let cw = (content_w + 2 * pad).min(area.w - 2 * margin).max(1);
    let ch = (content_h + footer + 2 * pad)
        .min(area.h - 2 * margin)
        .max(1);
    let card = Rect::new(
        area.x + (area.w - cw) / 2,
        area.y + (area.h - ch) / 2,
        cw,
        ch,
    );
    let inner = card.inset(pad);
    let view = Rect::new(inner.x, inner.y, inner.w, (inner.h - footer).max(0));
    st.card = card;
    st.page = view.h;
    st.max_scroll = (content_h - view.h).max(0);
    st.scroll = st.scroll.clamp(0, st.max_scroll);
    f.cv.tint(area, p.background, 150);
    crate::look::card(f.cv, card, p);
    let keep = f.cv.clip();
    f.cv.set_clip(keep.intersect(&view));
    let mut y = view.y - st.scroll;
    f.text.draw(f.cv, view.x, y, title, head, p.foreground);
    y += head.height + px(6);
    let keys_col = keys_w.min(view.w / 2);
    let hx = view.x + keys_col + gap;
    for sec in sections {
        y += px(8);
        if y + line > view.y && y < view.bottom() {
            f.text.draw(f.cv, view.x, y, sec.name, body, p.accent);
        }
        y += line;
        for (k, h) in &sec.rows {
            if y + line > view.y && y < view.bottom() {
                let k = f.text.ellipsize(k, body, keys_col);
                f.text.draw(f.cv, view.x, y, &k, body, p.foreground);
                let h = f.text.ellipsize(h, body, (view.right() - hx).max(0));
                f.text.draw(f.cv, hx, y, &h, body, p.muted);
            }
            y += line;
        }
    }
    f.cv.set_clip(keep);
    let hint = if st.max_scroll > 0 {
        "Esc closes, Up and Down scroll"
    } else {
        hint
    };
    let hint = f.text.ellipsize(hint, body, inner.w);
    let w = f.text.width(&hint, body);
    f.text.draw(
        f.cv,
        inner.right() - w,
        inner.bottom() - body.height,
        &hint,
        body,
        p.muted,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(sym: u32, ctrl: bool, shift: bool) -> KeyEv {
        KeyEv {
            sym,
            ctrl,
            shift,
            alt: false,
            logo: false,
            base: if (0x41..=0x5a).contains(&sym) {
                sym + 0x20
            } else {
                sym
            },
            ch: keysym_char(sym),
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum A {
        Help,
        Close,
        Quit,
        Win,
        Find,
        New,
        Open,
        Old,
    }

    fn map() -> Keymap<A> {
        Keymap::new()
            .standard(Standard {
                help: A::Help,
                close: A::Close,
                quit: Some(A::Quit),
                close_window: None,
                find: Some(A::Find),
            })
            .section("Notes")
            .bind("Ctrl+N", A::New, "New note")
            .bind("Enter, ~KP_Enter", A::Open, "Open")
            .bind("Ctrl+Shift+O", A::Old, "Old key")
    }

    #[test]
    fn parses_and_labels() {
        for (spec, label) in [
            ("?", "?"),
            ("F1", "F1"),
            ("esc", "Esc"),
            ("Ctrl+Q", "Ctrl+Q"),
            ("ctrl+q", "Ctrl+Q"),
            ("Ctrl+Shift+N", "Ctrl+Shift+N"),
            ("Ctrl+N", "Ctrl+N"),
            ("/", "/"),
            ("Ctrl++", "Ctrl++"),
            ("+", "+"),
            ("Shift+Tab", "Shift+Tab"),
            ("Alt+Left", "Alt+Left"),
            ("F12", "F12"),
            ("PgDn", "PgDn"),
            ("Space", "Space"),
        ] {
            let c = Chord::parse(spec).unwrap_or_else(|| panic!("{spec}"));
            assert_eq!(c.label(), label, "{spec}");
            assert_eq!(Chord::parse(&c.label()), Some(c), "{spec} round trip");
        }
        assert_eq!(Chord::parse("Hyper+X"), None);
        assert_eq!(Chord::parse("F99"), None);
        assert_eq!(Chord::parse(""), None);
        // Letters with Ctrl are case blind; Shift is written out.
        assert_eq!(Chord::parse("Ctrl+N"), Chord::parse("Ctrl+n"));
        assert_eq!(Chord::parse("Ctrl+N").map(|c| c.shift), Some(false));
        assert_eq!(Chord::parse("Comma").map(|c| c.key), Some(Key::Char(',')));
    }

    #[test]
    fn standard_keys_match() {
        let m = map();
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        // ? is Shift+/ on a US layout.
        assert_eq!(m.lookup(&ev('?' as u32, false, true)), Some(A::Help));
        assert_eq!(m.lookup(&ev(sym::F1, false, false)), Some(A::Help));
        assert_eq!(m.lookup(&ev(sym::ESCAPE, false, false)), Some(A::Close));
        assert_eq!(m.lookup(&ev('q' as u32, true, false)), Some(A::Quit));
        assert_eq!(m.lookup(&ev('w' as u32, true, false)), Some(A::Quit));
        assert_eq!(m.lookup(&ev('/' as u32, false, false)), Some(A::Find));
        assert_eq!(m.lookup(&ev('f' as u32, true, false)), Some(A::Find));
        assert_eq!(m.lookup(&ev(sym::KP_ENTER, false, false)), Some(A::Open));
        // Plain q is not quit; Shift+Esc is not Esc; Super never matches.
        assert_eq!(m.lookup(&ev('q' as u32, false, false)), None);
        assert_eq!(m.lookup(&ev(sym::ESCAPE, false, true)), None);
        let mut s = ev(sym::ESCAPE, false, false);
        s.logo = true;
        assert_eq!(m.lookup(&s), None);
        // Ctrl+Shift+O, typed as Ctrl+Shift+o (keysym O, base o).
        assert_eq!(m.lookup(&ev('O' as u32, true, true)), Some(A::Old));
        assert_eq!(m.lookup(&ev('o' as u32, true, false)), None);
        // Ctrl with a symbol: what the key types, or the bare key with
        // Shift as written.
        let z: Keymap<A> =
            Keymap::new()
                .bind("Ctrl+0", A::New, "Reset")
                .bind("Ctrl++", A::Open, "Larger");
        let mut shift0 = ev(')' as u32, true, true);
        shift0.base = '0' as u32;
        assert_eq!(z.lookup(&shift0), None);
        assert_eq!(z.lookup(&ev('0' as u32, true, false)), Some(A::New));
        let mut plus = ev('+' as u32, true, true);
        plus.base = '=' as u32;
        assert_eq!(z.lookup(&plus), Some(A::Open));
    }

    #[test]
    fn help_comes_from_the_table() {
        let m = map();
        let h = m.help();
        assert_eq!(h[0].name, "General");
        assert_eq!(h[0].rows[0], ("?, F1".to_string(), "Show the keys"));
        assert_eq!(h[0].rows[3], ("Ctrl+Q, Ctrl+W".to_string(), "Quit"));
        assert_eq!(h[1].name, "Notes");
        // The hidden alias is not shown.
        assert_eq!(h[1].rows[1], ("Enter".to_string(), "Open"));
        assert_eq!(m.keys_for(A::New), "Ctrl+N");
        assert_eq!(m.key_for(A::Help).as_deref(), Some("?"));
    }

    #[test]
    fn close_window_apart_from_quit() {
        let m: Keymap<A> = Keymap::new().standard(Standard {
            help: A::Help,
            close: A::Close,
            quit: Some(A::Quit),
            close_window: Some(A::Win),
            find: None,
        });
        assert_eq!(m.lookup(&ev('w' as u32, true, false)), Some(A::Win));
        assert_eq!(m.lookup(&ev('q' as u32, true, false)), Some(A::Quit));
        assert_eq!(m.lookup(&ev('/' as u32, false, false)), None);
    }

    #[test]
    fn problems_are_found() {
        let m: Keymap<A> = Keymap::new()
            .bind("Ctrl+N", A::New, "New")
            .bind("Ctrl+N", A::Open, "Open")
            .bind("Hyper+X", A::Old, "Old");
        let p = m.problems();
        assert_eq!(p.len(), 2, "{p:?}");
    }

    #[test]
    fn overlay_paints_the_same_tile_by_tile() {
        let font = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf";
        let Ok(mut text) = crate::text::Text::new(Some(font)) else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("nirukit-help-{}", std::process::id()));
        let theme = crate::theme::load_from(&dir, Some("niru-nord"));
        let m = map();
        let (w, h) = (520, 300);
        let mut help = Help::default();
        help.show();
        let mut whole = crate::canvas::Canvas::new(w, h);
        help.paint(
            &mut Frame {
                cv: &mut whole,
                text: &mut text,
                theme: &theme,
            },
            Rect::new(0, 0, w, h),
            "Keys",
            &m,
        );
        // The card is centred and holds the title in the foreground colour.
        assert!(help.card.x > 0 && help.card.y > 0);
        assert_eq!(help.card.x * 2 + help.card.w, w);
        let mut tile = crate::canvas::Canvas::with_capacity((w * 64) as usize);
        for y in (0..h).step_by(64) {
            let t = Rect::new(0, y, w, 64.min(h - y));
            tile.set_tile(t);
            tile.fill(t, 0);
            help.paint(
                &mut Frame {
                    cv: &mut tile,
                    text: &mut text,
                    theme: &theme,
                },
                Rect::new(0, 0, w, h),
                "Keys",
                &m,
            );
            for py in t.y..t.bottom() {
                for px in 0..w {
                    assert_eq!(tile.get(px, py), whole.get(px, py), "({px}, {py})");
                }
            }
        }
        // A window too short for the table scrolls.
        let mut small = crate::canvas::Canvas::new(400, 160);
        help.paint(
            &mut Frame {
                cv: &mut small,
                text: &mut text,
                theme: &theme,
            },
            Rect::new(0, 0, 400, 160),
            "Keys",
            &m,
        );
        assert!(help.max_scroll > 0);
        let end = KeyEv {
            sym: sym::END,
            ctrl: false,
            shift: false,
            alt: false,
            logo: false,
            base: sym::END,
            ch: None,
        };
        help.key(&end);
        assert_eq!(help.scroll, help.max_scroll);
    }

    #[test]
    fn overlay_takes_every_key_and_closes() {
        let mut h = Help::default();
        assert!(!h.key(&ev('x' as u32, false, false)));
        h.toggle();
        assert!(h.key(&ev('x' as u32, false, false)));
        assert!(h.open);
        assert!(h.key(&ev(sym::ESCAPE, false, false)));
        assert!(!h.open);
        h.show();
        h.key(&ev('?' as u32, false, true));
        assert!(!h.open);
    }
}
