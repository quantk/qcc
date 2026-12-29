//! The repositories qcc cloned for reviews: which there are, and deleting them.
//!
//! Each is recorded before anything is made on the disk, and only what is recorded is
//! ever deleted. A clone has a folder of its own with two things in it: [`MARKER`], which
//! holds the id of the record, and the repository, which an environment plugin fills.
//! Whatever does not look exactly like that is left alone: a link in its place, another
//! folder under its name, a file someone put beside the repository.

use std::io::{self, Write as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::user_file::UserFile;

const MARKER: &str = ".qcc-clone";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CloneState {
    Making,
    Ready,
    /// Nothing is made from it any more; parts of it may be gone.
    Removing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CloneRecord {
    pub id: String,
    /// The environment that made it and makes directories from it.
    pub environment: String,
    /// As its server names it: `shop/shop-api`.
    pub repository: String,
    /// The keys (`host/path`) of the repository.
    pub remotes: Vec<String>,
    /// The clone's own folder, without symbolic links.
    pub folder: PathBuf,
    /// The name of the repository in `folder`.
    pub name: String,
    /// The inode of `folder`: another folder under the same name is not it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inode: Option<u64>,
    pub state: CloneState,
    /// Milliseconds since the Unix epoch, as all times here.
    pub created_at: u64,
    pub used_at: u64,
    /// It is or was in a project of the user's: theirs from then on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adopted: bool,
    /// Why it was not deleted when that was last tried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

impl CloneRecord {
    pub fn repository_dir(&self) -> String {
        self.folder.join(&self.name).display().to_string()
    }

    pub fn holds(&self, path: &Path) -> bool {
        path.starts_with(&self.folder)
    }

    pub fn is_of(&self, remotes: &[String]) -> bool {
        self.remotes.iter().any(|own| remotes.iter().any(|remote| own.eq_ignore_ascii_case(remote)))
    }

    /// The server it is from: `gitlab.example.com`.
    pub fn host(&self) -> &str {
        self.remotes.first().and_then(|key| key.split('/').next()).unwrap_or_default()
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Registry {
    clones: Vec<CloneRecord>,
}

pub(crate) struct NewClone<'a> {
    /// The folder clones are made in.
    pub root: &'a Path,
    pub environment: &'a str,
    pub repository: &'a str,
    pub remotes: &'a [String],
    pub now: u64,
}

pub(crate) struct Clones {
    file: UserFile<Registry>,
    registry: Registry,
}

/// Why a clone is still there.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotRemoved {
    /// Nothing of it was touched.
    Untouched(String),
    /// Some of it is gone.
    Partly(String),
}

impl Clones {
    pub fn open(path: PathBuf) -> Self {
        let (file, registry) = UserFile::open(path, |text| serde_json::from_str(text));
        Self { file, registry }
    }

    pub fn all(&self) -> &[CloneRecord] {
        &self.registry.clones
    }

    pub fn get(&self, id: &str) -> Option<&CloneRecord> {
        self.all().iter().find(|clone| clone.id == id)
    }

    /// The clone `dir` is in or is.
    pub fn holding(&self, dir: &str) -> Option<&CloneRecord> {
        self.all().iter().find(|clone| clone.holds(Path::new(dir)))
    }

    /// The clone of a repository to make a directory from. One whose folder is not there,
    /// as on a disk that is not mounted, is passed over but not forgotten.
    pub fn of(&self, remotes: &[String]) -> Option<&CloneRecord> {
        let usable = |clone: &&CloneRecord| match clone.state {
            CloneState::Making => true,
            CloneState::Ready => Path::new(&clone.repository_dir()).is_dir(),
            CloneState::Removing => false,
        };
        self.all().iter().filter(|clone| clone.is_of(remotes)).find(usable)
    }

    /// Change the record of a clone and write it down. An error leaves it as it was.
    pub fn change(&mut self, id: &str, change: impl FnOnce(&mut CloneRecord)) -> io::Result<()> {
        let Some(at) = self.all().iter().position(|clone| clone.id == id) else { return Ok(()) };
        let mut next = self.registry.clones[at].clone();
        change(&mut next);
        let before = std::mem::replace(&mut self.registry.clones[at], next);
        if self.registry.clones[at] == before {
            return Ok(());
        }
        self.save().inspect_err(|_| self.registry.clones[at] = before)
    }

    pub fn forget(&mut self, id: &str) -> io::Result<()> {
        self.registry.clones.retain(|clone| clone.id != id);
        self.save()
    }

    fn save(&mut self) -> io::Result<()> {
        self.file.save(&self.registry)
    }

    /// Make the folder of a new clone, with an empty one for the repository in it.
    pub fn make(&mut self, new: &NewClone<'_>) -> Result<CloneRecord, String> {
        let NewClone { root, environment, repository, remotes, now } = *new;
        let cannot = |error: io::Error| format!("cannot use {}: {error}", root.display());
        std::fs::create_dir_all(root).map_err(cannot)?;
        let root = root.canonicalize().map_err(cannot)?;
        let id = uuid::Uuid::now_v7().simple().to_string();
        let host = remotes.first().and_then(|key| key.split('/').next()).unwrap_or_default();
        let folder = format!("{}-{}", slug(&format!("{host}/{repository}")), &id[id.len() - 8..]);
        let name = slug(repository.rsplit('/').next().unwrap_or_default());
        let clone = CloneRecord {
            environment: environment.to_owned(),
            repository: repository.to_owned(),
            remotes: remotes.to_vec(),
            folder: root.join(folder),
            name: format!("{name}.git"),
            inode: None,
            state: CloneState::Making,
            created_at: now,
            used_at: now,
            adopted: false,
            problem: None,
            id: id.clone(),
        };
        self.registry.clones.push(clone.clone());
        if let Err(error) = self.save() {
            self.registry.clones.pop();
            return Err(format!("cannot write the list of clones: {error}"));
        }
        let made = make_folder(&clone).and_then(|inode| {
            self.change(&id, |clone| clone.inode = Some(inode))?;
            Ok(CloneRecord { inode: Some(inode), ..clone.clone() })
        });
        made.map_err(|error| {
            if remove(&clone).is_ok() {
                let _ = self.forget(&id);
            }
            format!("cannot make {}: {error}", clone.folder.display())
        })
    }
}

/// `text` as a part of a file name that says what it is of.
fn slug(text: &str) -> String {
    let plain = |c: char| if c.is_ascii_alphanumeric() || "._".contains(c) { c } else { '-' };
    let slug: String = text.chars().map(plain).take(80).collect();
    let slug = slug.trim_matches(['-', '.']);
    if slug.is_empty() { "repository".to_owned() } else { slug.to_lowercase() }
}

fn make_folder(clone: &CloneRecord) -> io::Result<u64> {
    std::fs::create_dir(&clone.folder)?;
    let mut marker = std::fs::File::create_new(clone.folder.join(MARKER))?;
    write!(
        marker,
        "{}\nqcc cloned this repository to review changes of it, and deletes this folder again: \
         see Settings, Reviews. To keep the repository, add its folder to a qcc project.\n",
        clone.id
    )?;
    marker.sync_all()?;
    std::fs::create_dir(clone.folder.join(&clone.name))?;
    Ok(std::fs::symlink_metadata(&clone.folder)?.ino())
}

/// What is in the way of deleting a clone, and whether there is anything of it at all.
fn look(clone: &CloneRecord) -> Result<bool, String> {
    let folder = &clone.folder;
    let shown = folder.display();
    let unreadable = |error: io::Error| format!("cannot look at {shown}: {error}");
    let found = match std::fs::symlink_metadata(folder) {
        Ok(found) => found,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(unreadable(error)),
    };
    if !found.is_dir() || folder.canonicalize().map_err(unreadable)? != *folder {
        return Err(format!("{shown} is a symbolic link or no folder: it is not what qcc made"));
    }
    if clone.inode.is_some_and(|inode| inode != found.ino()) {
        return Err(format!("{shown} is another folder than the one qcc made"));
    }
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(unreadable)? {
        entries.push(entry.map_err(unreadable)?.file_name());
    }
    if let Some(other) = entries.iter().find(|name| *name != MARKER && *name != clone.name.as_str())
    {
        return Err(format!("{shown} has {} in it, which is not qcc's", other.display()));
    }
    if entries.is_empty() && clone.state != CloneState::Ready {
        return Ok(true);
    }
    let marker = folder.join(MARKER);
    let is_file = std::fs::symlink_metadata(&marker).is_ok_and(|found| found.is_file());
    let text =
        if is_file { std::fs::read_to_string(&marker).unwrap_or_default() } else { String::new() };
    if text.lines().next() != Some(clone.id.as_str()) {
        return Err(format!("{shown} does not have the mark qcc left in it"));
    }
    match std::fs::symlink_metadata(folder.join(&clone.name)) {
        Ok(found) if found.is_dir() => Ok(true),
        Ok(_) => Err(format!("{} in {shown} is a symbolic link or no folder", clone.name)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(unreadable(error)),
    }
}

/// Delete the files of a clone whose record says it is being made or removed. The mark
/// goes after the repository, so that when this is cut short, what is left is known for
/// qcc's the next time.
pub(crate) fn remove(clone: &CloneRecord) -> Result<(), NotRemoved> {
    if !look(clone).map_err(NotRemoved::Untouched)? {
        return Ok(());
    }
    let there = |result: io::Result<()>| match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other.map_err(|error| {
            NotRemoved::Partly(format!("cannot delete {}: {error}", clone.folder.display()))
        }),
    };
    // Does not follow symbolic links, wherever in the repository they are.
    there(std::fs::remove_dir_all(clone.folder.join(&clone.name)))?;
    there(std::fs::remove_file(clone.folder.join(MARKER)))?;
    there(std::fs::remove_dir(&clone.folder))
}

/// What `path` takes on the disk. Symbolic links count as themselves.
pub(crate) fn disk_size(path: &Path) -> u64 {
    let Ok(found) = std::fs::symlink_metadata(path) else { return 0 };
    let mut bytes = found.blocks() * 512;
    if found.is_dir() {
        let entries = std::fs::read_dir(path).into_iter().flatten().flatten();
        bytes += entries.map(|entry| disk_size(&entry.path())).sum::<u64>();
    }
    bytes
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    struct Bench {
        tmp: tempfile::TempDir,
        clones: Clones,
    }

    impl Bench {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let clones = Clones::open(tmp.path().join("clones.json"));
            Self { tmp, clones }
        }

        fn root(&self) -> PathBuf {
            self.tmp.path().canonicalize().unwrap().join("reviews")
        }

        /// A clone with something in it, ready and then given up.
        fn removing(&mut self) -> CloneRecord {
            let root = self.root();
            let remotes = ["git.example.com/shop/shop-api".to_owned()];
            let new = NewClone {
                root: &root,
                environment: "worktree",
                repository: "shop/Shop-API",
                remotes: &remotes,
                now: 7,
            };
            let clone = self.clones.make(&new).unwrap();
            let objects = clone.folder.join(&clone.name).join("objects");
            std::fs::create_dir(&objects).unwrap();
            std::fs::write(objects.join("pack"), "x").unwrap();
            self.clones.change(&clone.id, |clone| clone.state = CloneState::Removing).unwrap();
            self.clones.get(&clone.id).unwrap().clone()
        }
    }

    fn untouched(clone: &CloneRecord, why: &str) {
        match remove(clone) {
            Err(NotRemoved::Untouched(reason)) => assert!(reason.contains(why), "{reason}"),
            other => panic!("expected {why:?}: {other:?}"),
        }
    }

    #[test]
    fn a_clone_is_recorded_with_a_folder_of_its_own_and_goes_whole() {
        let mut bench = Bench::new();
        let clone = bench.removing();
        let name = clone.folder.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("git.example.com-shop-shop-api-"), "{name}");
        assert_eq!(clone.name, "shop-api.git");
        let read = Clones::open(bench.tmp.path().join("clones.json"));
        assert_eq!(read.all(), std::slice::from_ref(&clone));
        std::fs::write(bench.root().join("mine.txt"), "x").unwrap();

        assert!(disk_size(&clone.folder) > 0);
        assert_eq!(remove(&clone), Ok(()));
        // Only it: the folder it was in stays, with whatever else is there.
        let left: Vec<_> = std::fs::read_dir(bench.root()).unwrap().flatten().collect();
        assert_eq!(left.len(), 1);
        assert_eq!(remove(&clone), Ok(()), "there is nothing left to do");
    }

    #[test]
    fn a_link_in_the_place_of_a_clone_is_not_followed() {
        let mut bench = Bench::new();
        let clone = bench.removing();
        let elsewhere = bench.tmp.path().join("elsewhere");
        // Even one that leads to the very folder qcc made.
        std::fs::rename(&clone.folder, &elsewhere).unwrap();
        symlink(&elsewhere, &clone.folder).unwrap();
        untouched(&clone, "symbolic link");
        assert!(elsewhere.join(&clone.name).join("objects/pack").exists());
    }

    #[test]
    fn a_link_above_a_clone_is_not_followed() {
        let mut bench = Bench::new();
        let clone = bench.removing();
        let elsewhere = bench.tmp.path().join("elsewhere");
        std::fs::rename(bench.root(), &elsewhere).unwrap();
        symlink(&elsewhere, bench.root()).unwrap();
        untouched(&clone, "symbolic link");
    }

    #[test]
    fn a_link_in_the_place_of_the_repository_is_not_followed() {
        let mut bench = Bench::new();
        let clone = bench.removing();
        let repository = clone.folder.join(&clone.name);
        let mine = bench.tmp.path().join("mine.git");
        std::fs::rename(&repository, &mine).unwrap();
        symlink(&mine, &repository).unwrap();
        untouched(&clone, "symbolic link");
        assert!(mine.join("objects/pack").exists());
    }

    #[test]
    fn links_inside_the_repository_go_without_what_they_lead_to() {
        let mut bench = Bench::new();
        let clone = bench.removing();
        let mine = bench.tmp.path().join("mine");
        std::fs::create_dir(&mine).unwrap();
        std::fs::write(mine.join("file"), "x").unwrap();
        symlink(&mine, clone.folder.join(&clone.name).join("objects/link")).unwrap();
        assert_eq!(remove(&clone), Ok(()));
        assert!(mine.join("file").exists());
    }

    #[test]
    fn another_folder_under_the_same_name_stays() {
        let mut bench = Bench::new();
        let clone = bench.removing();
        std::fs::rename(&clone.folder, bench.tmp.path().join("moved")).unwrap();
        // With the same things in it, as from a copy: only the inode tells.
        std::fs::create_dir_all(clone.folder.join(&clone.name)).unwrap();
        std::fs::write(clone.folder.join(MARKER), &clone.id).unwrap();
        untouched(&clone, "another folder");
    }

    #[test]
    fn a_folder_without_the_mark_or_with_another_stays() {
        let mut bench = Bench::new();
        let clone = bench.removing();
        let marker = clone.folder.join(MARKER);
        std::fs::write(&marker, "another").unwrap();
        untouched(&clone, "the mark");
        std::fs::remove_file(&marker).unwrap();
        untouched(&clone, "the mark");
        let real = bench.tmp.path().join("mark");
        std::fs::write(&real, &clone.id).unwrap();
        symlink(real, &marker).unwrap();
        untouched(&clone, "the mark");
    }

    #[test]
    fn a_file_someone_put_beside_the_repository_keeps_it() {
        let mut bench = Bench::new();
        let clone = bench.removing();
        std::fs::write(clone.folder.join("notes.txt"), "x").unwrap();
        untouched(&clone, "notes.txt");
        assert!(clone.folder.join(&clone.name).join("objects/pack").exists());
    }

    #[test]
    fn a_removal_that_was_cut_short_is_finished() {
        let mut bench = Bench::new();
        // The repository is gone, in part or whole.
        let clone = bench.removing();
        std::fs::remove_file(clone.folder.join(&clone.name).join("objects/pack")).unwrap();
        assert_eq!(remove(&clone), Ok(()));
        let clone = bench.removing();
        std::fs::remove_dir_all(clone.folder.join(&clone.name)).unwrap();
        assert_eq!(remove(&clone), Ok(()));
        // And the mark too.
        let clone = bench.removing();
        std::fs::remove_dir_all(clone.folder.join(&clone.name)).unwrap();
        std::fs::remove_file(clone.folder.join(MARKER)).unwrap();
        assert_eq!(remove(&clone), Ok(()));
        assert!(!clone.folder.exists());
        // A crash between making the folder and marking it.
        let clone = CloneRecord { inode: None, state: CloneState::Making, ..bench.removing() };
        std::fs::remove_file(clone.folder.join(MARKER)).unwrap();
        untouched(&clone, "the mark");
    }

    #[test]
    fn a_repository_that_cannot_be_deleted_is_finished_later() {
        use std::os::unix::fs::PermissionsExt as _;
        let mut bench = Bench::new();
        let clone = bench.removing();
        let objects = clone.folder.join(&clone.name).join("objects");
        std::fs::set_permissions(&objects, std::fs::Permissions::from_mode(0o500)).unwrap();
        // Root may delete it all the same.
        if !matches!(remove(&clone), Ok(())) {
            assert!(clone.folder.join(MARKER).exists());
            std::fs::set_permissions(&objects, std::fs::Permissions::from_mode(0o700)).unwrap();
            assert_eq!(remove(&clone), Ok(()));
        }
    }

    #[test]
    fn a_clone_is_found_by_any_key_unless_it_is_going_or_gone() {
        let mut bench = Bench::new();
        let clone = bench.removing();
        let keys = |key: &str| vec!["other.host/x".to_owned(), key.to_owned()];
        assert_eq!(bench.clones.of(&keys("git.example.com/Shop/shop-api")), None);
        bench.clones.change(&clone.id, |clone| clone.state = CloneState::Ready).unwrap();
        let found = bench.clones.of(&keys("git.example.com/Shop/shop-api"));
        assert_eq!(found.map(|found| &found.id), Some(&clone.id));
        assert_eq!(bench.clones.of(&keys("elsewhere.com/shop/shop-api")), None);
        let inside = clone.folder.join(&clone.name).display().to_string();
        assert!(bench.clones.holding(&inside).is_some());
        assert!(bench.clones.holding(&bench.root().display().to_string()).is_none());

        std::fs::rename(bench.root(), bench.tmp.path().join("unmounted")).unwrap();
        assert_eq!(bench.clones.of(&keys("git.example.com/shop/shop-api")), None);
        assert_eq!(bench.clones.all().len(), 1);
    }

    #[test]
    fn names_say_what_is_in_them_and_stay_plain() {
        assert_eq!(slug("git.example.com/shop/Shop-API"), "git.example.com-shop-shop-api");
        assert_eq!(slug("../../etc"), "etc");
        assert_eq!(slug("--x"), "x");
        assert_eq!(slug(".."), "repository");
        assert_eq!(slug("магазин"), "repository");
    }
}
