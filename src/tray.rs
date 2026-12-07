//! An icon in the system tray of a bar (freedesktop system tray, XEmbed),
//! as NIRUPRODRIVE has kept one in the NIRUX bar and other trays:
//!
//! - [`Tray::new`] makes the icon window (`_XEMBED_INFO` mapped, the
//!   program's `WM_CLASS`) and listens on the root window for a tray that
//!   starts later (`MANAGER`).
//! - [`Tray::dock`] asks the owner of `_NET_SYSTEM_TRAY_Sn` to take it
//!   (`SYSTEM_TRAY_REQUEST_DOCK`).
//! - [`Tray::handle`] follows the tray: docked again when it restarts,
//!   undocked when it goes away, painted again when shown or resized, and
//!   clicks with their root position (for a menu).
//! - [`Tray::paint`] draws the icon with a callback into a canvas of the
//!   icon's size; [`Tray::set_tooltip`] sets the name trays show.
use crate::canvas::Canvas;
use crate::x::{Res, SubKind, SubSpec, X};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

/// `SYSTEM_TRAY_REQUEST_DOCK`.
pub const REQUEST_DOCK: u32 = 0;

/// What happened to the tray icon ([`Tray::handle`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEv {
    /// A tray started (the bar came back) and was asked to take the icon.
    Docked,
    /// The tray went away: the icon is back on the root window, unmapped.
    Undocked,
    /// Shown, uncovered or resized: paint it ([`Tray::paint`]).
    Paint,
    /// A button was pressed on the icon, at root `(x, y)`.
    Click { button: u8, x: i32, y: i32 },
    /// The pointer came over the icon (true) or left it.
    Hover(bool),
}

/// A system tray icon.
#[derive(Clone, Copy, Debug)]
pub struct Tray {
    pub win: Window,
    /// A tray was asked to take the icon and has not let it go.
    pub docked: bool,
}

impl Tray {
    /// Make the icon window, 18 by 18 until the tray sizes it, named
    /// `title`. Not docked yet: call [`Tray::dock`].
    pub fn new(x: &mut X, title: &str) -> Res<Self> {
        let win = x.open_sub(&SubSpec {
            kind: SubKind::Tray,
            pos: (0, 0),
            size: (18, 18),
            title,
        })?;
        // A tray that starts later says so on the root window (MANAGER,
        // with StructureNotify); keep the theme's property events.
        x.c.change_window_attributes(
            x.root,
            &ChangeWindowAttributesAux::new()
                .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY),
        )?;
        x.c.flush()?;
        Ok(Tray { win, docked: false })
    }

    /// Ask the tray to take the icon. False when there is no tray (yet: a
    /// MANAGER message says when one starts).
    pub fn dock(&mut self, x: &mut X) -> bool {
        let a = x.ext();
        let owner =
            x.c.get_selection_owner(a.tray_selection)
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|r| r.owner)
                .unwrap_or(x11rb::NONE);
        if owner == x11rb::NONE {
            self.docked = false;
            return false;
        }
        let ev = ClientMessageEvent::new(
            32,
            owner,
            a.tray_opcode,
            [x11rb::CURRENT_TIME, REQUEST_DOCK, self.win, 0, 0],
        );
        let _ = x.c.send_event(false, owner, EventMask::NO_EVENT, ev);
        let _ = x.c.flush();
        self.docked = true;
        true
    }

    /// Follow the tray and the icon window. None: not about the tray.
    pub fn handle(&mut self, x: &mut X, ev: &Event) -> Option<TrayEv> {
        match ev {
            Event::ClientMessage(e) if e.format == 32 => {
                let a = x.ext();
                let d = e.data.as_data32();
                if e.type_ == a.manager && d[1] == a.tray_selection {
                    self.dock(x);
                    Some(TrayEv::Docked)
                } else {
                    None
                }
            }
            Event::ReparentNotify(e) if e.window == self.win => {
                x.sub_event(ev);
                if e.parent == x.root {
                    // Back on the root window: the tray went away.
                    self.docked = false;
                    x.hide_sub(self.win);
                    Some(TrayEv::Undocked)
                } else {
                    None
                }
            }
            Event::Expose(e) if e.window == self.win => {
                x.sub_event(ev);
                Some(TrayEv::Paint)
            }
            Event::MapNotify(e) if e.window == self.win => {
                x.sub_event(ev);
                Some(TrayEv::Paint)
            }
            Event::ConfigureNotify(e) if e.window == self.win => {
                x.sub_event(ev);
                Some(TrayEv::Paint)
            }
            Event::ButtonPress(e) if e.event == self.win => Some(TrayEv::Click {
                button: e.detail,
                x: e.root_x as i32,
                y: e.root_y as i32,
            }),
            Event::EnterNotify(e) if e.event == self.win => Some(TrayEv::Hover(true)),
            Event::LeaveNotify(e) if e.event == self.win => Some(TrayEv::Hover(false)),
            _ => None,
        }
    }

    /// The icon's size as the tray made it.
    pub fn size(&self, x: &X) -> (i32, i32) {
        x.sub(self.win).map(|s| (s.w, s.h)).unwrap_or((18, 18))
    }

    /// Draw the icon: `draw` paints a canvas of the icon's size, which is
    /// then sent. Nothing while not docked.
    pub fn paint(&self, x: &mut X, draw: impl FnOnce(&mut Canvas)) {
        if !self.docked {
            return;
        }
        let (w, h) = self.size(x);
        let mut cv = Canvas::new(w, h);
        draw(&mut cv);
        x.put_canvas(self.win, &cv);
    }

    /// The name a tray shows as the icon's tooltip.
    pub fn set_tooltip(&self, x: &X, text: &str) {
        let _ = x.set_title_of(self.win, text);
    }
}
