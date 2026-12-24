//! Files an agent writes the output of its commands to, for the `output-files` import.
//!
//! They live in the system's temporary folder, which everyone on the machine may write to, so
//! a path is followed name by name: a link anywhere below that folder, or anything on the way
//! that is not the user's own, is refused.

use std::path::{Component, Path, PathBuf};

/// The most one call reads.
const MAX_BYTES: u32 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputChunk {
    pub text: String,
    /// Where the next read goes on.
    pub next: u64,
    /// How long the file is now.
    pub size: u64,
}

/// The temporary folders the paths are in.
#[derive(Debug, Clone)]
pub struct OutputFiles {
    roots: Vec<PathBuf>,
}

impl Default for OutputFiles {
    /// The temporary folder of the daemon, which its agents inherit, and the usual one for
    /// agents that do not follow `TMPDIR`.
    fn default() -> Self {
        let mut roots = vec![std::env::temp_dir()];
        let usual = PathBuf::from("/tmp");
        if roots[0] != usual {
            roots.push(usual);
        }
        Self { roots }
    }
}

impl OutputFiles {
    pub fn under(roots: Vec<PathBuf>) -> Self {
        Self { roots }
    }

    /// The text of `path` from `offset` on, up to `max_bytes`; `None` when there is no such
    /// file. `patterns` are the plugin's `output-files` permission.
    pub(crate) fn read(
        &self,
        patterns: &[String],
        path: &str,
        offset: u64,
        max_bytes: u32,
    ) -> Result<Option<OutputChunk>, String> {
        let path = with_uid(path);
        let names = self
            .names(&path)
            .ok_or_else(|| format!("{path:?} is not a path in the temporary folder"))?;
        if !patterns.iter().any(|pattern| matches(&with_uid(pattern), &names)) {
            return Err(format!("the output-files permission does not name {path:?}"));
        }
        for root in &self.roots {
            if let Some(chunk) = open_and_read(root, &names, offset, max_bytes.min(MAX_BYTES))
                .map_err(|error| format!("cannot read {path:?}: {error}"))?
            {
                return Ok(Some(chunk));
            }
        }
        Ok(None)
    }

    /// The names below a root, of a path that is absolute or relative to it.
    fn names(&self, path: &str) -> Option<Vec<String>> {
        let path = Path::new(path);
        let below = if path.is_absolute() {
            self.roots.iter().find_map(|root| {
                let real = root.canonicalize().ok();
                path.strip_prefix(root)
                    .ok()
                    .or_else(|| path.strip_prefix(real?).ok())
                    .map(Path::to_path_buf)
            })?
        } else {
            path.to_path_buf()
        };
        below
            .components()
            .map(|component| match component {
                Component::Normal(name) => name.to_str().map(str::to_owned),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .filter(|names| !names.is_empty())
    }
}

/// Whether every name of the path matches its part of the pattern. The first part starts
/// with a name: a plugin says whose files it reads.
fn matches(pattern: &str, names: &[String]) -> bool {
    let parts: Vec<&str> = pattern.split('/').collect();
    !parts[0].is_empty()
        && !parts[0].starts_with('*')
        && parts.len() == names.len()
        && parts.iter().zip(names).all(|(part, name)| match part.split_once('*') {
            Some((start, end)) => {
                !end.contains('*')
                    && name.len() >= start.len() + end.len()
                    && name.starts_with(start)
                    && name.ends_with(end)
            }
            None => part == name,
        })
}

/// Whole characters only: one cut at either end is left out, `next` standing before it.
fn text_of(mut bytes: Vec<u8>, offset: u64) -> (String, u64) {
    let cut = match std::str::from_utf8(&bytes) {
        Ok(_) => 0,
        Err(error) if error.error_len().is_none() => bytes.len() - error.valid_up_to(),
        // Past something that is no text the end may still be a cut character.
        Err(_) => (1..=3.min(bytes.len()))
            .find(|back| bytes[bytes.len() - back] >= 0xC0)
            .filter(|back| {
                std::str::from_utf8(&bytes[bytes.len() - back..])
                    .is_err_and(|error| error.error_len().is_none())
            })
            .unwrap_or(0),
    };
    bytes.truncate(bytes.len() - cut);
    let next = offset + bytes.len() as u64;
    let start = if offset == 0 {
        0
    } else {
        bytes.iter().take(3).take_while(|byte| (0x80..0xC0).contains(*byte)).count()
    };
    (String::from_utf8_lossy(&bytes[start..]).into_owned(), next)
}

#[cfg(unix)]
fn with_uid(text: &str) -> String {
    text.replace("{uid}", &rustix::process::getuid().as_raw().to_string())
}

#[cfg(not(unix))]
fn with_uid(text: &str) -> String {
    text.to_owned()
}

#[cfg(unix)]
fn open_and_read(
    root: &Path,
    names: &[String],
    offset: u64,
    max_bytes: u32,
) -> std::io::Result<Option<OutputChunk>> {
    use std::io::{Error, ErrorKind, Read, Seek, SeekFrom};

    use rustix::fs::{FileType, Mode, OFlags, fstat, openat};
    use rustix::io::Errno;

    let refused = |what: &str| Error::new(ErrorKind::PermissionDenied, what.to_owned());
    let missing = |error: &Error| error.kind() == ErrorKind::NotFound;
    let mut at: rustix::fd::OwnedFd = match std::fs::File::open(root) {
        Ok(folder) => folder.into(),
        Err(error) if missing(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    let me = rustix::process::getuid().as_raw();
    for (index, name) in names.iter().enumerate() {
        let is_file = index + 1 == names.len();
        // `NONBLOCK`: opening a pipe in the file's place must not wait for its writer.
        let kind = if is_file { OFlags::NONBLOCK } else { OFlags::DIRECTORY };
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | kind;
        at = match openat(&at, name.as_str(), flags, Mode::empty()) {
            Ok(next) => next,
            Err(Errno::NOENT) => return Ok(None),
            Err(Errno::LOOP | Errno::MLINK) => return Err(refused("it is a link")),
            Err(Errno::NOTDIR) => return Err(refused("a folder on the way is a link or a file")),
            Err(error) => return Err(error.into()),
        };
        let stat = fstat(&at)?;
        if stat.st_uid != me {
            return Err(refused("it belongs to another user"));
        }
        if is_file && FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(refused("it is not a file"));
        }
        if is_file && stat.st_nlink > 1 {
            return Err(refused("it is a link"));
        }
    }
    let mut file = std::fs::File::from(at);
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(u64::from(max_bytes)).read_to_end(&mut bytes)?;
    let (text, next) = text_of(bytes, offset);
    Ok(Some(OutputChunk { text, next, size: size.max(next) }))
}

/// No agent is known to keep its output this way there.
#[cfg(not(unix))]
fn open_and_read(
    _root: &Path,
    _names: &[String],
    _offset: u64,
    _max_bytes: u32,
) -> std::io::Result<Option<OutputChunk>> {
    Ok(None)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn patterns() -> Vec<String> {
        vec!["agent-{uid}/*/tasks/*.output".to_owned()]
    }

    struct Temp {
        dir: tempfile::TempDir,
        files: OutputFiles,
    }

    impl Temp {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let files = OutputFiles::under(vec![dir.path().to_path_buf()]);
            Self { dir, files }
        }

        fn path(&self, relative: &str) -> PathBuf {
            self.dir.path().join(with_uid(relative))
        }

        fn write(&self, relative: &str, text: &[u8]) {
            let path = self.path(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn read(&self, path: &str, offset: u64, max: u32) -> Result<Option<OutputChunk>, String> {
            self.files.read(&patterns(), path, offset, max)
        }
    }

    const FILE: &str = "agent-{uid}/s1/tasks/b1.output";

    #[test]
    fn a_file_is_read_piece_by_piece() {
        let temp = Temp::new();
        assert_eq!(temp.read(FILE, 0, 100), Ok(None), "not there yet");
        temp.write(FILE, b"one\ntwo\n");
        let first = temp.read(FILE, 0, 4).unwrap().unwrap();
        assert_eq!(first, OutputChunk { text: "one\n".into(), next: 4, size: 8 });
        let rest = temp.read(temp.path(FILE).to_str().unwrap(), first.next, 100).unwrap().unwrap();
        assert_eq!(rest, OutputChunk { text: "two\n".into(), next: 8, size: 8 });
        let end = temp.read(FILE, 8, 100).unwrap().unwrap();
        assert_eq!(end, OutputChunk { text: String::new(), next: 8, size: 8 });
    }

    #[test]
    fn a_character_is_never_cut_and_bytes_that_are_no_text_do_not_stop_it() {
        let temp = Temp::new();
        temp.write(FILE, "ж€".as_bytes());
        let first = temp.read(FILE, 0, 4).unwrap().unwrap();
        assert_eq!((first.text.as_str(), first.next), ("ж", 2));
        assert_eq!(temp.read(FILE, 2, 9).unwrap().unwrap().text, "€");
        assert_eq!(temp.read(FILE, 3, 9).unwrap().unwrap().text, "", "from inside a character");
        temp.write(FILE, b"a\xFFb\xE2\x82");
        let odd = temp.read(FILE, 0, 9).unwrap().unwrap();
        assert_eq!((odd.text.as_str(), odd.next), ("a\u{FFFD}b", 3));
    }

    #[test]
    fn only_what_the_permission_names_is_read() {
        let temp = Temp::new();
        for path in [
            "agent-{uid}/s1/secret.txt",
            "agent-{uid}/s1/tasks/b1.txt",
            "agent-{uid}/s1/x/tasks/b1.output",
            "other/s1/tasks/b1.output",
        ] {
            temp.write(path, b"x");
            assert!(temp.read(path, 0, 9).is_err(), "{path}");
        }
        for path in ["agent-{uid}/../agent-{uid}/tasks/b1.output", "/etc/passwd", "", "/"] {
            assert!(temp.read(path, 0, 9).is_err(), "{path}");
        }
        temp.write(FILE, b"x");
        assert!(temp.files.read(&[], FILE, 0, 9).is_err(), "no permission at all");
        assert!(
            temp.files.read(&["*/s1/tasks/*.output".into()], FILE, 0, 9).is_err(),
            "a pattern that names no folder"
        );
    }

    #[test]
    fn links_are_not_followed() {
        let temp = Temp::new();
        temp.write("elsewhere/tasks/b1.output", b"private");
        temp.write("agent-{uid}/s1/tasks/other.output", b"x");
        let target = temp.path("elsewhere/tasks/b1.output");
        symlink(&target, temp.path(FILE)).unwrap();
        assert!(temp.read(FILE, 0, 9).unwrap_err().contains("link"));
        symlink(temp.path("elsewhere"), temp.path("agent-{uid}/s2")).unwrap();
        assert!(temp.read("agent-{uid}/s2/tasks/b1.output", 0, 9).unwrap_err().contains("link"));
        std::fs::hard_link(&target, temp.path("agent-{uid}/s1/tasks/hard.output")).unwrap();
        assert!(temp.read("agent-{uid}/s1/tasks/hard.output", 0, 9).unwrap_err().contains("link"));
    }

    #[test]
    fn a_folder_or_a_pipe_is_no_output() {
        let temp = Temp::new();
        std::fs::create_dir_all(temp.path(FILE)).unwrap();
        assert!(temp.read(FILE, 0, 9).unwrap_err().contains("not a file"));
    }
}
