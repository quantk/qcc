//! What of the folders agents say they worked in is worth offering as a project.
//!
//! Agents remember every place they were started in: scratch folders, the home folder,
//! worktrees made for one task and long gone. Only folders that exist and are a place to
//! work are kept, a linked git worktree stands for its repository, and what several
//! agents, or several spellings of a path, say of one folder is one entry.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use qcc_domain::{AgentFolder, Project, ProviderId};
use qcc_protocol::methods::FoundFolder;

use crate::project_key;

/// How long after its last use a folder still counts as recent.
const RECENT_MS: u64 = 30 * 24 * 60 * 60 * 1000;

/// The places of this computer that are no project of the user's.
pub(crate) struct Places {
    home: Option<PathBuf>,
    /// Temporary folders, caches and qcc's own data: nothing in them is offered.
    throwaway: Vec<PathBuf>,
}

impl Places {
    pub(crate) fn new(home: Option<PathBuf>, data_dir: &Path) -> Self {
        let cache = home.as_ref().map(|home| home.join(".cache"));
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
        let temporary =
            ["/tmp", "/var/tmp", "/private/tmp", "/private/var/folders", "/dev/shm", "/run/user"];
        let throwaway = temporary
            .into_iter()
            .map(PathBuf::from)
            .chain([std::env::temp_dir(), data_dir.to_owned()])
            .chain(runtime)
            .chain(cache)
            .filter(|path| path.is_absolute())
            .map(|path| path.canonicalize().unwrap_or(path))
            // A `TMPDIR` of `/` would leave nothing.
            .filter(|path| path.parent().is_some())
            .collect();
        let home = home.map(|home| home.canonicalize().unwrap_or(home));
        Self { home, throwaway }
    }

    /// Whether `dir`, a canonical path, is a place to work in.
    fn is_project(&self, dir: &Path) -> bool {
        if dir.parent().is_none() || self.home.as_deref() == Some(dir) {
            return false;
        }
        !self.throwaway.iter().any(|place| {
            // A home that itself lies in such a place (a test's, a sandbox's) is not one.
            let around_home = self
                .home
                .as_ref()
                .is_some_and(|home| home.starts_with(place) && dir.starts_with(home));
            dir.starts_with(place) && !around_home
        })
    }
}

#[derive(Default)]
struct Entry {
    name: Option<String>,
    providers: Vec<ProviderId>,
    last_used: Option<u64>,
    sessions: Option<u32>,
}

/// The folders to offer, the latest used first, from what each agent told. Reads the disk.
pub(crate) fn folders(
    told: Vec<(ProviderId, Vec<AgentFolder>)>,
    places: &Places,
    projects: &[Project],
    now: u64,
) -> Vec<FoundFolder> {
    let mut entries: BTreeMap<PathBuf, Entry> = BTreeMap::new();
    for (provider, told) in told {
        for folder in told {
            let Some((dir, itself)) = place_of(&folder.path) else { continue };
            if !places.is_project(&dir) {
                continue;
            }
            let entry = entries.entry(dir).or_default();
            if !entry.providers.contains(&provider) {
                entry.providers.push(provider.clone());
            }
            entry.last_used = entry.last_used.max(folder.last_used);
            if let Some(sessions) = folder.sessions {
                entry.sessions = Some(entry.sessions.unwrap_or(0).saturating_add(sessions));
            }
            // The name of a worktree is not the name of its repository.
            if itself && entry.name.is_none() {
                entry.name =
                    folder.name.map(|name| name.trim().to_owned()).filter(|n| !n.is_empty());
            }
        }
    }
    let members: Vec<(PathBuf, &Project)> = projects
        .iter()
        .flat_map(|project| project.folders.iter().map(move |folder| (folder, project)))
        .filter_map(|(folder, project)| Some((Path::new(folder).canonicalize().ok()?, project)))
        .collect();
    let mut found: Vec<FoundFolder> = entries
        .into_iter()
        .filter_map(|(dir, entry)| {
            // A folder within a project's is that project's, unless it is a repository of its own.
            let own_repository = dir.join(".git").exists();
            let project = members
                .iter()
                .find(|(folder, _)| *folder == dir || !own_repository && dir.starts_with(folder))
                .map(|(_, project)| project.id.clone());
            let base = dir.file_name()?.to_str()?.to_owned();
            Some(FoundFolder {
                name: entry.name.unwrap_or(base),
                path: dir.to_str()?.to_owned(),
                providers: entry.providers,
                recent: entry.last_used.is_some_and(|at| now.saturating_sub(at) <= RECENT_MS),
                last_used: entry.last_used,
                sessions: entry.sessions,
                project,
            })
        })
        .collect();
    found.sort_by(|a, b| b.last_used.cmp(&a.last_used).then_with(|| a.path.cmp(&b.path)));
    found
}

/// The folder a path an agent told stands for, canonical, and whether it is the path
/// itself rather than the repository of the worktree it lies in. None when it is gone.
fn place_of(path: &str) -> Option<(PathBuf, bool)> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return None;
    }
    let dir = path.canonicalize().ok().filter(|dir| dir.is_dir())?;
    match project_key::main_checkout_of_worktree(&dir) {
        Some(main) if main.is_dir() => Some((main, false)),
        _ => Some((dir, true)),
    }
}

/// A name for a new project of `folder` that no project has yet: the one wished for, with
/// the folder above or a number where that is taken.
pub(crate) fn free_name(wished: &str, folder: &str, taken: &[String]) -> String {
    let free = |name: &String| !taken.contains(name);
    let above = Path::new(folder).parent().and_then(Path::file_name).and_then(|name| name.to_str());
    std::iter::once(wished.to_owned())
        .chain(above.map(|above| format!("{wished} ({above})")))
        .chain((2..).map(|n| format!("{wished} {n}")))
        .find(free)
        .expect("numbers do not run out")
}

#[cfg(test)]
mod tests {
    use qcc_domain::ProjectId;

    use super::*;

    const DAY: u64 = 24 * 60 * 60 * 1000;

    fn told(path: impl AsRef<Path>, last_used: Option<u64>, sessions: Option<u32>) -> AgentFolder {
        AgentFolder { path: path.as_ref().display().to_string(), name: None, last_used, sessions }
    }

    fn mkdir(path: &Path) -> PathBuf {
        std::fs::create_dir_all(path).unwrap();
        path.canonicalize().unwrap()
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// A repository at `<root>/<name>` with a linked worktree at `<at>`, laid out the way
    /// `git worktree add` does.
    fn worktree(root: &Path, name: &str, at: &Path) -> PathBuf {
        let main = mkdir(&root.join(name));
        let git = main.join(".git/worktrees/w");
        write(&git.join("commondir"), "../..\n");
        write(&at.join(".git"), &format!("gitdir: {}\n", git.display()));
        main
    }

    #[test]
    fn only_folders_to_work_in_are_offered() {
        let tmp = tempfile::tempdir().unwrap();
        let home = mkdir(&tmp.path().join("home"));
        let data = home.join(".local/share/qcc");
        let app = mkdir(&home.join("app"));
        let cache = mkdir(&home.join(".cache/x"));
        let own = mkdir(&data.join("plugin-data/x"));
        let outside = mkdir(&tmp.path().join("elsewhere"));
        write(&home.join("file"), "x");
        let places = Places::new(Some(home.clone()), &data);
        let paths = [
            app.clone(),
            home.clone(),
            PathBuf::from("/"),
            PathBuf::from("/tmp"),
            home.join("gone"),
            home.join("file"),
            PathBuf::from("relative"),
            cache,
            own,
            // In the temporary folder, and not within the home that is there too.
            outside,
        ];
        let told = paths.iter().map(|path| told(path, None, None)).collect();
        let found = folders(vec![(ProviderId::new("a"), told)], &places, &[], 0);
        let paths: Vec<_> = found.iter().map(|folder| folder.path.clone()).collect();
        assert_eq!(paths, [app.display().to_string()]);
    }

    #[test]
    fn worktrees_symlinks_and_repeats_are_one_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let home = mkdir(&tmp.path().join("home"));
        let tasks = home.join("tasks");
        let main = worktree(&home, "app", &tasks.join("one/app"));
        let inside = mkdir(&tasks.join("one/app/src"));
        std::os::unix::fs::symlink(&main, home.join("link")).unwrap();
        let places = Places::new(Some(home.clone()), &home.join("data"));
        let claude = ProviderId::new("claude-code");
        let codex = ProviderId::new("codex");
        let mut named = told(&main, Some(DAY), Some(2));
        named.name = Some("The app".into());
        let mut of_worktree = told(tasks.join("one/app"), Some(3 * DAY), Some(1));
        of_worktree.name = Some("A task".into());
        let found = folders(
            vec![
                (claude.clone(), vec![of_worktree, told(inside, Some(2 * DAY), None), named]),
                (codex.clone(), vec![told(home.join("link"), None, Some(4))]),
            ],
            &places,
            &[],
            3 * DAY + RECENT_MS,
        );
        assert_eq!(
            found,
            [FoundFolder {
                path: main.display().to_string(),
                name: "The app".into(),
                providers: vec![claude, codex],
                last_used: Some(3 * DAY),
                sessions: Some(7),
                recent: true,
                project: None,
            }]
        );
    }

    #[test]
    fn a_submodule_and_a_folder_of_a_checkout_stay_as_they_are() {
        let tmp = tempfile::tempdir().unwrap();
        let home = mkdir(&tmp.path().join("home"));
        let main = mkdir(&home.join("app"));
        mkdir(&main.join(".git/modules/lib"));
        let module = mkdir(&main.join("lib"));
        write(&module.join(".git"), "gitdir: ../.git/modules/lib\n");
        let sub = mkdir(&main.join("docs"));
        let places = Places::new(Some(home.clone()), &home.join("data"));
        let told = vec![told(&module, None, None), told(&sub, None, None)];
        let found = folders(vec![(ProviderId::new("a"), told)], &places, &[], 0);
        let paths: Vec<_> = found.iter().map(|folder| PathBuf::from(&folder.path)).collect();
        assert_eq!(paths, [sub, module]);
    }

    #[test]
    fn folders_of_projects_are_marked_and_the_latest_come_first() {
        let tmp = tempfile::tempdir().unwrap();
        let home = mkdir(&tmp.path().join("home"));
        let work = mkdir(&home.join("work"));
        let inside = mkdir(&work.join("notes"));
        let repository = mkdir(&work.join("repo"));
        mkdir(&repository.join(".git"));
        let other = mkdir(&home.join("other"));
        let project = Project {
            id: ProjectId("prj_work".into()),
            name: "Work".into(),
            folders: vec![work.display().to_string()],
            created_at: 0,
            icon: None,
            color: None,
        };
        let places = Places::new(Some(home.clone()), &home.join("data"));
        let now = 100 * DAY;
        let told = vec![
            told(&inside, Some(now), None),
            told(&repository, Some(now - 31 * DAY), None),
            told(&other, None, None),
        ];
        let found = folders(vec![(ProviderId::new("a"), told)], &places, &[project], now);
        let summary: Vec<_> = found
            .iter()
            .map(|folder| (folder.name.as_str(), folder.recent, folder.project.is_some()))
            .collect();
        assert_eq!(
            summary,
            [("notes", true, true), ("repo", false, false), ("other", false, false)]
        );
    }

    #[test]
    fn a_taken_name_is_told_apart() {
        let taken = vec!["app".to_owned(), "app (work)".to_owned()];
        assert_eq!(free_name("lib", "/work/lib", &taken), "lib");
        assert_eq!(free_name("app", "/own/app", &taken), "app (own)");
        assert_eq!(free_name("app", "/work/app", &taken), "app 2");
    }
}
