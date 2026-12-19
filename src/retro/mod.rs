//! The retro screen parts NIRULOCK and NIRUSCREENSAVER share, behind the
//! `retro` cargo feature (apps without it pay nothing):
//!
//! - [`cava`]: the CAVA spectrum (child process, silence pause, DPMS watch,
//!   frame pacing trace) and its LED painter.
//! - [`visual`]: the panel that shows the spectrum while music plays and
//!   quotes otherwise.
//! - [`quotes`]: the quote collections (`~/.config/niru/quotes/`, the
//!   built-in Hávamál and Stoic sets) and their layout.
//! - [`audio`]: the "is music playing" detector.
//! - [`music`]: the pause-music player (NIRUX's music, audio files, SID
//!   tunes) and its settings; [`sid`] reads SID headers and song lengths;
//!   [`reason`] names why a lock started.
//! - [`palette`]: the screen palette.
//! - [`text`]: the X11 text renderer (glyph masks blended on upload).
//! - [`paint`]: a small antialiased rasteriser and the upload of changed
//!   rectangles, for the drawn scenes:
//! - [`hifi`]: a 1970s hi-fi rack with VU meters and a cassette deck, fed
//!   by [`levels`] (NIRUAUVI's left and right levels, meter ballistics);
//! - [`board`]: a split-flap board (away time, music, the next calendar
//!   event from [`agenda`], a quote);
//! - [`noir`]: a 1940s film noir frame (rain on the window, blind shadows,
//!   grain, a typewritten quote), with [`sounds`] for its rain loop and the
//!   board's flaps;
//! - [`haxxrain`]: NIRUX haxxrain, binary rain (real ASCII bits) behind
//!   the chrome NIRUX logo ([`crate::chrome`]), with decoded bands of text
//!   gliding by;
//! - [`ready`]: NIRUX ready, an 8-bit home computer start screen (a wide
//!   border, the logo in block graphics, BASIC's READY. and a blinking
//!   cursor), with an optional CRT look.
//!
//! The 8x8 pixel font is [`crate::pixfont`], outside this feature.
//!
//! The lighter `haxxrain` feature builds only [`haxxrain`] with what it
//! draws with ([`paint`], [`palette`], [`text`]), without the audio, quote
//! and music parts: NIRULOGIN's `haxxrain-calm` look draws the same rain,
//! logo and clock as the lock and the screensaver.
//!
//! Drawing goes to a backing pixmap through the [`Surface`] trait, which each
//! program implements for its own full-screen window.
#[cfg(feature = "retro")]
pub mod agenda;
#[cfg(feature = "retro")]
pub mod audio;
#[cfg(feature = "retro")]
pub mod board;
#[cfg(feature = "retro")]
pub mod cava;
pub mod haxxrain;
#[cfg(feature = "retro")]
pub mod hifi;
#[cfg(feature = "retro")]
pub mod levels;
#[cfg(feature = "retro")]
pub mod media;
#[cfg(feature = "retro")]
pub mod music;
#[cfg(feature = "retro")]
pub mod noir;
pub mod paint;
pub mod palette;
#[cfg(feature = "retro")]
pub mod quotes;
#[cfg(feature = "retro")]
pub mod ready;
#[cfg(feature = "retro")]
pub mod reason;
#[cfg(feature = "retro")]
pub mod sid;
#[cfg(feature = "retro")]
pub mod sounds;
pub mod text;
#[cfg(feature = "retro")]
pub mod visual;

use x11rb::protocol::xproto::{Gcontext, Pixmap};
use x11rb::rust_connection::RustConnection;

/// Where the retro parts draw: the backing pixmap of a full-screen window,
/// its graphics context and depth, on the program's X connection.
pub trait Surface {
    fn conn(&self) -> &RustConnection;
    fn gc(&self) -> Gcontext;
    /// The off-screen pixmap every frame is composed in.
    fn back(&self) -> Pixmap;
    fn depth(&self) -> u8;
}

/// An error of the retro parts, as text (an X11 request or a file read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

macro_rules! from_display {
    ($($t:ty),*) => {$(
        impl From<$t> for Error {
            fn from(e: $t) -> Self { Error(e.to_string()) }
        }
    )*};
}
from_display!(
    String,
    &str,
    std::io::Error,
    x11rb::errors::ConnectError,
    x11rb::errors::ConnectionError,
    x11rb::errors::ReplyOrIdError,
    x11rb::errors::ReplyError
);

pub type Result<T> = std::result::Result<T, Error>;

/// Three theme palettes for scene previews and tests: Niru Noir, Nord and
/// Carl Larsson (a light theme).
#[cfg(test)]
pub(crate) fn scene_palettes() -> Vec<(&'static str, palette::Palette)> {
    vec![
        ("noir", palette::Palette::default()),
        (
            "nord",
            palette::Palette {
                background: 0x000000,
                foreground: 0xeceff4,
                muted: 0x9aa5b1,
                border: 0x3b4252,
                focus: 0x88c0d0,
            },
        ),
        (
            "larsson",
            palette::Palette {
                background: 0xf3ead8,
                foreground: 0x3a3226,
                muted: 0x7a6a55,
                border: 0xd8c9a8,
                focus: 0xb5452b,
            },
        ),
    ]
}
