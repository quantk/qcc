//! Keys by name, as the bytes a terminal sends for them.

use std::fmt;
use std::str::FromStr;

/// A key with its modifiers: `Enter`, `Ctrl+C`, `Alt+Left`, `F5`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    code: Code,
    shift: bool,
    alt: bool,
    ctrl: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Code {
    Char(char),
    Enter,
    Tab,
    Escape,
    Backspace,
    /// `CSI <letter>`, or `SS3 <letter>` for a program that asked for it.
    Cursor(char),
    /// `CSI <number> ~`.
    Numbered(u8),
    /// F1 to F4: `SS3 <letter>`.
    Function(char),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseKeyError(String);

impl fmt::Display for ParseKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "no key \"{}\"; the keys are Enter, Tab, Escape, Backspace, Delete, Insert, Space, \
             Up, Down, Left, Right, Home, End, PageUp, PageDown, F1 to F12 and single \
             characters, with Ctrl+, Alt+ and Shift+ before them",
            self.0
        )
    }
}

impl std::error::Error for ParseKeyError {}

impl FromStr for Key {
    type Err = ParseKeyError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let unknown = || ParseKeyError(name.to_owned());
        let mut key = Self { code: Code::Enter, shift: false, alt: false, ctrl: false };
        let mut rest = name;
        while let Some((modifier, after)) =
            rest.split_once(['+', '-']).filter(|(_, after)| !after.is_empty())
        {
            match modifier.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "c" => key.ctrl = true,
                "alt" | "meta" | "option" | "m" => key.alt = true,
                "shift" | "s" => key.shift = true,
                _ => return Err(unknown()),
            }
            rest = after;
        }
        let mut chars = rest.chars();
        key.code = match (chars.next(), chars.next()) {
            (Some(char), None) if !char.is_control() => Code::Char(char),
            _ => named(&rest.to_ascii_lowercase()).ok_or_else(unknown)?,
        };
        let Code::Char(char) = key.code else { return Ok(key) };
        if key.ctrl && control(char).is_none() {
            return Err(unknown());
        }
        Ok(key)
    }
}

fn named(name: &str) -> Option<Code> {
    Some(match name {
        "enter" | "return" => Code::Enter,
        "tab" => Code::Tab,
        "escape" | "esc" => Code::Escape,
        "backspace" => Code::Backspace,
        "space" => Code::Char(' '),
        "up" => Code::Cursor('A'),
        "down" => Code::Cursor('B'),
        "right" => Code::Cursor('C'),
        "left" => Code::Cursor('D'),
        "home" => Code::Cursor('H'),
        "end" => Code::Cursor('F'),
        "insert" => Code::Numbered(2),
        "delete" | "del" => Code::Numbered(3),
        "pageup" => Code::Numbered(5),
        "pagedown" => Code::Numbered(6),
        "f1" => Code::Function('P'),
        "f2" => Code::Function('Q'),
        "f3" => Code::Function('R'),
        "f4" => Code::Function('S'),
        "f5" => Code::Numbered(15),
        "f6" => Code::Numbered(17),
        "f7" => Code::Numbered(18),
        "f8" => Code::Numbered(19),
        "f9" => Code::Numbered(20),
        "f10" => Code::Numbered(21),
        "f11" => Code::Numbered(23),
        "f12" => Code::Numbered(24),
        _ => return None,
    })
}

fn control(char: char) -> Option<u8> {
    match char.to_ascii_lowercase() {
        letter @ 'a'..='z' => Some(letter as u8 - b'a' + 1),
        ' ' | '@' | '2' => Some(0),
        '[' => Some(0x1b),
        '\\' => Some(0x1c),
        ']' => Some(0x1d),
        '^' => Some(0x1e),
        '_' | '/' => Some(0x1f),
        '?' => Some(0x7f),
        _ => None,
    }
}

impl Key {
    /// `application_cursor` is the terminal's mode of that name (DECCKM).
    pub(crate) fn bytes(self, application_cursor: bool) -> Vec<u8> {
        let modifiers = 1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl);
        let plain = modifiers == 1;
        let simple = |bytes: &[u8]| {
            let mut out = Vec::new();
            if self.alt {
                out.push(0x1b);
            }
            out.extend_from_slice(bytes);
            out
        };
        match self.code {
            Code::Char(char) => {
                if let Some(byte) = control(char).filter(|_| self.ctrl) {
                    return simple(&[byte]);
                }
                let char = if self.shift { char.to_ascii_uppercase() } else { char };
                simple(char.encode_utf8(&mut [0; 4]).as_bytes())
            }
            Code::Enter => simple(b"\r"),
            Code::Tab if self.shift => simple(b"\x1b[Z"),
            Code::Tab => simple(b"\t"),
            Code::Escape => simple(b"\x1b"),
            Code::Backspace if self.ctrl => simple(b"\x08"),
            Code::Backspace => simple(b"\x7f"),
            Code::Cursor(letter) if plain && application_cursor => {
                format!("\x1bO{letter}").into_bytes()
            }
            Code::Cursor(letter) if plain => format!("\x1b[{letter}").into_bytes(),
            Code::Function(letter) if plain => format!("\x1bO{letter}").into_bytes(),
            Code::Cursor(letter) | Code::Function(letter) => {
                format!("\x1b[1;{modifiers}{letter}").into_bytes()
            }
            Code::Numbered(number) if plain => format!("\x1b[{number}~").into_bytes(),
            Code::Numbered(number) => format!("\x1b[{number};{modifiers}~").into_bytes(),
        }
    }

    pub(crate) fn is_enter(self) -> bool {
        self.code == Code::Enter
    }
}

/// Text to type, without what could pass for keys or sequences.
pub(crate) fn typed(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// The bytes of pasting `text`, which [`typed`] has been through.
pub(crate) fn pasted(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        return format!("\x1b[200~{text}\x1b[201~").into_bytes();
    }
    text.replace('\n', "\r").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(name: &str) -> Vec<u8> {
        name.parse::<Key>().unwrap().bytes(false)
    }

    #[test]
    fn keys_are_what_xterm_sends() {
        for (name, sent) in [
            ("Enter", &b"\r"[..]),
            ("Ctrl+C", b"\x03"),
            ("ctrl-c", b"\x03"),
            ("C-c", b"\x03"),
            ("Ctrl+D", b"\x04"),
            ("Ctrl+[", b"\x1b"),
            ("Up", b"\x1b[A"),
            ("Ctrl+Left", b"\x1b[1;5D"),
            ("Shift+Tab", b"\x1b[Z"),
            ("Alt+b", b"\x1bb"),
            ("Alt+Enter", b"\x1b\r"),
            ("F1", b"\x1bOP"),
            ("F5", b"\x1b[15~"),
            ("Shift+F5", b"\x1b[15;2~"),
            ("Delete", b"\x1b[3~"),
            ("Space", b" "),
            ("q", b"q"),
            ("+", b"+"),
            ("Ctrl+Space", b"\0"),
            ("й", "й".as_bytes()),
        ] {
            assert_eq!(bytes(name), sent, "{name}");
        }
        assert_eq!("Up".parse::<Key>().unwrap().bytes(true), b"\x1bOA");
        for name in ["", "Entr", "Hyper+a", "Ctrl+й", "Ctrl+", "F13"] {
            assert!(name.parse::<Key>().is_err(), "{name}");
        }
    }

    #[test]
    fn pasted_text_cannot_end_the_paste() {
        let text = typed("one\r\ntwo\x1b[201~\x03three");
        assert_eq!(text, "one\ntwo[201~three");
        assert_eq!(pasted(&text, true), b"\x1b[200~one\ntwo[201~three\x1b[201~");
        assert_eq!(pasted(&text, false), b"one\rtwo[201~three");
    }
}
