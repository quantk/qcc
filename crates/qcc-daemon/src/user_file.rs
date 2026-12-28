//! The JSON files that keep what the user set up: the settings, the desktop's
//! settings, the paired devices, the index of secrets. When the daemon cannot take
//! one it starts from the defaults, and no write may then destroy what was there.

use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

pub(crate) struct UserFile<T> {
    path: PathBuf,
    parse: fn(&str) -> serde_json::Result<T>,
    /// What the daemon holds did not come from the file that was there.
    unread: bool,
}

impl<T: Default> UserFile<T> {
    /// The file and what it holds. A missing file holds the defaults, and so does
    /// one that cannot be read or parsed: that one is reported, and moved aside
    /// before the first write over it.
    pub(crate) fn open(path: PathBuf, parse: fn(&str) -> serde_json::Result<T>) -> (Self, T) {
        let read = match std::fs::read_to_string(&path) {
            Ok(text) => parse(&text).map(Some).map_err(|error| error.to_string()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        };
        let unread = read.is_err();
        let value = read
            .unwrap_or_else(|error| {
                tracing::warn!(path = %path.display(), error, "cannot use the file; using the defaults");
                None
            })
            .unwrap_or_default();
        (Self { path, parse, unread }, value)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn is_unread(&self) -> bool {
        self.unread
    }

    /// Call before writing over the file: moves it aside if the write would destroy
    /// something of the user's. The file is read again, as it may have been edited
    /// since the daemon started, for better or worse.
    pub(crate) fn keep(&mut self) -> io::Result<()> {
        let lost = match std::fs::read_to_string(&self.path) {
            Ok(text) => self.unread || (self.parse)(&text).is_err(),
            Err(error) => error.kind() != io::ErrorKind::NotFound,
        };
        if lost {
            self.move_aside()?;
        }
        self.unread = false;
        Ok(())
    }

    fn move_aside(&self) -> io::Result<()> {
        let mut number = 1u32;
        let copy = loop {
            let mut name = self.path.clone().into_os_string();
            name.push(".broken");
            if number > 1 {
                name.push(format!("-{number}"));
            }
            let copy = PathBuf::from(name);
            match std::fs::symlink_metadata(&copy) {
                Ok(_) => number += 1,
                Err(error) if error.kind() == io::ErrorKind::NotFound => break copy,
                Err(error) => return Err(error),
            }
        };
        std::fs::rename(&self.path, &copy)?;
        tracing::warn!(
            path = %self.path.display(),
            kept = %copy.display(),
            "moved aside a file that could not be used, before writing over it"
        );
        // Agents' variables in it may be API keys. Not through a link: that would
        // change a file elsewhere.
        if std::fs::symlink_metadata(&copy)?.is_file()
            && let Err(error) =
                std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o600))
        {
            tracing::warn!(path = %copy.display(), %error, "cannot make the copy private");
        }
        Ok(())
    }

    /// Written next to the old file and renamed over it, so a crash never leaves
    /// half a file. Only the user may read it: agents' variables are often API keys.
    pub(crate) fn save(&mut self, value: &T) -> io::Result<()>
    where
        T: serde::Serialize,
    {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;

        let text = serde_json::to_string_pretty(value).expect("settings serialize");
        let partial = self.path.with_extension("json.partial");
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&partial)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        self.keep()?;
        std::fs::rename(&partial, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    type Values = BTreeMap<String, u32>;

    fn open(path: &Path) -> (UserFile<Values>, Values) {
        UserFile::open(path.to_path_buf(), |text| serde_json::from_str(text))
    }

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn text(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn a_value_round_trips_through_a_private_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("values.json");
        let (mut file, values) = open(&path);
        assert_eq!(values, Values::new());
        file.save(&Values::from([("a".into(), 1)])).unwrap();
        assert_eq!(mode(&path), 0o600);
        file.save(&Values::from([("a".into(), 2)])).unwrap();
        assert_eq!(open(&path).1, Values::from([("a".into(), 2)]));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_write_moves_a_broken_file_aside_and_overwrites_no_earlier_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("values.json");
        let (first, second) =
            (dir.path().join("values.json.broken"), dir.path().join("values.json.broken-2"));
        std::fs::write(&path, r#"{"a": 1,}"#).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let (mut file, values) = open(&path);
        assert!(file.is_unread());
        assert_eq!(values, Values::new());
        assert_eq!(text(&path), r#"{"a": 1,}"#);

        file.save(&values).unwrap();
        assert_eq!(text(&first), r#"{"a": 1,}"#);
        assert_eq!(mode(&first), 0o600);
        assert_eq!(open(&path).1, Values::new());

        // Broken again, this time while the daemon runs.
        std::fs::write(&path, "{ again").unwrap();
        file.save(&values).unwrap();
        assert_eq!(text(&second), "{ again");
        assert_eq!(text(&first), r#"{"a": 1,}"#);
    }

    #[test]
    fn a_file_mended_after_it_was_not_read_is_kept_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("values.json");
        std::fs::write(&path, "{ not json").unwrap();
        let (mut file, values) = open(&path);
        std::fs::write(&path, r#"{"a": 1}"#).unwrap();
        file.save(&values).unwrap();
        assert_eq!(text(&dir.path().join("values.json.broken")), r#"{"a": 1}"#);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_destroyed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("values.json");
        // Not UTF-8: reading fails whoever runs the tests.
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        let (mut file, values) = open(&path);
        file.save(&values).unwrap();
        assert_eq!(std::fs::read(dir.path().join("values.json.broken")).unwrap(), [0xff, 0xfe]);
        assert_eq!(open(&path).1, Values::new());
    }
}
