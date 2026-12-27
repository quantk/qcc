//! The user's home folder as a provider reads it, a trait so that what it takes
//! from the agent's files can be tested against a folder of made-up ones
//! (`qcc-plugin-testkit`'s `DirHome`). Every path is relative to the home, and the
//! plugin's `home-files` permission must name it.

use crate::bindings::qcc::plugin::files::{self, Root};

pub use crate::bindings::qcc::plugin::files::Entry;

/// What cannot be read reads as not there: one broken file costs only what it held.
pub trait Home {
    /// The entries of a folder, sorted by name; none when there is no such folder.
    fn entries(&self, dir: &str) -> Vec<Entry>;
    /// A file's text, up to 1 MiB.
    fn read(&self, path: &str) -> Option<String>;
    /// The start of a file of any size.
    fn head(&self, path: &str, max_bytes: u32) -> Option<String>;
    /// The keys of `table` of a JSON or TOML file, without their values.
    fn keys(&self, path: &str, table: Option<&str>) -> Vec<String>;
}

/// The home through the `files` import.
pub struct HostHome;

impl Home for HostHome {
    fn entries(&self, dir: &str) -> Vec<Entry> {
        files::entries(&Root::Home, dir).unwrap_or_else(|error| {
            crate::log::debug(format!("cannot list ~/{dir}: {error}"));
            Vec::new()
        })
    }

    fn read(&self, path: &str) -> Option<String> {
        files::read(&Root::Home, path).unwrap_or_else(|error| {
            crate::log::debug(format!("cannot read ~/{path}: {error}"));
            None
        })
    }

    fn head(&self, path: &str, max_bytes: u32) -> Option<String> {
        files::head(&Root::Home, path, max_bytes).unwrap_or_else(|error| {
            crate::log::debug(format!("cannot read ~/{path}: {error}"));
            None
        })
    }

    fn keys(&self, path: &str, table: Option<&str>) -> Vec<String> {
        files::keys(&Root::Home, path, table)
            .unwrap_or_else(|error| {
                crate::log::debug(format!("cannot read ~/{path}: {error}"));
                None
            })
            .unwrap_or_default()
    }
}

/// The value of the first `"cwd"` in a piece of JSON, which may be cut off: a
/// session log says where it ran in its first lines, some of them too long to read
/// whole. Only an absolute path counts.
pub fn first_cwd(head: &str) -> Option<String> {
    head.match_indices("\"cwd\"").find_map(|(at, key)| {
        let rest = head[at + key.len()..].trim_start().strip_prefix(':')?.trim_start();
        let value = rest.strip_prefix('"')?;
        let mut path = String::new();
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return path.starts_with('/').then_some(path),
                '\\' => path.push(match chars.next()? {
                    '"' => '"',
                    '\\' => '\\',
                    '/' => '/',
                    'u' => {
                        let code: String = chars.by_ref().take(4).collect();
                        char::from_u32(u32::from_str_radix(&code, 16).ok()?)?
                    }
                    // A control character has no business in a path.
                    _ => return None,
                }),
                c => path.push(c),
            }
        }
        None
    })
}

/// Milliseconds since the Unix epoch of a UTC time as agents write it,
/// `2026-11-01T07:58:56.174Z`.
pub fn timestamp(text: &str) -> Option<u64> {
    let (date, time) = text.split_once('T')?;
    let mut date = date.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    let time = time.trim_end_matches('Z');
    let (clock, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let mut clock = clock.split(':').map(|part| part.parse::<i64>().ok());
    let (hour, minute, second) = (clock.next()??, clock.next()??, clock.next()?.unwrap_or(0));
    let millis: i64 = format!("{fraction:0<3}").get(..3)?.parse().ok()?;
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second;
    u64::try_from(seconds * 1000 + millis).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_read_to_the_millisecond() {
        assert_eq!(timestamp("2026-11-01T07:58:56.174Z"), Some(1_793_519_936_174));
        assert_eq!(timestamp("1970-01-01T00:00:01Z"), Some(1_000));
        assert_eq!(timestamp("yesterday"), None);
    }

    #[test]
    fn the_first_cwd_is_found_in_a_cut_off_line() {
        let head = r#"{"type":"session_meta","payload":{"cwd":"/work/my \"app\"","x":"cut of"#;
        assert_eq!(first_cwd(head).as_deref(), Some("/work/my \"app\""));
        // Quoted within a message, the key is escaped and not taken.
        let quoted = r#"{"text":"{\"cwd\":\"/no\"}","cwd": "/yes"}"#;
        assert_eq!(first_cwd(quoted).as_deref(), Some("/yes"));
        assert_eq!(first_cwd(r#"{"cwd":"relative"}"#), None);
        assert_eq!(first_cwd(r#"{"cwd":"/cut"#), None);
        assert_eq!(first_cwd("nothing"), None);
    }
}
