//! NIRUKIT: the shared X11 toolkit of the NIRUX GUI apps.
//!
//! - [`canvas`]: a tile of the window picture (0x00RRGGBB), clipped fills,
//!   lines and blends.
//! - [`text`]: the suite's monospace font, memory-mapped, with cached glyph
//!   masks and the `fc-match` answer cached between starts.
//! - [`pixfont`]: the 8x8 retro pixel font.
//! - [`theme`]: the live NIRUX theme, read like NIRUWM reads it.
//! - [`overlay`]: an on-screen overlay that clicks pass through (a 32-bit
//!   picture at the bottom centre, shaped without a compositor).
//! - [`x`]: the window, shared-memory upload, the keyboard map, the
//!   single-instance claim, and further windows (pop-ups, a drag label, a
//!   tray icon, a second window).
//! - [`clip`]: selections beyond text (files, PNG, any target) with INCR,
//!   and the file list formats (`text/uri-list`,
//!   `x-special/gnome-copied-files`).
//! - [`xdnd`]: drag and drop with other programs (XDND 5), both ways,
//!   and the drag label.
//! - [`tray`]: an icon in the system tray of a bar (XEmbed).
//! - [`shell`]: the event loop and the [`shell::App`] trait: damage-only
//!   redraws, live theme reload, no wake-up while idle.
//! - [`widgets`]: an immediate-mode widget layer (labels, buttons, check
//!   boxes, drop-downs, text fields, scroll regions, a modal layer) and
//!   [`widgets::Widgets`], which runs such a program in the event loop.
//! - `retro` (cargo feature `retro`): the SID, CAVA, quote and text parts
//!   NIRULOCK and NIRUSCREENSAVER share.
//! - [`keys`]: the suite's in-app key standard (`?`/`F1` help, `Esc`
//!   closes the top layer, `Ctrl+Q`/`Ctrl+W`, `/`/`Ctrl+F` find), an app's
//!   key table and the help overlay drawn from it.
//! - [`look`]: the shared look: font patterns, the HiDPI scale, the focus
//!   ring, toasts, cards, empty states and error lines.
//! - [`search`]: the suite's one search engine (matching, ranking,
//!   frecency, one order across kinds), shared by NIRULAUNCHER, NIRUPANEL
//!   and NIRUSETTINGS.
//! - [`app`]: the program's name and what follows from it (trace switch,
//!   cache folder, request property). Call [`app::init`] first in `main`.
//!
//! The modules came from NIRUSETTINGS, NIRUSTORE and NIRUSYS, which carried
//! copies of them; not every app uses every function.
#![allow(dead_code)]
pub mod app;
pub mod canvas;
pub mod chrome;
pub mod clip;
#[cfg(any(test, not(feature = "toml")))]
mod flat_toml;
/// The Nirufont icon map: a constant per icon (`icons::BATTERY_60`),
/// lookups by name, Solid variants and widths in cells.
pub use nirufont_icons as icons;
pub mod keys;
pub mod look;
pub mod overlay;
pub mod pixfont;
#[cfg(any(feature = "retro", feature = "haxxrain"))]
pub mod retro;
pub mod search;
pub mod shell;
pub mod text;
pub mod theme;
pub mod tray;
pub mod widgets;
pub mod x;
pub mod xdnd;

/// The NIRUKIT version, for `--version` lines.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
