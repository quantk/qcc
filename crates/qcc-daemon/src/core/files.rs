//! Files where a thread works, read by the app (`thread.read_file`, `thread.list_dir`,
//! `thread.stat`, `thread.search`) and by plugins through the `files` import, which also
//! reaches their own data folder. A relative path never leads out of those folders.
//!
//! `thread.read_file` and `thread.stat` also take an absolute path, which is read wherever
//! it is: the user asks for it by clicking a path an agent named. Listing, searching,
//! plugins and skills stay inside their folders.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use base64::Engine as _;
use grep_matcher::Matcher as _;
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkMatch};
use qcc_domain::{guess_mime, is_played_mime, media_mime};
use qcc_plugin_host::{FileEntry, FileRoot};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    FileContent, PathMatch, SearchMatch, ThreadFileLinkParams, ThreadFileLinkResult,
    ThreadListDirParams, ThreadListDirResult, ThreadPathsParams, ThreadPathsResult,
    ThreadReadFileParams, ThreadReadFileRangeParams, ThreadReadFileRangeResult,
    ThreadReadFileResult, ThreadSearchParams, ThreadSearchResult, ThreadStatParams,
    ThreadStatResult,
};

use super::{Core, Responder, thread_not_found};
use crate::paths::{DEFAULT_LIMIT, MAX_LIMIT, list_dir, slashed, walker};
use crate::remote::Link;

/// The largest file a plugin reads or writes whole.
const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// The largest file `files.keys` reads.
const MAX_KEYS_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// The largest text `thread.read_file` reads unless asked for less or more.
pub(super) const DEFAULT_TEXT_BYTES: u64 = 2 * 1024 * 1024;

/// The most `thread.read_file` reads of anything.
const MAX_READ_BYTES: u64 = 16 * 1024 * 1024;

/// The most `thread.read_file_range` reads at once.
const MAX_RANGE_BYTES: u32 = 4 * 1024 * 1024;

/// How much of a file is looked at to tell text from binary.
const SNIFF_BYTES: usize = 8 * 1024;

const MAX_STAT_PATHS: usize = 1000;

const DEFAULT_SEARCH_MATCHES: usize = 500;

const MAX_SEARCH_MATCHES: usize = 5000;

/// Larger files are not searched: they are rarely code, and the viewer would not
/// open them as text anyway.
const MAX_SEARCH_FILE_BYTES: u64 = DEFAULT_TEXT_BYTES;

/// A search stops after this long, so a thread working in a home folder does not
/// have the whole disk read.
const MAX_SEARCH_TIME: Duration = Duration::from_secs(10);

/// A matched line longer than this many characters is cut around the match.
const MAX_LINE_CHARS: usize = 300;

/// How much of a cut line comes before its match, in characters.
const LINE_LEAD_CHARS: usize = 100;

pub(super) fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(codes::INVALID_PARAMS, message)
}

impl Core {
    /// `thread.paths`: matched off the core task, since a scan can take a while.
    /// A working directory that is not there yet (its environment is being
    /// prepared) has no paths.
    pub(super) fn thread_paths(&self, p: ThreadPathsParams, responder: Responder) {
        let Some(thread) = self.supervisor.thread(&p.thread_id) else {
            return responder.reply::<ThreadPathsResult>(Err(thread_not_found(&p.thread_id)));
        };
        let root = PathBuf::from(&thread.cwd);
        let limit = p.limit.map_or(DEFAULT_LIMIT, |limit| (limit as usize).min(MAX_LIMIT));
        let index = self.paths.clone();
        tokio::task::spawn_blocking(move || {
            let (paths, incomplete) = if root.is_dir() {
                index.search(&root, &p.query, limit)
            } else {
                (Vec::new(), false)
            };
            responder.reply(Ok(ThreadPathsResult { paths, incomplete }));
        });
    }

    pub(crate) fn thread_root(
        &self,
        thread_id: &qcc_domain::ThreadId,
    ) -> Result<PathBuf, RpcError> {
        self.supervisor
            .thread(thread_id)
            .map(|thread| PathBuf::from(&thread.cwd))
            .ok_or_else(|| thread_not_found(thread_id))
    }

    pub(super) fn thread_read_file(&self, p: ThreadReadFileParams, responder: Responder) {
        let root = match self.thread_root(&p.thread_id) {
            Ok(root) => root,
            Err(error) => return responder.reply::<ThreadReadFileResult>(Err(error)),
        };
        let limit = p.max_bytes.unwrap_or(DEFAULT_TEXT_BYTES).min(MAX_READ_BYTES);
        tokio::task::spawn_blocking(move || responder.reply(show_file(&root, &p.path, limit)));
    }

    pub(super) fn thread_read_file_range(
        &self,
        p: ThreadReadFileRangeParams,
        responder: Responder,
    ) {
        let root = match self.thread_root(&p.thread_id) {
            Ok(root) => root,
            Err(error) => return responder.reply::<ThreadReadFileRangeResult>(Err(error)),
        };
        tokio::task::spawn_blocking(move || {
            responder.reply(read_range(&root, &p.path, p.offset, p.length))
        });
    }

    /// `thread.file_link`, for the browser of a remote device only.
    pub(super) fn thread_file_link(
        &self,
        connection: u64,
        p: ThreadFileLinkParams,
        responder: Responder,
    ) {
        let Some(device) = self.connection_devices.get(&connection).cloned() else {
            let error = invalid("only a remote device asks for a link to a file");
            return responder.reply::<ThreadFileLinkResult>(Err(error));
        };
        let root = match self.thread_root(&p.thread_id) {
            Ok(root) => root,
            Err(error) => return responder.reply::<ThreadFileLinkResult>(Err(error)),
        };
        let links = self.remote.links();
        tokio::task::spawn_blocking(move || {
            responder.reply(open_media(&root, &p.path).and_then(|media| {
                if !is_played_mime(media.mime) {
                    return Err(invalid(format!("{} is not a video or a sound", p.path)));
                }
                let link = Link { device, thread_id: p.thread_id, path: p.path };
                Ok(ThreadFileLinkResult {
                    url: format!("/media/{}", links.give(link, Instant::now())),
                    size: media.size,
                    modified: media.modified,
                })
            }))
        });
    }

    pub(super) fn thread_list_dir(&self, p: ThreadListDirParams, responder: Responder) {
        let root = match self.thread_root(&p.thread_id) {
            Ok(root) => root,
            Err(error) => return responder.reply::<ThreadListDirResult>(Err(error)),
        };
        tokio::task::spawn_blocking(move || {
            responder.reply(read_dir(&root, &p.path, p.include_ignored))
        });
    }

    pub(super) fn thread_stat(&self, p: ThreadStatParams, responder: Responder) {
        let root = match self.thread_root(&p.thread_id) {
            Ok(root) => root,
            Err(error) => return responder.reply::<ThreadStatResult>(Err(error)),
        };
        if p.paths.len() > MAX_STAT_PATHS {
            return responder.reply::<ThreadStatResult>(Err(invalid(format!(
                "at most {MAX_STAT_PATHS} paths at once"
            ))));
        }
        tokio::task::spawn_blocking(move || {
            responder.reply(Ok(ThreadStatResult { found: stat(&root, &p.paths) }))
        });
    }

    /// Off the core task: it reads every file of the directory.
    pub(super) fn thread_search(&self, p: ThreadSearchParams, responder: Responder) {
        let root = match self.thread_root(&p.thread_id) {
            Ok(root) => root,
            Err(error) => return responder.reply::<ThreadSearchResult>(Err(error)),
        };
        let matcher = match word_matcher(&p.query, p.whole_word, p.case_sensitive) {
            Ok(matcher) => matcher,
            Err(error) => return responder.reply::<ThreadSearchResult>(Err(error)),
        };
        let limit = p
            .limit
            .map_or(DEFAULT_SEARCH_MATCHES, |limit| (limit as usize).clamp(1, MAX_SEARCH_MATCHES));
        tokio::task::spawn_blocking(move || {
            let (matches, incomplete) = search(&root, &matcher, limit, MAX_SEARCH_TIME);
            responder.reply(Ok(ThreadSearchResult { matches, incomplete }));
        });
    }

    fn file_root(&self, plugin: &str, root: &FileRoot) -> Result<PathBuf, String> {
        match root {
            FileRoot::Own => Ok(self.config.plugin_data_dir(plugin)),
            FileRoot::Thread(id) => self
                .supervisor
                .thread(id)
                .map(|thread| PathBuf::from(&thread.cwd))
                .ok_or_else(|| format!("thread {id} does not exist")),
            FileRoot::WorkingDir(dir) => {
                let wanted = Path::new(dir);
                let wanted_real = wanted.canonicalize().ok();
                let known = self.supervisor.threads().any(|thread| {
                    let cwd = Path::new(&thread.cwd);
                    cwd == wanted
                        || (wanted_real.is_some() && cwd.canonicalize().ok() == wanted_real)
                });
                if known {
                    Ok(wanted.to_path_buf())
                } else {
                    Err(format!("{dir:?} is not a folder a thread works in"))
                }
            }
            // Which folders under it may be read, the host checked against the
            // plugin's `home-files` permission.
            FileRoot::Home => {
                self.config.home().ok_or_else(|| "the home folder is not known".to_owned())
            }
        }
    }

    pub(super) fn plugin_read_file(
        &self,
        plugin: &str,
        root: &FileRoot,
        path: &str,
    ) -> Result<Option<String>, String> {
        let Some(path) = inside(&self.file_root(plugin, root)?, path)? else {
            return Ok(None);
        };
        if !path.is_file() {
            return Ok(None);
        }
        let file =
            std::fs::File::open(&path).map_err(|error| format!("cannot read {path:?}: {error}"))?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("cannot read {path:?}: {error}"))?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(format!("{path:?} is larger than {MAX_FILE_BYTES} bytes"));
        }
        String::from_utf8(bytes).map(Some).map_err(|_| format!("{path:?} is not text"))
    }

    /// Replaces a text file of the plugin's own folder and says where it is.
    pub(super) fn plugin_write_file(
        &self,
        plugin: &str,
        path: &str,
        content: &str,
    ) -> Result<String, String> {
        write_inside(&self.config.plugin_data_dir(plugin), path, content)
    }

    /// The start of a file of any size, up to `max_bytes` (at most
    /// [`MAX_FILE_BYTES`]), cut back to whole characters.
    pub(super) fn plugin_file_head(
        &self,
        plugin: &str,
        root: &FileRoot,
        path: &str,
        max_bytes: u32,
    ) -> Result<Option<String>, String> {
        let Some(path) = inside(&self.file_root(plugin, root)?, path)? else {
            return Ok(None);
        };
        if !path.is_file() {
            return Ok(None);
        }
        let file =
            std::fs::File::open(&path).map_err(|error| format!("cannot read {path:?}: {error}"))?;
        let mut bytes = Vec::new();
        file.take(u64::from(max_bytes).min(MAX_FILE_BYTES))
            .read_to_end(&mut bytes)
            .map_err(|error| format!("cannot read {path:?}: {error}"))?;
        match String::from_utf8(bytes) {
            Ok(text) => Ok(Some(text)),
            // A character cut by the limit is dropped; anything else is not text.
            Err(error) => {
                let valid = error.utf8_error().valid_up_to();
                if error.utf8_error().error_len().is_some() {
                    return Err(format!("{path:?} is not text"));
                }
                let mut bytes = error.into_bytes();
                bytes.truncate(valid);
                Ok(Some(String::from_utf8(bytes).unwrap_or_default()))
            }
        }
    }

    /// The entries of a folder, with when each was last written. An entry that
    /// cannot be told about is left out.
    pub(super) fn plugin_list_entries(
        &self,
        plugin: &str,
        root: &FileRoot,
        dir: &str,
    ) -> Result<Vec<FileEntry>, String> {
        let Some(dir) = inside(&self.file_root(plugin, root)?, dir)? else {
            return Ok(Vec::new());
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Ok(Vec::new());
        };
        let mut entries: Vec<FileEntry> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let metadata = entry.path().metadata().ok()?;
                let modified = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
                let modified = u64::try_from(modified.as_millis()).ok()?;
                Some(FileEntry { name, is_dir: metadata.is_dir(), modified })
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    /// The keys of a table of a JSON or TOML file, which may be larger than what
    /// `read` hands over, since only the names go to the plugin.
    pub(super) fn plugin_object_keys(
        &self,
        plugin: &str,
        root: &FileRoot,
        path: &str,
        table: Option<&str>,
    ) -> Result<Option<Vec<String>>, String> {
        let Some(path) = inside(&self.file_root(plugin, root)?, path)? else {
            return Ok(None);
        };
        if !path.is_file() {
            return Ok(None);
        }
        let file =
            std::fs::File::open(&path).map_err(|error| format!("cannot read {path:?}: {error}"))?;
        let mut bytes = Vec::new();
        file.take(MAX_KEYS_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("cannot read {path:?}: {error}"))?;
        if bytes.len() as u64 > MAX_KEYS_FILE_BYTES {
            return Err(format!("{path:?} is larger than {MAX_KEYS_FILE_BYTES} bytes"));
        }
        let text = String::from_utf8(bytes).map_err(|_| format!("{path:?} is not text"))?;
        let toml = path.extension().is_some_and(|extension| extension == "toml");
        qcc_plugin_host::object_keys(&text, toml, table)
            .map(Some)
            .map_err(|error| format!("cannot read {path:?}: {error}"))
    }

    pub(super) fn plugin_list_files(
        &self,
        plugin: &str,
        root: &FileRoot,
        dir: &str,
    ) -> Result<Vec<String>, String> {
        let Some(dir) = inside(&self.file_root(plugin, root)?, dir)? else {
            return Ok(Vec::new());
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Ok(Vec::new());
        };
        let mut names: Vec<String> =
            entries.flatten().filter_map(|entry| entry.file_name().into_string().ok()).collect();
        names.sort();
        Ok(names)
    }
}

/// `relative` as the working directory has it: `/`-separated, without `.` parts.
/// Only meaningful for a path [`inside`] took.
fn normalized(relative: &str) -> String {
    Path::new(relative)
        .components()
        .filter_map(|c| match c {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn does_not_exist(path: &str) -> RpcError {
    invalid(format!("{path} does not exist"))
}

/// What `thread.read_file` reads: an absolute `path` as it is, any other one under `root`.
fn show_file(root: &Path, path: &str, limit: u64) -> Result<ThreadReadFileResult, RpcError> {
    let (file_path, shown) = locate(root, path)?;
    read_at(&file_path, path, shown, limit)
}

/// Where the path a client asks for leads, and how the answer names it.
fn locate(root: &Path, path: &str) -> Result<(PathBuf, String), RpcError> {
    let absolute = Path::new(path);
    if !absolute.is_absolute() {
        let found = inside(root, path).map_err(invalid)?.ok_or_else(|| does_not_exist(path))?;
        return Ok((found, normalized(path)));
    }
    let tidy: PathBuf = absolute.components().collect();
    Ok((absolute.to_path_buf(), tidy.to_string_lossy().into_owned()))
}

/// A video, sound or model file, opened to be read in parts.
pub(crate) struct Media {
    pub(crate) file: std::fs::File,
    pub(crate) size: u64,
    /// Milliseconds since 1970; 0 when the system does not say.
    pub(crate) modified: u64,
    pub(crate) mime: &'static str,
}

/// The media file at `path`, taken and checked as `thread.read_file` takes it.
pub(crate) fn open_media(root: &Path, path: &str) -> Result<Media, RpcError> {
    let mime = media_mime(path)
        .ok_or_else(|| invalid(format!("{path} is not a video, sound or model file")))?;
    let (file_path, _) = locate(root, path)?;
    let (file, metadata) = open_regular(&file_path, path)?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|time| u64::try_from(time.as_millis()).ok())
        .unwrap_or_default();
    Ok(Media { file, size: metadata.len(), modified, mime })
}

/// Up to `length` bytes of `file` from `offset`: none past its end.
pub(crate) fn read_part(
    file: &mut std::fs::File,
    offset: u64,
    length: u32,
) -> std::io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = vec![0; length as usize];
    let read = read_up_to(file, &mut bytes)?;
    bytes.truncate(read);
    Ok(bytes)
}

fn read_range(
    root: &Path,
    path: &str,
    offset: u64,
    length: u32,
) -> Result<ThreadReadFileRangeResult, RpcError> {
    let mut media = open_media(root, path)?;
    let left = media.size.saturating_sub(offset);
    let length = u64::from(length.min(MAX_RANGE_BYTES)).min(left);
    let length = u32::try_from(length).unwrap_or(MAX_RANGE_BYTES);
    let bytes = if length == 0 {
        Vec::new()
    } else {
        read_part(&mut media.file, offset, length)
            .map_err(|error| invalid(format!("cannot read {path}: {error}")))?
    };
    Ok(ThreadReadFileRangeResult {
        size: media.size,
        modified: media.modified,
        mime: media.mime.to_owned(),
        data: base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

/// A file under `root` read to be shown, see [`read_at`].
pub(super) fn read_file(
    root: &Path,
    relative: &str,
    limit: u64,
) -> Result<ThreadReadFileResult, RpcError> {
    let path = inside(root, relative).map_err(invalid)?.ok_or_else(|| does_not_exist(relative))?;
    read_at(&path, relative, normalized(relative), limit)
}

/// Opens `path` without waiting for the other end of a pipe or a device, in case the
/// file that was looked at has since become one.
fn open_without_blocking(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK);
    options.open(path)
}

/// Opens a regular file to be read; nothing else is opened. `asked` names it in errors.
fn open_regular(path: &Path, asked: &str) -> Result<(std::fs::File, std::fs::Metadata), RpcError> {
    let cannot = |error: std::io::Error| invalid(format!("cannot read {asked}: {error}"));
    let regular = |metadata: &std::fs::Metadata| {
        if metadata.is_dir() {
            Err(invalid(format!("{asked} is a folder")))
        } else if !metadata.is_file() {
            Err(invalid(format!("{asked} is not a regular file")))
        } else {
            Ok(())
        }
    };
    // Before opening: opening a device can act on it.
    regular(&std::fs::metadata(path).map_err(|_| does_not_exist(asked))?)?;
    let file = open_without_blocking(path).map_err(cannot)?;
    let metadata = file.metadata().map_err(cannot)?;
    regular(&metadata)?;
    Ok((file, metadata))
}

/// The file at `path` read to be shown: text up to `limit` bytes, a picture up to
/// [`MAX_READ_BYTES`], anything else only named. `asked` names it in errors, `shown`
/// in the answer. Only a regular file is read.
fn read_at(
    path: &Path,
    asked: &str,
    shown: String,
    limit: u64,
) -> Result<ThreadReadFileResult, RpcError> {
    let cannot = |error: std::io::Error| invalid(format!("cannot read {asked}: {error}"));
    let (mut file, metadata) = open_regular(path, asked)?;
    let size = metadata.len();
    let mut head = vec![0; SNIFF_BYTES];
    let read = read_up_to(&mut file, &mut head).map_err(cannot)?;
    head.truncate(read);
    let name = path.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    let mime = guess_mime(&name, &head);
    let picture = mime.starts_with("image/");
    let most = if picture { MAX_READ_BYTES } else { limit };
    let result = |content| ThreadReadFileResult { path: shown.clone(), size, content };
    if size > most {
        return Ok(result(FileContent::TooLarge { limit: most }));
    }
    if !picture && head.contains(&0) {
        return Ok(result(FileContent::Binary));
    }
    let mut bytes = head;
    // The file may have grown since it was measured, and some (in `/proc`) report no
    // size at all: never much more than the limit.
    let rest = (most + 1).saturating_sub(bytes.len() as u64);
    (&mut file).take(rest).read_to_end(&mut bytes).map_err(cannot)?;
    if bytes.len() as u64 > most {
        return Ok(result(FileContent::TooLarge { limit: most }));
    }
    let content = if picture {
        FileContent::Image {
            mime: mime.to_owned(),
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        }
    } else {
        match String::from_utf8(bytes) {
            Ok(text) => FileContent::Text { text },
            Err(_) => FileContent::Binary,
        }
    };
    Ok(result(content))
}

fn read_up_to(file: &mut std::fs::File, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

fn read_dir(
    root: &Path,
    relative: &str,
    include_ignored: bool,
) -> Result<ThreadListDirResult, RpcError> {
    let not_found = || invalid(format!("{relative:?} does not exist"));
    let dir = inside(root, relative).map_err(invalid)?.ok_or_else(not_found)?;
    if !dir.is_dir() {
        return Err(invalid(format!("{relative} is not a folder")));
    }
    let root = root.canonicalize().map_err(|_| not_found())?;
    let (entries, incomplete) = list_dir(&root, &dir, &normalized(relative), include_ignored);
    Ok(ThreadListDirResult { entries, incomplete })
}

/// Which of `paths` are there: an absolute one if it is a file or a folder, any other
/// one under `root`, where a path that leads out is not.
fn stat(root: &Path, paths: &[String]) -> Vec<PathMatch> {
    paths
        .iter()
        .filter_map(|asked| {
            let dir = if Path::new(asked).is_absolute() {
                let metadata = std::fs::metadata(asked).ok()?;
                (metadata.is_dir() || metadata.is_file()).then(|| metadata.is_dir())?
            } else {
                inside(root, asked).ok()??.is_dir()
            };
            Some(PathMatch { path: asked.clone(), dir, positions: Vec::new() })
        })
        .collect()
}

/// A matcher of `query` as a literal. A whole word is asked for by a word boundary
/// at each end that is a word character: `foo(` must not follow a word character,
/// but may be followed by anything.
fn word_matcher(
    query: &str,
    whole_word: bool,
    case_sensitive: bool,
) -> Result<RegexMatcher, RpcError> {
    if query.is_empty() {
        return Err(invalid("the query is empty"));
    }
    if query.contains(['\n', '\r']) {
        return Err(invalid("the query must fit in one line"));
    }
    let boundary = |c: Option<char>| {
        if whole_word && c.is_some_and(regex_syntax::is_word_character) { r"\b" } else { "" }
    };
    let pattern = format!(
        "{}{}{}",
        boundary(query.chars().next()),
        regex_syntax::escape(query),
        boundary(query.chars().next_back())
    );
    RegexMatcherBuilder::new()
        .case_insensitive(!case_sensitive)
        .line_terminator(Some(b'\n'))
        .build(&pattern)
        .map_err(|error| invalid(format!("cannot search for {query:?}: {error}")))
}

/// The first `limit` matches under `root`, in the walk's order (by path, segment
/// by segment), and whether there were more or the walk ran out of `budget`. A
/// root that is not there has none.
fn search(
    root: &Path,
    matcher: &RegexMatcher,
    limit: usize,
    budget: Duration,
) -> (Vec<SearchMatch>, bool) {
    let started = Instant::now();
    let Ok(root) = root.canonicalize() else {
        return (Vec::new(), false);
    };
    // Files are read whole and binary ones skipped before the searcher sees them.
    let mut searcher =
        SearcherBuilder::new().line_number(true).binary_detection(BinaryDetection::none()).build();
    let mut matches = Vec::new();
    for entry in walker(&root).sort_by_file_name(Ord::cmp).build().flatten() {
        if started.elapsed() > budget {
            return (matches, true);
        }
        // Links are not followed: one may lead out of the root, and one that stays
        // inside leads to what the walk finds where it points anyway.
        if entry.path_is_symlink() || !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Some(relative) = entry.path().strip_prefix(&root).ok().and_then(Path::to_str) else {
            continue;
        };
        let Some(bytes) = searchable(entry.path()) else { continue };
        let mut sink =
            Collect { matcher, path: slashed(relative), matches: &mut matches, wanted: limit + 1 };
        // A file that fails to search halfway keeps the matches found before.
        let _ = searcher.search_slice(matcher, &bytes, &mut sink);
        if matches.len() > limit {
            matches.truncate(limit);
            return (matches, true);
        }
    }
    (matches, false)
}

/// The bytes of a file worth searching: not too large, and text (no NUL byte).
fn searchable(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_SEARCH_FILE_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    // The file may have grown since it was measured.
    file.take(MAX_SEARCH_FILE_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_SEARCH_FILE_BYTES && !bytes.contains(&0)).then_some(bytes)
}

struct Collect<'a> {
    matcher: &'a RegexMatcher,
    path: String,
    matches: &'a mut Vec<SearchMatch>,
    wanted: usize,
}

impl Sink for Collect<'_> {
    type Error = std::io::Error;

    fn matched(&mut self, _: &Searcher, found: &SinkMatch<'_>) -> Result<bool, Self::Error> {
        let line = found.bytes();
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let number = found.line_number().unwrap_or(0) as u32;
        let chars = |bytes: &[u8]| String::from_utf8_lossy(bytes).chars().count();
        let text: Vec<char> = String::from_utf8_lossy(line).chars().collect();
        let mut spans = Vec::new();
        self.matcher
            .find_iter(line, |m| {
                spans.push((chars(&line[..m.start()]), chars(&line[m.start()..m.end()])));
                self.matches.len() + spans.len() < self.wanted
            })
            .map_err(std::io::Error::other)?;
        for (start, length) in spans {
            let (text_start, line_text) = if text.len() <= MAX_LINE_CHARS {
                (0, text.iter().collect())
            } else {
                let from = start.saturating_sub(LINE_LEAD_CHARS).min(text.len() - MAX_LINE_CHARS);
                (from, text[from..from + MAX_LINE_CHARS].iter().collect())
            };
            self.matches.push(SearchMatch {
                path: self.path.clone(),
                line: number,
                column: start as u32 + 1,
                length: length as u32,
                line_text,
                text_start: text_start as u32,
            });
        }
        Ok(self.matches.len() < self.wanted)
    }
}

/// `relative` under `root`, if it is there. A path that climbs out, by `..`, by
/// being absolute or through a link, is refused; one that does not exist is `None`.
fn inside(root: &Path, relative: &str) -> Result<Option<PathBuf>, String> {
    let relative = Path::new(relative);
    let plain =
        relative.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if !plain {
        return Err(format!("{relative:?} must be a relative path that stays inside its folder"));
    }
    let (Ok(root), Ok(path)) = (root.canonicalize(), root.join(relative).canonicalize()) else {
        return Ok(None);
    };
    if !path.starts_with(&root) {
        return Err(format!("{relative:?} leads out of its folder"));
    }
    Ok(Some(path))
}

/// Replaces `relative` under `root` atomically and returns its absolute path.
fn write_inside(root: &Path, relative: &str, content: &str) -> Result<String, String> {
    let relative = Path::new(relative);
    let plain = relative.components().all(|c| matches!(c, Component::Normal(_)));
    if !plain || relative.file_name().is_none() {
        return Err(format!("{relative:?} must be a relative path to a file inside the folder"));
    }
    if content.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("{relative:?} is larger than {MAX_FILE_BYTES} bytes"));
    }
    let failed = |error: std::io::Error| format!("cannot write {relative:?}: {error}");
    let path = std::path::absolute(root.join(relative)).map_err(failed)?;
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(format!("{relative:?} names no file"));
    };
    std::fs::create_dir_all(parent).map_err(failed)?;
    let inside = parent.canonicalize().map_err(failed)?;
    if !inside.starts_with(root.canonicalize().map_err(failed)?) {
        return Err(format!("{relative:?} leads out of its folder"));
    }
    let mut draft = name.to_os_string();
    draft.push(".new");
    let draft = parent.join(draft);
    std::fs::write(&draft, content).map_err(failed)?;
    std::fs::rename(&draft, &path).map_err(failed)?;
    path.into_os_string().into_string().map_err(|path| format!("{path:?} is not UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_writes_only_inside_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("own");

        let written = write_inside(&root, "a/overlay.yml", "one").unwrap();
        write_inside(&root, "a/overlay.yml", "two").unwrap();
        assert!(Path::new(&written).is_absolute());
        assert_eq!(std::fs::read_to_string(&written).unwrap(), "two");
        for outside in ["../x", "/etc/passwd", "a/../../x", ""] {
            assert!(write_inside(&root, outside, "x").is_err(), "{outside:?}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path(), root.join("up")).unwrap();
            assert!(write_inside(&root, "up/x", "x").is_err(), "a link out is refused");
        }
    }

    #[test]
    fn a_path_stays_inside_its_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir_all(root.join(".qcc/notes")).unwrap();
        std::fs::write(root.join(".qcc/notes/a.md"), "a").unwrap();
        std::fs::write(dir.path().join("secret"), "s").unwrap();

        let found = inside(&root, ".qcc/notes/a.md").unwrap().unwrap();
        assert!(found.ends_with(".qcc/notes/a.md"));
        assert_eq!(inside(&root, "missing.md").unwrap(), None);
        assert!(inside(&root, "../secret").is_err());
        assert!(inside(&root, "/etc/passwd").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("secret"), root.join("link")).unwrap();
            assert!(inside(&root, "link").is_err(), "a link out of the root is refused");
        }
    }

    fn content(root: &Path, path: &str) -> FileContent {
        read_file(root, path, DEFAULT_TEXT_BYTES).unwrap().content
    }

    #[test]
    fn files_are_read_as_text_pictures_or_neither() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "fn main() {}\n").unwrap();
        std::fs::write(root.join("logo.png"), b"\x89PNG\r\n\x1a\n\0\0rest").unwrap();
        std::fs::write(root.join("blob.bin"), [1u8, 0, 2, 3]).unwrap();
        std::fs::write(root.join("latin1.txt"), [b'c', b'a', b'f', 0xe9]).unwrap();
        std::fs::write(root.join("big.txt"), "x".repeat(100)).unwrap();

        let read = read_file(root, "./src/a.rs", DEFAULT_TEXT_BYTES).unwrap();
        assert_eq!(read.path, "src/a.rs");
        assert_eq!(read.size, 13);
        assert_eq!(read.content, FileContent::Text { text: "fn main() {}\n".into() });
        let FileContent::Image { mime, data } = content(root, "logo.png") else {
            panic!("a picture is read as one");
        };
        assert_eq!(mime, "image/png");
        assert!(!data.is_empty());
        assert_eq!(content(root, "blob.bin"), FileContent::Binary);
        assert_eq!(content(root, "latin1.txt"), FileContent::Binary);
        assert_eq!(
            read_file(root, "big.txt", 10).unwrap().content,
            FileContent::TooLarge { limit: 10 }
        );
        assert!(read_file(root, "src", DEFAULT_TEXT_BYTES).is_err(), "a folder is not a file");
        assert!(read_file(root, "missing.rs", DEFAULT_TEXT_BYTES).is_err());
    }

    #[test]
    fn media_is_read_in_parts_within_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("a.mp4"), b"0123456789").unwrap();
        let part = |offset, length| {
            let read = read_range(root, "a.mp4", offset, length).unwrap();
            assert_eq!((read.size, read.mime.as_str()), (10, "video/mp4"));
            base64::engine::general_purpose::STANDARD.decode(read.data).unwrap()
        };

        assert_eq!(part(0, 4), b"0123");
        assert_eq!(part(6, 100), b"6789");
        assert_eq!(part(0, u32::MAX), b"0123456789");
        assert_eq!(part(10, 4), b"");
        assert_eq!(part(u64::MAX, 4), b"");
        assert_eq!(part(3, 0), b"");

        let big = root.join("big.stl");
        std::fs::File::create(&big).unwrap().set_len(u64::from(MAX_RANGE_BYTES) + 5).unwrap();
        let read = read_range(root, "big.stl", 0, u32::MAX).unwrap();
        let data = base64::engine::general_purpose::STANDARD.decode(read.data).unwrap();
        assert_eq!(data.len(), MAX_RANGE_BYTES as usize, "no more than one part at once");
    }

    #[test]
    fn media_is_read_under_the_rules_of_read_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir_all(root.join("folder.mp4")).unwrap();
        std::fs::write(root.join("a.mp4"), "a").unwrap();
        std::fs::write(root.join("notes.txt"), "text").unwrap();
        std::fs::write(dir.path().join("out.mp4"), "out").unwrap();
        let outside = dir.path().join("out.mp4").to_str().unwrap().to_owned();

        for path in ["a.mp4", "./a.mp4", &outside] {
            assert!(read_range(&root, path, 0, 1).is_ok(), "{path} is read, as read_file reads it");
            assert!(show_file(&root, path, DEFAULT_TEXT_BYTES).is_ok(), "{path}");
        }
        for path in ["../out.mp4", "missing.mp4", "folder.mp4", "notes.txt", ""] {
            assert!(read_range(&root, path, 0, 1).is_err(), "{path} is refused");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, root.join("link.mp4")).unwrap();
            assert!(read_range(&root, "link.mp4", 0, 1).is_err(), "a link out is refused");
            std::process::Command::new("mkfifo").arg(root.join("pipe.mp4")).status().unwrap();
            if root.join("pipe.mp4").exists() {
                assert!(read_range(&root, "pipe.mp4", 0, 1).is_err(), "a pipe is not opened");
            }
        }
    }

    #[test]
    fn nothing_outside_the_root_is_read_listed_or_found() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "a").unwrap();
        std::fs::create_dir(dir.path().join("outside")).unwrap();
        std::fs::write(dir.path().join("secret"), "s").unwrap();
        std::fs::write(dir.path().join("outside/x"), "x").unwrap();

        let secret = dir.path().join("secret").to_str().unwrap().to_owned();
        for path in ["../secret", "src/../../secret", &secret] {
            assert!(read_file(&root, path, DEFAULT_TEXT_BYTES).is_err(), "{path} is refused");
            assert!(read_dir(&root, path, false).is_err(), "{path} is not listed");
        }
        for path in ["../secret", "src/../../secret"] {
            assert!(show_file(&root, path, DEFAULT_TEXT_BYTES).is_err(), "{path} is not shown");
        }
        assert!(read_dir(&root, "..", false).is_err());
        let paths: Vec<String> = ["src/a.rs", "src", "../secret", "src/../../secret", "missing"]
            .map(String::from)
            .into();
        let found: Vec<(String, bool)> =
            stat(&root, &paths).into_iter().map(|m| (m.path, m.dir)).collect();
        assert_eq!(found, [("src/a.rs".to_owned(), false), ("src".to_owned(), true)]);

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(dir.path().join("secret"), root.join("secret-link")).unwrap();
            symlink(dir.path().join("outside"), root.join("outside-link")).unwrap();
            symlink(root.join("src/a.rs"), root.join("inner-link")).unwrap();
            assert!(read_file(&root, "secret-link", DEFAULT_TEXT_BYTES).is_err());
            assert!(show_file(&root, "secret-link", DEFAULT_TEXT_BYTES).is_err());
            assert!(show_file(&root, "outside-link/x", DEFAULT_TEXT_BYTES).is_err());
            assert!(read_file(&root, "outside-link/x", DEFAULT_TEXT_BYTES).is_err());
            assert!(read_dir(&root, "outside-link", false).is_err());
            let links: Vec<String> = ["secret-link", "outside-link/x"].map(String::from).into();
            assert!(stat(&root, &links).is_empty());
            // A link that stays inside is read, and listed; those leading out are not.
            assert_eq!(content(&root, "inner-link"), FileContent::Text { text: "a".into() });
            let names: Vec<(String, bool)> = read_dir(&root, "", false)
                .unwrap()
                .entries
                .into_iter()
                .map(|e| (e.name, e.link))
                .collect();
            assert_eq!(names, [("src".to_owned(), false), ("inner-link".to_owned(), true)]);
            let everything: Vec<String> =
                read_dir(&root, "", true).unwrap().entries.into_iter().map(|e| e.name).collect();
            assert_eq!(everything, ["src", "inner-link"], "not even with what git ignores");
            // A folder reached through a link lists its entries under the link.
            symlink(root.join("src"), root.join("src-link")).unwrap();
            let through: Vec<String> = read_dir(&root, "./src-link", false)
                .unwrap()
                .entries
                .into_iter()
                .map(|e| e.path)
                .collect();
            assert_eq!(through, ["src-link/a.rs"]);
        }
    }

    #[test]
    fn an_absolute_path_is_shown_wherever_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(dir.path().join("outside")).unwrap();
        std::fs::write(dir.path().join("outside/x.txt"), "x").unwrap();
        let text = |path: &str| dir.path().join(path).to_str().unwrap().to_owned();
        let file = text("outside/x.txt");

        assert!(read_file(&root, &file, DEFAULT_TEXT_BYTES).is_err(), "skills stay inside");
        let read = show_file(&root, &file, DEFAULT_TEXT_BYTES).unwrap();
        assert_eq!((read.path.as_str(), read.size), (file.as_str(), 1));
        assert_eq!(read.content, FileContent::Text { text: "x".into() });
        assert_eq!(show_file(&root, &file, 0).unwrap().content, FileContent::TooLarge { limit: 0 });
        assert!(show_file(&root, &text("outside"), DEFAULT_TEXT_BYTES).is_err());
        assert!(show_file(&root, &text("missing"), DEFAULT_TEXT_BYTES).is_err());

        let paths = [file.clone(), text("outside"), text("missing")];
        let found: Vec<(String, bool)> =
            stat(&root, &paths).into_iter().map(|m| (m.path, m.dir)).collect();
        assert_eq!(found, [(file, false), (text("outside"), true)]);
    }

    #[cfg(unix)]
    #[test]
    fn only_a_regular_file_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let pipe = root.join("pipe");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        let pipe = pipe.to_str().unwrap();

        for path in ["pipe", pipe, "/dev/null", "/dev/zero"] {
            let error = show_file(root, path, DEFAULT_TEXT_BYTES).unwrap_err();
            assert!(error.message.contains("not a regular file"), "{path}: {error:?}");
        }
        assert!(stat(root, &[pipe.to_owned(), "/dev/zero".to_owned()]).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_that_reports_no_size_is_still_held_to_the_limit() {
        let root = Path::new("/");
        let read = show_file(root, "/proc/self/status", 10).unwrap();
        assert_eq!(read.content, FileContent::TooLarge { limit: 10 });
    }

    #[test]
    fn a_folder_lists_as_git_sees_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src/deep")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
        std::fs::create_dir_all(root.join("build")).unwrap();
        std::fs::create_dir_all(root.join(".github")).unwrap();
        std::fs::write(root.join(".gitignore"), "/build\n*.log\n").unwrap();
        std::fs::write(root.join("README.md"), "r").unwrap();
        std::fs::write(root.join("debug.log"), "l").unwrap();
        std::fs::write(root.join("src/lib.rs"), "l").unwrap();
        std::fs::write(root.join("src/trace.log"), "l").unwrap();

        let listed = read_dir(root, "", false).unwrap();
        let names: Vec<(&str, bool)> =
            listed.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect();
        assert_eq!(
            names,
            [(".github", true), ("src", true), (".gitignore", false), ("README.md", false)]
        );
        assert_eq!(listed.entries[3].size, Some(1));
        let inner = read_dir(root, "src", false).unwrap();
        let paths: Vec<&str> = inner.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["src/deep", "src/lib.rs"], "the root's .gitignore holds below it");
    }

    #[test]
    fn a_folder_lists_what_git_ignores_when_asked_and_marks_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for path in [
            "src/lib.rs",
            "src/trace.log",
            "node_modules/pkg/index.js",
            "build/out/a.txt",
            ".git/HEAD",
            "debug.log",
            "README.md",
        ] {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        std::fs::write(root.join(".gitignore"), "/build\n*.log\n").unwrap();
        let listed = |path: &str, include_ignored: bool| -> Vec<(String, bool)> {
            read_dir(root, path, include_ignored)
                .unwrap()
                .entries
                .into_iter()
                .map(|e| (e.path, e.ignored))
                .collect()
        };
        let owned = |entries: &[(&str, bool)]| -> Vec<(String, bool)> {
            entries.iter().map(|&(path, ignored)| (path.to_owned(), ignored)).collect()
        };

        assert_eq!(
            listed("", false),
            owned(&[("src", false), (".gitignore", false), ("README.md", false)])
        );
        assert_eq!(
            listed("", true),
            owned(&[
                ("build", true),
                ("node_modules", true),
                ("src", false),
                (".gitignore", false),
                ("README.md", false),
                ("debug.log", true),
            ]),
            "everything but .git, what is left out marked"
        );
        assert_eq!(listed("src", true), owned(&[("src/lib.rs", false), ("src/trace.log", true)]));
        // Inside an ignored folder everything is ignored, whatever names it.
        assert_eq!(listed("build", true), owned(&[("build/out", true)]));
        assert_eq!(listed("build/out", true), owned(&[("build/out/a.txt", true)]));
        assert_eq!(listed("node_modules/pkg", true), owned(&[("node_modules/pkg/index.js", true)]));
    }

    fn found(root: &Path, query: &str, whole_word: bool, case_sensitive: bool) -> Vec<String> {
        let matcher = word_matcher(query, whole_word, case_sensitive).unwrap();
        let (matches, incomplete) = search(root, &matcher, 100, MAX_SEARCH_TIME);
        assert!(!incomplete);
        matches
            .into_iter()
            .map(|m| format!("{}:{}:{}+{}", m.path, m.line, m.column, m.length))
            .collect()
    }

    #[test]
    fn a_word_is_found_by_its_bounds_and_its_case() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("a.rs"), "foo foobar _foo foo_bar a.foo(x) Foo\nxfoo( foo(\n")
            .unwrap();

        assert_eq!(found(root, "foo", true, true), ["a.rs:1:1+3", "a.rs:1:27+3", "a.rs:2:7+3"]);
        assert_eq!(
            found(root, "foo", true, false),
            ["a.rs:1:1+3", "a.rs:1:27+3", "a.rs:1:34+3", "a.rs:2:7+3"]
        );
        assert_eq!(found(root, "foo", false, true).len(), 7, "every foo, inside words too");
        // Only an end that is a word character needs a boundary.
        assert_eq!(found(root, "foo(", true, true), ["a.rs:1:27+4", "a.rs:2:7+4"]);
        // The query is a literal, not a pattern.
        assert_eq!(found(root, "a.foo", true, true), ["a.rs:1:25+5"]);
        assert!(found(root, "f.o", false, true).is_empty());
        assert!(word_matcher("", true, true).is_err());
        assert!(word_matcher("a\nb", true, true).is_err());
    }

    #[test]
    fn columns_count_characters_and_long_lines_are_cut_around_the_match() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let long = format!("{}needle{}", "x ".repeat(500), " y".repeat(500));
        std::fs::write(root.join("a.txt"), format!("привет needle\r\n{long}\n")).unwrap();

        let matcher = word_matcher("needle", true, true).unwrap();
        let (matches, _) = search(root, &matcher, 10, MAX_SEARCH_TIME);
        assert_eq!(matches[0].column, 8);
        assert_eq!(matches[0].line_text, "привет needle", "without its line ending");
        assert_eq!(matches[0].text_start, 0);
        let cut = &matches[1];
        assert_eq!((cut.line, cut.column, cut.length), (2, 1001, 6));
        assert_eq!(cut.line_text.chars().count(), MAX_LINE_CHARS);
        let at = (cut.column - 1 - cut.text_start) as usize;
        let shown: String = cut.line_text.chars().skip(at).take(6).collect();
        assert_eq!(shown, "needle");
    }

    #[test]
    fn a_search_reads_what_git_sees_and_nothing_outside() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        for path in ["src/a/x.rs", "src/a.rs", "node_modules/m.js", "target/t.rs", "build/b.rs"] {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "word\n").unwrap();
        }
        std::fs::create_dir_all(root.join(".github")).unwrap();
        std::fs::write(root.join(".github/ci.yml"), "word\n").unwrap();
        std::fs::write(root.join(".gitignore"), "/build\n*.log\n").unwrap();
        std::fs::write(root.join("trace.log"), "word\n").unwrap();
        std::fs::write(root.join("blob.bin"), b"word\n\0").unwrap();
        let big = format!("word\n{}", "x".repeat(MAX_SEARCH_FILE_BYTES as usize));
        std::fs::write(root.join("big.txt"), big).unwrap();
        std::fs::create_dir(dir.path().join("outside")).unwrap();
        std::fs::write(dir.path().join("outside/o.rs"), "word\n").unwrap();
        std::fs::write(dir.path().join("secret"), "word\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(dir.path().join("outside"), root.join("outside-link")).unwrap();
            symlink(dir.path().join("secret"), root.join("secret-link")).unwrap();
            symlink(root.join("src/a.rs"), root.join("inner-link")).unwrap();
        }

        assert_eq!(
            found(&root, "word", true, true),
            [".github/ci.yml:1:1+4", "src/a/x.rs:1:1+4", "src/a.rs:1:1+4"],
            "by path segment by segment; ignored, binary, large and linked files left out"
        );
        assert!(found(&dir.path().join("missing"), "word", true, true).is_empty());
    }

    #[test]
    fn a_search_stops_at_its_limit() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("a.txt"), "w w\nw\n").unwrap();
        std::fs::write(root.join("b.txt"), "w\nw\n").unwrap();
        let matcher = word_matcher("w", true, true).unwrap();
        let at = |limit| {
            let (matches, incomplete) = search(root, &matcher, limit, MAX_SEARCH_TIME);
            let lines: Vec<String> =
                matches.iter().map(|m| format!("{}:{}:{}", m.path, m.line, m.column)).collect();
            (lines, incomplete)
        };
        assert_eq!(at(2), (vec!["a.txt:1:1".to_owned(), "a.txt:1:3".to_owned()], true));
        assert!(at(4).1, "one match is left out");
        let (all, incomplete) = at(5);
        assert!(!incomplete, "exactly as many as the limit is complete");
        assert_eq!(all.len(), 5);
        assert_eq!(all[4], "b.txt:2:1");
        let (_, incomplete) = search(root, &matcher, 100, Duration::ZERO);
        assert!(incomplete, "a search out of time says so");
    }
}
