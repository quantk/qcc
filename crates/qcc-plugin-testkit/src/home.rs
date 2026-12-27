//! A made-up home folder for the parts of a plugin that read the user's.

use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use qcc_plugin_sdk::home::{Entry, Home};

/// A temporary folder standing in for the home, gone with the value. It reads as
/// the daemon's `files` import does, except that it has no `home-files` to check.
pub struct DirHome(tempfile::TempDir);

impl Default for DirHome {
    fn default() -> Self {
        Self::new()
    }
}

impl DirHome {
    pub fn new() -> Self {
        Self(tempfile::tempdir().expect("a temporary folder"))
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    /// Writes a file at `path`, relative to the home, making its folders.
    pub fn write(&self, path: &str, content: &str) {
        let path = self.path().join(path);
        std::fs::create_dir_all(path.parent().expect("a file")).expect("folders");
        std::fs::write(path, content).expect("a file is written");
    }

    /// [`DirHome::write`], last written `modified` milliseconds after the epoch.
    pub fn write_at(&self, path: &str, content: &str, modified: u64) {
        self.write(path, content);
        let file = std::fs::File::options()
            .write(true)
            .open(self.path().join(path))
            .expect("the file opens");
        file.set_modified(UNIX_EPOCH + Duration::from_millis(modified)).expect("a time is set");
    }
}

impl Home for DirHome {
    fn entries(&self, dir: &str) -> Vec<Entry> {
        let Ok(entries) = std::fs::read_dir(self.path().join(dir)) else { return Vec::new() };
        let mut entries: Vec<Entry> = entries
            .flatten()
            .filter_map(|entry| {
                let metadata = entry.path().metadata().ok()?;
                let modified = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
                Some(Entry {
                    name: entry.file_name().into_string().ok()?,
                    is_dir: metadata.is_dir(),
                    modified: u64::try_from(modified.as_millis()).ok()?,
                })
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries
    }

    fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.path().join(path)).ok()
    }

    fn head(&self, path: &str, max_bytes: u32) -> Option<String> {
        let mut bytes = std::fs::read(self.path().join(path)).ok()?;
        bytes.truncate(max_bytes as usize);
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn keys(&self, path: &str, table: Option<&str>) -> Vec<String> {
        let toml = path.ends_with(".toml");
        self.read(path)
            .and_then(|text| qcc_plugin_host::object_keys(&text, toml, table).ok())
            .unwrap_or_default()
    }
}
