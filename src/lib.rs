//! NIRUKIT: the shared X11 toolkit of the NIRUX GUI apps.
//!
//! - [`canvas`]: a tile of the window picture (0x00RRGGBB), clipped fills,
//!   lines and blends.
//! - [`text`]: the suite's monospace font, memory-mapped, with cached glyph
//!   masks and the `fc-match` answer cached between starts.
//! - [`pixfont`]: the 8x8 retro pixel font.
//! - [`theme`]: the live NIRUX theme, read like NIRUWM reads it.
//! - [`x`]: the window, shared-memory upload, the keyboard map, the
//!   single-instance claim.
//! - [`shell`]: the event loop and the [`shell::App`] trait: damage-only
//!   redraws, live theme reload, no wake-up while idle.
//! - [`app`]: the program's name and what follows from it (trace switch,
//!   cache folder, request property). Call [`app::init`] first in `main`.
//!
//! The modules came from NIRUSETTINGS, NIRUSTORE and NIRUSYS, which carried
//! copies of them; not every app uses every function.
#![allow(dead_code)]
pub mod app;
pub mod canvas;
pub mod pixfont;
pub mod shell;
pub mod text;
pub mod theme;
pub mod x;

/// The NIRUKIT version, for `--version` lines.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
