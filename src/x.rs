//! The X11 side: one window (normal, a desktop widget, or override
//! redirect), a keyboard map, mouse cursors, and sending tiles of the
//! picture with MIT-SHM (one shared segment the size of the largest tile)
//! or, without it, `PutImage` in slices that fit the request size.
//!
//! More windows of the same program ([`X::open_sub`]): a second normal
//! window, a pop-up menu, a label that follows the pointer, a tray icon.
//! Each has its own size, map state and damage; the shell paints damaged
//! ones through [`crate::shell::App::paint_window`].
use crate::canvas::{Canvas, Rect};
use crate::clip::Clip;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::properties::{WmHints, WmSizeHints};
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// Pixels of the largest tile (1 MiB of memory).
pub const TILE_PIXELS: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Normal,
    /// _NET_WM_WINDOW_TYPE_DESKTOP, sticky, below, skip taskbar and pager,
    /// no input focus: a conky-like widget.
    Desktop,
    /// Override redirect: no window manager at all; it lowers itself.
    Override,
}

pub struct Atoms {
    pub wm_protocols: Atom,
    pub wm_delete: Atom,
    pub net_wm_name: Atom,
    pub net_wm_icon: Atom,
    pub net_wm_pid: Atom,
    pub utf8: Atom,
    pub niruwm_theme: Atom,
    pub net_active: Atom,
    pub net_wm_window_type: Atom,
    pub net_wm_window_type_desktop: Atom,
    pub net_wm_state: Atom,
    pub net_wm_state_sticky: Atom,
    pub net_wm_state_below: Atom,
    pub net_wm_state_skip_taskbar: Atom,
    pub net_wm_state_skip_pager: Atom,
    pub net_wm_desktop: Atom,
    pub net_supporting_wm_check: Atom,
    pub motif_wm_hints: Atom,
    pub clipboard: Atom,
    pub targets: Atom,
    pub sel_prop: Atom,
}

struct Shm {
    seg: u32,
    addr: *mut u8,
}

/// Mouse pointer shapes from the core cursor font.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Arrow,
    Hand,
    /// The I-beam over editable text.
    Text,
    /// The four-way arrow over something that can be dragged around.
    Move,
}

pub struct X {
    pub c: RustConnection,
    pub root: Window,
    pub win: Window,
    pub depth: u8,
    pub screen: (i32, i32),
    pub kind: Kind,
    gc: Gcontext,
    pub atoms: Atoms,
    shm: Option<Shm>,
    min_keycode: u8,
    per: u8,
    keysyms: Vec<u32>,
    cursors: [u32; 4],
    pointer: Pointer,
    screen_no: usize,
    class: String,
    ext: Option<Ext>,
    subs: Vec<Sub>,
    pub(crate) clip: Clip,
}

/// The atoms of selections, drag and drop and the system tray, asked for
/// the first time something needs them ([`X::ext`]): apps that use none of
/// it start as before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ext {
    pub utf8: Atom,
    pub clipboard: Atom,
    pub targets: Atom,
    pub incr: Atom,
    pub text: Atom,
    pub uri_list: Atom,
    pub gnome_copied: Atom,
    pub png: Atom,
    pub xdnd_aware: Atom,
    pub xdnd_enter: Atom,
    pub xdnd_position: Atom,
    pub xdnd_status: Atom,
    pub xdnd_leave: Atom,
    pub xdnd_drop: Atom,
    pub xdnd_finished: Atom,
    pub xdnd_selection: Atom,
    pub xdnd_type_list: Atom,
    pub xdnd_copy: Atom,
    pub xdnd_move: Atom,
    /// Where dropped data is read into (`_NIRUKIT_DND`).
    pub dnd_prop: Atom,
    /// `_NET_SYSTEM_TRAY_Sn` of this screen.
    pub tray_selection: Atom,
    pub tray_opcode: Atom,
    pub manager: Atom,
    pub xembed_info: Atom,
    pub net_wm_window_type_popup_menu: Atom,
}

/// The kinds of further windows ([`X::open_sub`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubKind {
    /// A second top-level window the window manager manages (same
    /// `WM_CLASS`, its own title, closed with [`crate::shell::App::sub_close`]).
    Normal,
    /// A pop-up menu: override redirect, save-under, keys and buttons,
    /// `_NET_WM_WINDOW_TYPE_POPUP_MENU`. [`X::grab_popup`] holds the pointer
    /// and keys while it is up.
    Popup,
    /// A label that follows the pointer (a drag's): override redirect,
    /// save-under, no input.
    Label,
    /// A system tray icon (XEmbed), see [`crate::tray::Tray`].
    Tray,
}

/// A further window: where it opens, its size, title and kind.
pub struct SubSpec<'a> {
    pub kind: SubKind,
    pub pos: (i32, i32),
    pub size: (u16, u16),
    pub title: &'a str,
}

/// A further window of the program and what is known of it.
#[derive(Clone, Copy, Debug)]
pub struct Sub {
    pub win: Window,
    pub kind: SubKind,
    pub w: i32,
    pub h: i32,
    pub mapped: bool,
    damaged: bool,
}

pub struct Spec<'a> {
    pub pos: (i32, i32),
    pub size: (u16, u16),
    pub min: (i32, i32),
    pub title: &'a str,
    /// `WM_CLASS`: "name" for both instance and class, or "name\0Class"
    /// to set them apart.
    pub class: &'a str,
    pub kind: Kind,
}

impl X {
    pub fn open(sp: &Spec) -> Res<Self> {
        let (c, screen) = x11rb::connect(None)?;
        Self::open_with(c, screen, sp)
    }

    /// Open the window on a connection made earlier (one connection per
    /// start: a second connect costs as much as the rest of the start).
    pub fn open_with(c: RustConnection, screen: usize, sp: &Spec) -> Res<Self> {
        let s = &c.setup().roots[screen];
        let root = s.root;
        let depth = s.root_depth;
        let visual = s.root_visual;
        let scr = (s.width_in_pixels as i32, s.height_in_pixels as i32);
        // Ask for all atoms first and wait once: one round trip.
        let names = [
            "WM_PROTOCOLS",
            "WM_DELETE_WINDOW",
            "_NET_WM_NAME",
            "_NET_WM_ICON",
            "_NET_WM_PID",
            "UTF8_STRING",
            "_NIRUWM_THEME",
            "_NET_ACTIVE_WINDOW",
            "_NET_WM_WINDOW_TYPE",
            "_NET_WM_WINDOW_TYPE_DESKTOP",
            "_NET_WM_STATE",
            "_NET_WM_STATE_STICKY",
            "_NET_WM_STATE_BELOW",
            "_NET_WM_STATE_SKIP_TASKBAR",
            "_NET_WM_STATE_SKIP_PAGER",
            "_NET_WM_DESKTOP",
            "_NET_SUPPORTING_WM_CHECK",
            "_MOTIF_WM_HINTS",
            "CLIPBOARD",
            "TARGETS",
            "_NIRUKIT_SELECTION",
        ];
        let cookies: Vec<_> = names
            .iter()
            .map(|n| c.intern_atom(false, n.as_bytes()))
            .collect::<Result<_, _>>()?;
        let mut g = Vec::with_capacity(names.len());
        for ck in cookies {
            g.push(ck.reply()?.atom);
        }
        let atoms = Atoms {
            wm_protocols: g[0],
            wm_delete: g[1],
            net_wm_name: g[2],
            net_wm_icon: g[3],
            net_wm_pid: g[4],
            utf8: g[5],
            niruwm_theme: g[6],
            net_active: g[7],
            net_wm_window_type: g[8],
            net_wm_window_type_desktop: g[9],
            net_wm_state: g[10],
            net_wm_state_sticky: g[11],
            net_wm_state_below: g[12],
            net_wm_state_skip_taskbar: g[13],
            net_wm_state_skip_pager: g[14],
            net_wm_desktop: g[15],
            net_supporting_wm_check: g[16],
            motif_wm_hints: g[17],
            clipboard: g[18],
            targets: g[19],
            sel_prop: g[20],
        };
        let win = c.generate_id()?;
        let mut events = EventMask::EXPOSURE
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::LEAVE_WINDOW
            | EventMask::STRUCTURE_NOTIFY
            | EventMask::VISIBILITY_CHANGE;
        if sp.kind == Kind::Normal {
            events |= EventMask::KEY_PRESS | EventMask::FOCUS_CHANGE | EventMask::PROPERTY_CHANGE;
        }
        let mut aux = CreateWindowAux::new()
            .background_pixel(s.black_pixel)
            .bit_gravity(Gravity::NORTH_WEST)
            .event_mask(events);
        if sp.kind == Kind::Override {
            aux = aux.override_redirect(1);
        }
        c.create_window(
            depth,
            win,
            root,
            sp.pos.0 as i16,
            sp.pos.1 as i16,
            sp.size.0,
            sp.size.1,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &aux,
        )?;
        // The theme property on the root window changes when the user picks
        // another NIRU theme.
        c.change_window_attributes(
            root,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        let wm_class = wm_class(sp.class);
        c.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            wm_class.as_bytes(),
        )?;
        c.change_property32(
            PropMode::REPLACE,
            win,
            atoms.wm_protocols,
            AtomEnum::ATOM,
            &[atoms.wm_delete],
        )?;
        c.change_property32(
            PropMode::REPLACE,
            win,
            atoms.net_wm_pid,
            AtomEnum::CARDINAL,
            &[std::process::id()],
        )?;
        let mut hints = WmSizeHints::new();
        hints.min_size = Some(sp.min);
        if sp.kind != Kind::Normal {
            hints.position = Some((
                x11rb::properties::WmSizeHintsSpecification::UserSpecified,
                sp.pos.0,
                sp.pos.1,
            ));
            hints.size = Some((
                x11rb::properties::WmSizeHintsSpecification::UserSpecified,
                sp.size.0 as i32,
                sp.size.1 as i32,
            ));
        }
        hints.set_normal_hints(&c, win)?;
        if sp.kind != Kind::Normal {
            // A widget: desktop type, on every workspace, below everything,
            // out of task bars and pagers, never focused, no decorations.
            let a = &atoms;
            c.change_property32(
                PropMode::REPLACE,
                win,
                a.net_wm_window_type,
                AtomEnum::ATOM,
                &[a.net_wm_window_type_desktop],
            )?;
            c.change_property32(
                PropMode::REPLACE,
                win,
                a.net_wm_state,
                AtomEnum::ATOM,
                &[
                    a.net_wm_state_sticky,
                    a.net_wm_state_below,
                    a.net_wm_state_skip_taskbar,
                    a.net_wm_state_skip_pager,
                ],
            )?;
            c.change_property32(
                PropMode::REPLACE,
                win,
                a.net_wm_desktop,
                AtomEnum::CARDINAL,
                &[0xffff_ffff],
            )?;
            let mut wh = WmHints::new();
            wh.input = Some(false);
            wh.set(&c, win)?;
            // flags=decorations, decorations=0
            c.change_property32(
                PropMode::REPLACE,
                win,
                a.motif_wm_hints,
                a.motif_wm_hints,
                &[2, 0, 0, 0, 0],
            )?;
        }
        let gc = c.generate_id()?;
        c.create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0))?;
        let setup = c.setup();
        let (min_keycode, max_keycode) = (setup.min_keycode, setup.max_keycode);
        let map = c
            .get_keyboard_mapping(min_keycode, max_keycode - min_keycode + 1)?
            .reply()?;
        let cursors = make_cursors(&c);
        let mut x = X {
            c,
            root,
            win,
            depth,
            screen: scr,
            kind: sp.kind,
            gc,
            atoms,
            shm: None,
            min_keycode,
            per: map.keysyms_per_keycode,
            keysyms: map.keysyms,
            cursors,
            pointer: Pointer::Arrow,
            screen_no: screen,
            class: wm_class,
            ext: None,
            subs: Vec::new(),
            clip: Clip::default(),
        };
        x.make_shm();
        x.set_title(sp.title)?;
        Ok(x)
    }

    fn make_shm(&mut self) {
        let ok = std::env::var_os("NIRU_NO_SHM").is_none()
            && self
                .c
                .extension_information(x11rb::protocol::shm::X11_EXTENSION_NAME)
                .ok()
                .flatten()
                .is_some()
            && self
                .c
                .shm_query_version()
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some();
        if !ok {
            return;
        }
        let size = TILE_PIXELS * 4;
        unsafe {
            let id = libc::shmget(libc::IPC_PRIVATE, size, libc::IPC_CREAT | 0o600);
            if id < 0 {
                return;
            }
            let addr = libc::shmat(id, std::ptr::null(), 0);
            if addr as isize == -1 {
                libc::shmctl(id, libc::IPC_RMID, std::ptr::null_mut());
                return;
            }
            let Ok(seg) = self.c.generate_id() else {
                return;
            };
            let attached = self
                .c
                .shm_attach(seg, id as u32, false)
                .ok()
                .and_then(|ck| ck.check().ok())
                .is_some();
            // Removed now: the segment lives until both sides detach, so a
            // crash cannot leak it.
            libc::shmctl(id, libc::IPC_RMID, std::ptr::null_mut());
            if !attached {
                libc::shmdt(addr);
                return;
            }
            self.shm = Some(Shm {
                seg,
                addr: addr as *mut u8,
            });
        }
    }

    /// The canvas to draw tiles into: the shared segment, or memory of its
    /// own without MIT-SHM.
    pub fn canvas(&self) -> Canvas {
        match &self.shm {
            Some(s) => unsafe { Canvas::from_raw(s.addr as *mut u32, TILE_PIXELS) },
            None => Canvas::with_capacity(TILE_PIXELS),
        }
    }

    /// A canvas over the shared segment from pixel `offset` on: several
    /// tiles of one frame are packed into the segment and sent with one
    /// round trip at the end (see [`X::sync`]).
    pub fn canvas_at(&self, offset: usize) -> Option<Canvas> {
        let s = self.shm.as_ref()?;
        if offset >= TILE_PIXELS {
            return None;
        }
        Some(unsafe { Canvas::from_raw((s.addr as *mut u32).add(offset), TILE_PIXELS - offset) })
    }

    /// Wait until the server has read every tile sent so far.
    pub fn sync(&mut self) -> Res<()> {
        self.c.get_input_focus()?.reply()?;
        Ok(())
    }

    /// Ask the window manager to show and focus the window.
    pub fn activate(&self) -> Res<()> {
        self.c.map_window(self.win)?;
        let ev = ClientMessageEvent::new(
            32,
            self.win,
            self.atoms.net_active,
            [2u32, x11rb::CURRENT_TIME, 0, 0, 0],
        );
        self.c.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        )?;
        self.c.flush()?;
        Ok(())
    }

    /// Ask the window manager to put the window in full screen or take it
    /// out (`_NET_WM_STATE_FULLSCREEN`). The atom is asked for here, not at
    /// the start, so apps that never go full screen pay nothing.
    pub fn set_fullscreen(&self, on: bool) -> Res<()> {
        let full = self
            .c
            .intern_atom(false, b"_NET_WM_STATE_FULLSCREEN")?
            .reply()?
            .atom;
        let ev = ClientMessageEvent::new(
            32,
            self.win,
            self.atoms.net_wm_state,
            [u32::from(on), full, 0, 1, 0],
        );
        self.c.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        )?;
        self.c.flush()?;
        Ok(())
    }

    /// Own the CLIPBOARD so other programs can paste our text.
    pub fn own_clipboard(&self) -> Res<()> {
        self.c
            .set_selection_owner(self.win, self.atoms.clipboard, x11rb::CURRENT_TIME)?;
        self.c.flush()?;
        Ok(())
    }

    /// Ask the CLIPBOARD owner for UTF-8 text; the answer comes as a
    /// SelectionNotify, read with [`X::take_selection`].
    pub fn request_clipboard(&self) -> Res<()> {
        self.c.convert_selection(
            self.win,
            self.atoms.clipboard,
            self.atoms.utf8,
            self.atoms.sel_prop,
            x11rb::CURRENT_TIME,
        )?;
        self.c.flush()?;
        Ok(())
    }

    /// The text a SelectionNotify delivered (up to 4 MiB), deleted after
    /// reading.
    pub fn take_selection(&self) -> Option<String> {
        let r = self
            .c
            .get_property(
                true,
                self.win,
                self.atoms.sel_prop,
                AtomEnum::ANY,
                0,
                1 << 20,
            )
            .ok()?
            .reply()
            .ok()?;
        (!r.value.is_empty()).then(|| String::from_utf8_lossy(&r.value).into_owned())
    }

    /// Answer a paste request with plain text (TARGETS, UTF8_STRING and
    /// STRING); anything else is refused.
    pub fn answer_text(&self, e: &SelectionRequestEvent, text: &str) -> Res<()> {
        let a = &self.atoms;
        let mut prop = if e.property == x11rb::NONE {
            e.target
        } else {
            e.property
        };
        if e.target == a.targets {
            let t = [a.targets, a.utf8, u32::from(AtomEnum::STRING)];
            self.c
                .change_property32(PropMode::REPLACE, e.requestor, prop, AtomEnum::ATOM, &t)?;
        } else if e.target == a.utf8 || e.target == u32::from(AtomEnum::STRING) {
            self.c.change_property8(
                PropMode::REPLACE,
                e.requestor,
                prop,
                e.target,
                text.as_bytes(),
            )?;
        } else {
            prop = x11rb::NONE;
        }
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

    /// Own the single-instance selection `name` with this window and
    /// return the atom of the request property `prop`.
    pub fn claim(&self, name: Option<&str>, prop: &str) -> Res<Option<Atom>> {
        let Some(name) = name else { return Ok(None) };
        let sel = self.c.intern_atom(false, name.as_bytes())?.reply()?.atom;
        self.c
            .set_selection_owner(self.win, sel, x11rb::CURRENT_TIME)?;
        let p = self.c.intern_atom(false, prop.as_bytes())?.reply()?.atom;
        Ok(Some(p))
    }

    /// Read and delete a string property of the window.
    pub fn take_string(&self, atom: Atom) -> Option<String> {
        let r = self
            .c
            .get_property(true, self.win, atom, AtomEnum::ANY, 0, 256)
            .ok()?
            .reply()
            .ok()?;
        if r.value.is_empty() {
            return None;
        }
        Some(String::from_utf8_lossy(&r.value).into_owned())
    }

    pub fn has_shm(&self) -> bool {
        self.shm.is_some()
    }

    pub fn set_title(&self, title: &str) -> Res<()> {
        self.c.change_property8(
            PropMode::REPLACE,
            self.win,
            self.atoms.net_wm_name,
            self.atoms.utf8,
            title.as_bytes(),
        )?;
        self.c.change_property8(
            PropMode::REPLACE,
            self.win,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            title.as_bytes(),
        )?;
        Ok(())
    }

    /// `_NET_WM_ICON`: width, height, then ARGB pixels, for every size.
    /// No sizes: the window keeps no icon property at all.
    pub fn set_icon(&self, sizes: &[(u32, u32, Vec<u32>)]) -> Res<()> {
        if sizes.is_empty() {
            return Ok(());
        }
        let mut data = Vec::new();
        for (w, h, px) in sizes {
            data.push(*w);
            data.push(*h);
            data.extend_from_slice(px);
        }
        self.c.change_property32(
            PropMode::REPLACE,
            self.win,
            self.atoms.net_wm_icon,
            AtomEnum::CARDINAL,
            &data,
        )?;
        Ok(())
    }

    pub fn map(&self) -> Res<()> {
        self.c.map_window(self.win)?;
        if self.kind != Kind::Normal {
            self.lower();
        }
        self.c.flush()?;
        Ok(())
    }

    /// Put the window at the bottom of the stack (widgets).
    pub fn lower(&self) {
        let _ = self.c.configure_window(
            self.win,
            &ConfigureWindowAux::new().stack_mode(StackMode::BELOW),
        );
    }

    pub fn move_resize(&self, pos: Option<(i32, i32)>, w: u32, h: u32) {
        let mut aux = ConfigureWindowAux::new().width(w).height(h);
        if let Some((x, y)) = pos {
            aux = aux.x(x).y(y);
        }
        let _ = self.c.configure_window(self.win, &aux);
        if self.kind != Kind::Normal {
            // Keep the size hints in step so a manager keeps the size.
            let mut hints = WmSizeHints::new();
            hints.min_size = Some((w as i32, h as i32));
            hints.max_size = Some((w as i32, h as i32));
            if let Some((x, y)) = pos {
                hints.position = Some((
                    x11rb::properties::WmSizeHintsSpecification::UserSpecified,
                    x,
                    y,
                ));
            }
            let _ = hints.set_normal_hints(&self.c, self.win);
        }
    }

    pub fn set_pointer(&mut self, p: Pointer) {
        if p == self.pointer {
            return;
        }
        self.pointer = p;
        let cur = self.cursors[p as usize];
        if cur != 0 {
            let _ = self
                .c
                .change_window_attributes(self.win, &ChangeWindowAttributesAux::new().cursor(cur));
        }
    }

    fn prop(&self, w: Window, atom: Atom, max: u32) -> Option<GetPropertyReply> {
        self.c
            .get_property(false, w, atom, AtomEnum::ANY, 0, max)
            .ok()?
            .reply()
            .ok()
    }

    pub fn root_theme(&self) -> Option<String> {
        let r = self.prop(self.root, self.atoms.niruwm_theme, 64)?;
        let s = String::from_utf8(r.value).ok()?;
        (!s.is_empty()).then_some(s)
    }

    /// The window manager's name (EWMH supporting window), asked once.
    pub fn wm_name(&self) -> Option<String> {
        let r = self.prop(self.root, self.atoms.net_supporting_wm_check, 1)?;
        let w = r.value32()?.next()?;
        let n = self.prop(w, self.atoms.net_wm_name, 64)?;
        let s = String::from_utf8_lossy(&n.value).trim().to_string();
        (!s.is_empty()).then_some(s)
    }

    /// The keysym of a key, with Shift (column 1) or AltGr (columns 4/5).
    /// The keyboard mapping: the first keycode, keysyms per keycode, and
    /// every keysym.
    pub fn keymap(&self) -> (u8, u8, &[u32]) {
        (self.min_keycode, self.per, &self.keysyms)
    }

    /// Read the keyboard mapping again (the layout changed).
    pub fn reload_keymap(&mut self) {
        let setup = self.c.setup();
        let (lo, hi) = (setup.min_keycode, setup.max_keycode);
        if let Ok(Ok(map)) = self
            .c
            .get_keyboard_mapping(lo, hi - lo + 1)
            .map(|c| c.reply())
        {
            self.min_keycode = lo;
            self.per = map.keysyms_per_keycode;
            self.keysyms = map.keysyms;
        }
    }

    pub fn keysym(&self, keycode: u8, state: KeyButMask) -> u32 {
        let idx = (keycode.saturating_sub(self.min_keycode)) as usize * self.per as usize;
        let shift = state.contains(KeyButMask::SHIFT) ^ state.contains(KeyButMask::LOCK);
        let altgr = state.contains(KeyButMask::MOD5);
        let col = match (altgr, shift) {
            (true, false) => 4,
            (true, true) => 5,
            (false, true) => 1,
            (false, false) => 0,
        };
        let get = |c: usize| self.keysyms.get(idx + c).copied().unwrap_or(0);
        let k = get(col);
        if k != 0 {
            return k;
        }
        let base = get(if altgr { 4 } else { 0 });
        if base != 0 {
            if shift && (0x61..=0x7a).contains(&base) {
                return base - 0x20;
            }
            return base;
        }
        get(0)
    }

    /// Send the canvas's tile, drawn at pixel `offset` of the shared
    /// segment. With MIT-SHM the caller syncs before that memory is drawn
    /// into again.
    pub fn present(&mut self, cv: &Canvas, offset: usize) -> Res<()> {
        let t = cv.tile;
        if t.is_empty() {
            return Ok(());
        }
        if let Some(s) = &self.shm {
            self.c.shm_put_image(
                self.win,
                self.gc,
                t.w as u16,
                t.h as u16,
                0,
                0,
                t.w as u16,
                t.h as u16,
                t.x as i16,
                t.y as i16,
                self.depth,
                ImageFormat::Z_PIXMAP.into(),
                false,
                s.seg,
                (offset * 4) as u32,
            )?;
        } else {
            let bytes = cv.as_bytes();
            let max = self.c.maximum_request_bytes().saturating_sub(64).max(4096);
            let row_bytes = t.w as usize * 4;
            let rows = (max / row_bytes).max(1);
            let mut y = 0usize;
            while y < t.h as usize {
                let n = rows.min(t.h as usize - y);
                self.c.put_image(
                    ImageFormat::Z_PIXMAP,
                    self.win,
                    self.gc,
                    t.w as u16,
                    n as u16,
                    t.x as i16,
                    (t.y + y as i32) as i16,
                    0,
                    self.depth,
                    &bytes[y * row_bytes..(y + n) * row_bytes],
                )?;
                y += n;
            }
        }
        Ok(())
    }

    /// Split `r` into tiles that fit the canvas.
    pub fn tiles(r: Rect, out: &mut Vec<Rect>) {
        if r.is_empty() {
            return;
        }
        let rows = (TILE_PIXELS as i32 / r.w.max(1)).max(1);
        let mut y = r.y;
        while y < r.bottom() {
            let h = rows.min(r.bottom() - y);
            out.push(Rect::new(r.x, y, r.w.min(TILE_PIXELS as i32), h));
            y += h;
        }
    }
}

// ------------------------------------------------------------ more windows

impl X {
    /// The atoms of selections, drag and drop and the tray, asked for in
    /// one round trip the first time.
    pub fn ext(&mut self) -> Ext {
        if let Some(e) = self.ext {
            return e;
        }
        let tray = format!("_NET_SYSTEM_TRAY_S{}", self.screen_no);
        let names: [&str; 22] = [
            "INCR",
            "TEXT",
            "text/uri-list",
            "x-special/gnome-copied-files",
            "image/png",
            "XdndAware",
            "XdndEnter",
            "XdndPosition",
            "XdndStatus",
            "XdndLeave",
            "XdndDrop",
            "XdndFinished",
            "XdndSelection",
            "XdndTypeList",
            "XdndActionCopy",
            "XdndActionMove",
            "_NIRUKIT_DND",
            &tray,
            "_NET_SYSTEM_TRAY_OPCODE",
            "MANAGER",
            "_XEMBED_INFO",
            "_NET_WM_WINDOW_TYPE_POPUP_MENU",
        ];
        // Ask for all and wait once: one round trip.
        let cookies: Vec<_> = names
            .iter()
            .map(|n| self.c.intern_atom(false, n.as_bytes()))
            .collect();
        let mut g = [0u32; 22];
        for (i, ck) in cookies.into_iter().enumerate() {
            g[i] = ck
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|r| r.atom)
                .unwrap_or(0);
        }
        let e = Ext {
            utf8: self.atoms.utf8,
            clipboard: self.atoms.clipboard,
            targets: self.atoms.targets,
            incr: g[0],
            text: g[1],
            uri_list: g[2],
            gnome_copied: g[3],
            png: g[4],
            xdnd_aware: g[5],
            xdnd_enter: g[6],
            xdnd_position: g[7],
            xdnd_status: g[8],
            xdnd_leave: g[9],
            xdnd_drop: g[10],
            xdnd_finished: g[11],
            xdnd_selection: g[12],
            xdnd_type_list: g[13],
            xdnd_copy: g[14],
            xdnd_move: g[15],
            dnd_prop: g[16],
            tray_selection: g[17],
            tray_opcode: g[18],
            manager: g[19],
            xembed_info: g[20],
            net_wm_window_type_popup_menu: g[21],
        };
        self.ext = Some(e);
        e
    }

    /// An atom by name (a round trip; 0 when the server refuses).
    pub fn atom(&self, name: &str) -> Atom {
        self.c
            .intern_atom(false, name.as_bytes())
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.atom)
            .unwrap_or(0)
    }

    /// The screen number of the connection.
    pub fn screen_no(&self) -> usize {
        self.screen_no
    }

    /// Open a further window (unmapped; [`X::show_sub`] shows it, a tray
    /// icon is shown by the tray).
    pub fn open_sub(&mut self, sp: &SubSpec) -> Res<Window> {
        let ext = self.ext();
        let c = &self.c;
        let s = &c.setup().roots[self.screen_no];
        let (black, visual) = (s.black_pixel, s.root_visual);
        let win = c.generate_id()?;
        let (depth, vis, aux) = match sp.kind {
            SubKind::Normal => {
                let ev = EventMask::EXPOSURE
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::POINTER_MOTION
                    | EventMask::LEAVE_WINDOW
                    | EventMask::STRUCTURE_NOTIFY
                    | EventMask::VISIBILITY_CHANGE
                    | EventMask::KEY_PRESS
                    | EventMask::FOCUS_CHANGE
                    | EventMask::PROPERTY_CHANGE;
                (
                    self.depth,
                    visual,
                    CreateWindowAux::new()
                        .background_pixel(black)
                        .bit_gravity(Gravity::NORTH_WEST)
                        .event_mask(ev),
                )
            }
            // As NIRUPRODRIVE's menu.
            SubKind::Popup => (
                self.depth,
                visual,
                CreateWindowAux::new()
                    .override_redirect(1)
                    .save_under(1)
                    .event_mask(
                        EventMask::EXPOSURE
                            | EventMask::BUTTON_PRESS
                            | EventMask::BUTTON_RELEASE
                            | EventMask::POINTER_MOTION
                            | EventMask::KEY_PRESS,
                    ),
            ),
            // As NIRUFM's drag label.
            SubKind::Label => (
                x11rb::COPY_DEPTH_FROM_PARENT,
                x11rb::COPY_FROM_PARENT,
                CreateWindowAux::new()
                    .override_redirect(1)
                    .save_under(1)
                    .background_pixel(0),
            ),
            // As NIRUPRODRIVE's tray icon.
            SubKind::Tray => (
                self.depth,
                visual,
                CreateWindowAux::new().background_pixel(black).event_mask(
                    EventMask::EXPOSURE
                        | EventMask::BUTTON_PRESS
                        | EventMask::STRUCTURE_NOTIFY
                        | EventMask::ENTER_WINDOW
                        | EventMask::LEAVE_WINDOW,
                ),
            ),
        };
        c.create_window(
            depth,
            win,
            self.root,
            sp.pos.0 as i16,
            sp.pos.1 as i16,
            sp.size.0.max(1),
            sp.size.1.max(1),
            0,
            WindowClass::INPUT_OUTPUT,
            vis,
            &aux,
        )?;
        let named = matches!(sp.kind, SubKind::Normal | SubKind::Tray);
        if named {
            c.change_property8(
                PropMode::REPLACE,
                win,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                self.class.as_bytes(),
            )?;
            c.change_property32(
                PropMode::REPLACE,
                win,
                self.atoms.net_wm_pid,
                AtomEnum::CARDINAL,
                &[std::process::id()],
            )?;
        }
        match sp.kind {
            SubKind::Normal => {
                c.change_property32(
                    PropMode::REPLACE,
                    win,
                    self.atoms.wm_protocols,
                    AtomEnum::ATOM,
                    &[self.atoms.wm_delete],
                )?;
            }
            SubKind::Popup => {
                c.change_property32(
                    PropMode::REPLACE,
                    win,
                    self.atoms.net_wm_window_type,
                    AtomEnum::ATOM,
                    &[ext.net_wm_window_type_popup_menu],
                )?;
            }
            SubKind::Tray => {
                // XEmbed version 0, flags: mapped.
                c.change_property32(
                    PropMode::REPLACE,
                    win,
                    ext.xembed_info,
                    ext.xembed_info,
                    &[0, 1],
                )?;
            }
            SubKind::Label => {}
        }
        if named {
            for (prop, kind) in [
                (self.atoms.net_wm_name, self.atoms.utf8),
                (AtomEnum::WM_NAME.into(), AtomEnum::STRING.into()),
            ] {
                c.change_property8(PropMode::REPLACE, win, prop, kind, sp.title.as_bytes())?;
            }
        }
        self.subs.push(Sub {
            win,
            kind: sp.kind,
            w: sp.size.0.max(1) as i32,
            h: sp.size.1.max(1) as i32,
            mapped: false,
            damaged: false,
        });
        Ok(win)
    }

    /// The further windows.
    pub fn subs(&self) -> &[Sub] {
        &self.subs
    }

    pub fn sub(&self, win: Window) -> Option<&Sub> {
        self.subs.iter().find(|s| s.win == win)
    }

    fn sub_mut(&mut self, win: Window) -> Option<&mut Sub> {
        self.subs.iter_mut().find(|s| s.win == win)
    }

    /// One of the further windows (not the main one).
    pub fn is_sub(&self, win: Window) -> bool {
        win != x11rb::NONE && self.subs.iter().any(|s| s.win == win)
    }

    /// Move, size, raise and map a further window; it is painted again.
    pub fn show_sub(&mut self, win: Window, pos: Option<(i32, i32)>, size: Option<(u32, u32)>) {
        let mut aux = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
        if let Some((x, y)) = pos {
            aux = aux.x(x).y(y);
        }
        if let Some((w, h)) = size {
            aux = aux.width(w.max(1)).height(h.max(1));
        }
        let _ = self.c.configure_window(win, &aux);
        let _ = self.c.map_window(win);
        if let Some(s) = self.sub_mut(win) {
            if let Some((w, h)) = size {
                s.w = w.max(1) as i32;
                s.h = h.max(1) as i32;
            }
            s.mapped = true;
            s.damaged = true;
        }
        let _ = self.c.flush();
    }

    /// Unmap a further window.
    pub fn hide_sub(&mut self, win: Window) {
        let _ = self.c.unmap_window(win);
        if let Some(s) = self.sub_mut(win) {
            s.mapped = false;
            s.damaged = false;
        }
        let _ = self.c.flush();
    }

    /// Destroy a further window.
    pub fn close_sub(&mut self, win: Window) {
        if self.is_sub(win) {
            let _ = self.c.destroy_window(win);
            self.subs.retain(|s| s.win != win);
            let _ = self.c.flush();
        }
    }

    /// Paint a further window again (at the shell's next pass).
    pub fn damage(&mut self, win: Window) {
        if let Some(s) = self.sub_mut(win) {
            s.damaged = true;
        }
    }

    /// The mapped further windows that need painting; their damage is
    /// cleared.
    pub fn take_damaged(&mut self, out: &mut Vec<Window>) {
        for s in &mut self.subs {
            if s.damaged && s.mapped {
                out.push(s.win);
            }
            s.damaged = false;
        }
    }

    /// Keep the map state, size and damage of further windows up to date.
    /// Returns the window when the event was about one of them (also
    /// input: the shell then leaves it out of the main window's handling).
    pub fn sub_event(&mut self, ev: &x11rb::protocol::Event) -> Option<Window> {
        use x11rb::protocol::Event as E;
        let win = match ev {
            E::Expose(e) => e.window,
            E::ConfigureNotify(e) => e.window,
            E::MapNotify(e) => e.window,
            E::UnmapNotify(e) => e.window,
            E::ReparentNotify(e) => e.window,
            E::DestroyNotify(e) => e.window,
            E::VisibilityNotify(e) => e.window,
            E::KeyPress(e) => e.event,
            E::KeyRelease(e) => e.event,
            E::ButtonPress(e) => e.event,
            E::ButtonRelease(e) => e.event,
            E::MotionNotify(e) => e.event,
            E::EnterNotify(e) => e.event,
            E::LeaveNotify(e) => e.event,
            E::FocusIn(e) => e.event,
            E::FocusOut(e) => e.event,
            E::ClientMessage(e) => e.window,
            _ => return None,
        };
        let s = self.sub_mut(win)?;
        match ev {
            E::Expose(e) if e.count == 0 => s.damaged = true,
            E::ConfigureNotify(e) => {
                let (w, h) = (e.width as i32, e.height as i32);
                if (w, h) != (s.w, s.h) {
                    s.w = w;
                    s.h = h;
                    s.damaged = true;
                }
            }
            E::MapNotify(_) => {
                s.mapped = true;
                s.damaged = true;
            }
            E::UnmapNotify(_) => s.mapped = false,
            E::DestroyNotify(_) => self.subs.retain(|s| s.win != win),
            _ => {}
        }
        Some(win)
    }

    /// Copy a whole canvas to window `win` at (0, 0), in `PutImage` slices
    /// that fit the request size (small windows: menus, labels, icons).
    pub fn put_canvas(&self, win: Window, cv: &Canvas) {
        let t = cv.tile;
        if t.is_empty() {
            return;
        }
        let bytes = cv.as_bytes();
        let max = self.c.maximum_request_bytes().saturating_sub(64).max(4096);
        let row_bytes = t.w as usize * 4;
        let rows = (max / row_bytes.max(1)).max(1);
        let mut y = 0usize;
        while y < t.h as usize {
            let n = rows.min(t.h as usize - y);
            let _ = self.c.put_image(
                ImageFormat::Z_PIXMAP,
                win,
                self.gc,
                t.w as u16,
                n as u16,
                0,
                y as i16,
                0,
                self.depth,
                &bytes[y * row_bytes..(y + n) * row_bytes],
            );
            y += n;
        }
        let _ = self.c.flush();
    }

    /// Set a window's title (`_NET_WM_NAME` and `WM_NAME`): a further
    /// window, or the tooltip of a tray icon.
    pub fn set_title_of(&self, win: Window, title: &str) -> Res<()> {
        self.c.change_property8(
            PropMode::REPLACE,
            win,
            self.atoms.net_wm_name,
            self.atoms.utf8,
            title.as_bytes(),
        )?;
        self.c.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            title.as_bytes(),
        )?;
        Ok(())
    }

    /// Hold the pointer and the keyboard for a pop-up: clicks outside it
    /// come to it (to close it). The pointer grab is tried for up to 0.2 s
    /// (the click that opened the pop-up may still hold it), as
    /// NIRUPRODRIVE's menu does.
    pub fn grab_popup(&self, win: Window) {
        for _ in 0..20 {
            let g = self
                .c
                .grab_pointer(
                    true,
                    win,
                    EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                    x11rb::NONE,
                    x11rb::NONE,
                    x11rb::CURRENT_TIME,
                )
                .ok()
                .and_then(|c| c.reply().ok());
            if g.is_some_and(|r| r.status == GrabStatus::SUCCESS) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = self.c.grab_keyboard(
            true,
            win,
            x11rb::CURRENT_TIME,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
        );
        let _ = self.c.flush();
    }

    /// Hold the pointer for a drag out of `win`: motion and buttons come
    /// to it wherever the pointer is (as NIRUFM's drags).
    pub fn grab_drag(&self, win: Window) {
        let mask = EventMask::POINTER_MOTION | EventMask::BUTTON_RELEASE | EventMask::BUTTON_PRESS;
        let _ = self.c.grab_pointer(
            false,
            win,
            mask,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            x11rb::CURRENT_TIME,
        );
        let _ = self.c.flush();
    }

    /// Let the pointer and keyboard go.
    pub fn ungrab(&self) {
        let _ = self.c.ungrab_pointer(x11rb::CURRENT_TIME);
        let _ = self.c.ungrab_keyboard(x11rb::CURRENT_TIME);
        let _ = self.c.flush();
    }

    /// A root position in window `win`'s coordinates ((-1, -1) when it
    /// cannot be asked).
    pub fn to_window(&self, win: Window, x: i16, y: i16) -> (i32, i32) {
        self.c
            .translate_coordinates(self.root, win, x, y)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| (r.dst_x as i32, r.dst_y as i32))
            .unwrap_or((-1, -1))
    }

    /// The size of the screen.
    pub fn screen_size(&self) -> (i32, i32) {
        self.screen
    }
}

fn make_cursors(c: &RustConnection) -> [u32; 4] {
    let mut out = [0u32; 4];
    let Ok(font) = c.generate_id() else {
        return out;
    };
    if c.open_font(font, b"cursor").is_err() {
        return out;
    }
    // left_ptr, hand2, xterm and fleur of the cursor font.
    for (i, glyph) in [68u16, 60, 152, 52].into_iter().enumerate() {
        if let Ok(cur) = c.generate_id() {
            if c.create_glyph_cursor(
                cur,
                font,
                font,
                glyph,
                glyph + 1,
                0,
                0,
                0,
                0xffff,
                0xffff,
                0xffff,
            )
            .is_ok()
            {
                out[i] = cur;
            }
        }
    }
    let _ = c.close_font(font);
    out
}

impl Drop for X {
    fn drop(&mut self) {
        if let Some(s) = self.shm.take() {
            let _ = self.c.shm_detach(s.seg);
            let _ = self.c.flush();
            unsafe { libc::shmdt(s.addr as *const libc::c_void) };
        }
        let _ = self.c.flush();
    }
}

/// The screen size of a connection.
/// The `WM_CLASS` value: "name" is both instance and class, and
/// "name\0Class" sets them apart (as NIRUTODAY's "nirutoday", "NIRUTODAY").
fn wm_class(class: &str) -> String {
    if class.contains('\0') {
        format!("{class}\0")
    } else {
        format!("{class}\0{class}\0")
    }
}

pub fn screen_of(c: &RustConnection, screen: usize) -> (i32, i32) {
    let s = &c.setup().roots[screen];
    (s.width_in_pixels as i32, s.height_in_pixels as i32)
}

/// When another instance owns the selection `claim`, ask it to show
/// `what` (a section, or "" for nothing in particular), raise its window
/// and return true.
pub fn raise_running(
    c: &RustConnection,
    screen: usize,
    claim: &str,
    prop: &str,
    what: &str,
) -> bool {
    let root = c.setup().roots[screen].root;
    let atom = |n: &str| -> Option<Atom> {
        Some(c.intern_atom(false, n.as_bytes()).ok()?.reply().ok()?.atom)
    };
    let (Some(sel), Some(p), Some(active)) = (atom(claim), atom(prop), atom("_NET_ACTIVE_WINDOW"))
    else {
        return false;
    };
    let Some(owner) = c
        .get_selection_owner(sel)
        .ok()
        .and_then(|ck| ck.reply().ok())
        .map(|r| r.owner)
        .filter(|&w| w != x11rb::NONE)
    else {
        return false;
    };
    let text = if what.is_empty() { "raise" } else { what };
    let _ = c.change_property8(
        PropMode::REPLACE,
        owner,
        p,
        AtomEnum::STRING,
        text.as_bytes(),
    );
    let _ = c.map_window(owner);
    let ev = ClientMessageEvent::new(32, owner, active, [2u32, x11rb::CURRENT_TIME, 0, 0, 0]);
    let _ = c.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        ev,
    );
    let _ = c.configure_window(
        owner,
        &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
    );
    let _ = c.flush();
    let _ = c.get_input_focus().ok().and_then(|ck| ck.reply().ok());
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn wm_class_is_one_name_twice_or_two_names() {
        assert_eq!(super::wm_class("nirusec"), "nirusec\0nirusec\0");
        assert_eq!(
            super::wm_class("nirutoday\0NIRUTODAY"),
            "nirutoday\0NIRUTODAY\0"
        );
    }
}
