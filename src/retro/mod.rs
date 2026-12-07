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
//!
//! The 8x8 pixel font is [`crate::pixfont`], outside this feature.
//!
//! Drawing goes to a backing pixmap through the [`Surface`] trait, which each
//! program implements for its own full-screen window.
pub mod audio;
pub mod cava;
pub mod music;
pub mod palette;
pub mod quotes;
pub mod reason;
pub mod sid;
pub mod text;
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
