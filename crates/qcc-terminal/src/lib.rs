//! A shell on a PTY with a screen beside it, watched by several viewers.
//!
//! [`Session`] owns the shell: it reads what the programs write, keeps the screen in an
//! [`Emulator`] (libghostty-vt as WebAssembly) and passes the same bytes on to its viewers,
//! each of which begins with a snapshot of the screen. This crate knows nothing of threads,
//! agents and the daemon's API.

mod emulator;
mod ghostty;
mod keys;
mod marks;
mod process;
mod session;
mod shell;
mod viewers;

pub use emulator::{Emulator, Written};
pub use ghostty::{Library, Mode};
pub use keys::{Key, ParseKeyError};
pub use session::{End, Exit, Refusal, Report, Session, Start, Status, Text, Typed};
pub use shell::{Integration, Shell, environment};
pub use viewers::{Claim, ViewEvent, ViewId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

/// A place on the screen, from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub col: u16,
    pub row: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Light,
    Dark,
}

impl Scheme {
    /// As in the reply to `CSI ? 996 n`.
    fn reported(self) -> u8 {
        match self {
            Self::Dark => 1,
            Self::Light => 2,
        }
    }
}

/// The colors of the window's theme, for programs that ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub scheme: Scheme,
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub ansi: [Rgb; 16],
}

impl Default for Look {
    /// Until a window tells: xterm's colors on black.
    fn default() -> Self {
        let ansi = [
            0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x0000ee, 0xcd00cd, 0x00cdcd, 0xe5e5e5,
            0x7f7f7f, 0xff0000, 0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
        ];
        Self {
            scheme: Scheme::Dark,
            foreground: Rgb::from_hex(0xe5e5e5),
            background: Rgb::from_hex(0x000000),
            cursor: Rgb::from_hex(0xe5e5e5),
            ansi: ansi.map(Rgb::from_hex),
        }
    }
}

impl Rgb {
    pub const fn from_hex(hex: u32) -> Self {
        let [_, red, green, blue] = hex.to_be_bytes();
        Self([red, green, blue])
    }
}
