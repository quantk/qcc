//! What a folder belongs to, the same for every copy of one repository.
//!
//! Plugins ask through the `project-keys` import, and a session's opening carries
//! the key of its folder. The key is read from git's own files, without running
//! git: it is asked for on the way to every session's start.

use std::path::{Path, PathBuf};

use qcc_domain::{ProjectKey, remote};

/// The key of `dir`, an existing folder. `project_folders` are the folders of the
/// user's qcc projects: outside git, the deepest one around `dir` names the key.
pub(crate) fn of_dir<'a>(
    dir: &Path,
    project_folders: impl IntoIterator<Item = &'a str>,
) -> Result<ProjectKey, String> {
    let dir = dir.canonicalize().map_err(|error| format!("{}: {error}", dir.display()))?;
    if !dir.is_dir() {
        return Err(format!("{} is not a folder", dir.display()));
    }
    if let Some(repository) = Repository::around(&dir) {
        let root = repository.root.display().to_string();
        let key = match repository.remote_key() {
            Some(key) => key,
            None => format!("path:{root}"),
        };
        return Ok(ProjectKey { key, root });
    }
    let folder = project_folders
        .into_iter()
        .filter_map(|folder| Path::new(folder).canonicalize().ok())
        .filter(|folder| dir.starts_with(folder))
        .max_by_key(|folder| folder.components().count())
        .unwrap_or(dir);
    let root = folder.display().to_string();
    Ok(ProjectKey { key: format!("path:{root}"), root })
}

/// The normalised URL of every remote of the repository around `dir`: a clone of one's
/// fork may have the repository itself as another remote. Empty outside git.
pub(crate) fn remote_keys(dir: &Path) -> Vec<String> {
    remote_urls(dir).iter().filter_map(|url| Some(remote::parse(url)?.key())).collect()
}

/// The URLs of the remotes of the repository around `dir`, as its configuration has them.
pub(crate) fn remote_urls(dir: &Path) -> Vec<String> {
    let Some(repository) = dir.canonicalize().ok().and_then(|dir| Repository::around(&dir)) else {
        return Vec::new();
    };
    let config = std::fs::read_to_string(repository.common.join("config")).unwrap_or_default();
    remotes(&config).into_iter().map(|(_, url)| url).collect()
}

/// The main checkout of the repository whose linked worktree `dir`, a canonical path,
/// lies in. None outside one, and for the worktrees of a bare repository and for
/// submodules, which stand for no checkout but themselves.
pub(crate) fn main_checkout_of_worktree(dir: &Path) -> Option<PathBuf> {
    let dot_git = dir.ancestors().map(|dir| dir.join(".git")).find(|path| path.exists())?;
    if dot_git.is_dir() {
        return None;
    }
    let repository = Repository::around(dir)?;
    // The root is above the common folder only for a `.git` of a checkout.
    (repository.root != repository.common).then_some(repository.root)
}

/// A git repository as its files describe it.
struct Repository {
    /// The `.git` folder shared by the main checkout and its worktrees.
    common: PathBuf,
    /// The main checkout's working tree; for a bare repository, `common` itself.
    root: PathBuf,
}

impl Repository {
    /// The repository `dir` lies in: the nearest `.git` up from it, a folder in a
    /// main checkout, a file (`gitdir: …`) in a worktree. Or `dir` itself, a bare one.
    fn around(dir: &Path) -> Option<Self> {
        let is_bare = dir.join("HEAD").is_file()
            && ["objects", "refs"].iter().all(|name| dir.join(name).is_dir());
        if is_bare && dir.file_name().is_some_and(|name| name != ".git") {
            return Some(Self { common: dir.to_path_buf(), root: dir.to_path_buf() });
        }
        let dot_git = dir.ancestors().map(|dir| dir.join(".git")).find(|path| path.exists())?;
        let git_dir = if dot_git.is_dir() {
            dot_git.clone()
        } else {
            let text = std::fs::read_to_string(&dot_git).ok()?;
            let target = text.lines().find_map(|line| line.strip_prefix("gitdir:"))?.trim();
            dot_git.parent()?.join(target)
        };
        let common = match std::fs::read_to_string(git_dir.join("commondir")) {
            Ok(text) => git_dir.join(text.trim()),
            Err(_) => git_dir,
        };
        let common = common.canonicalize().ok()?;
        let root = match common.file_name() {
            Some(name) if name == ".git" => common.parent()?.to_path_buf(),
            _ => common.clone(),
        };
        Some(Self { common, root })
    }

    /// The normalised URL of the remote that names the repository: `origin`, else
    /// the only one, else the first by name. A remote on the local disk names none.
    fn remote_key(&self) -> Option<String> {
        let config = std::fs::read_to_string(self.common.join("config")).ok()?;
        let mut remotes = remotes(&config);
        remotes.sort();
        let (_, url) =
            remotes.iter().find(|(name, _)| name == "origin").or_else(|| remotes.first())?;
        remote::parse(url).map(|remote| remote.key())
    }
}

/// `(name, url)` of each `[remote "name"]` section of a git config that has a URL.
fn remotes(config: &str) -> Vec<(String, String)> {
    let mut remotes = Vec::new();
    let mut section: Option<String> = None;
    for line in config.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            section = line
                .strip_prefix("[remote")
                .and_then(|rest| rest.trim().strip_prefix('"'))
                .and_then(|rest| rest.strip_suffix("\"]"))
                .map(str::to_owned);
            continue;
        }
        let Some(name) = &section else { continue };
        let Some((key, value)) = line.split_once('=') else { continue };
        if key.trim().eq_ignore_ascii_case("url") && !remotes.iter().any(|(n, _)| n == name) {
            let value = value.trim().trim_matches('"');
            remotes.push((name.clone(), value.to_owned()));
        }
    }
    remotes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// A main checkout at `<tmp>/repo` with `config`, and a worktree of it at
    /// `<tmp>/wt` laid out the way `git worktree add` does.
    fn repository(config: &str) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(&root.join("repo/.git/config"), config);
        write(&root.join("repo/.git/HEAD"), "ref: refs/heads/main\n");
        std::fs::create_dir_all(root.join("repo/src")).unwrap();
        let admin = root.join("repo/.git/worktrees/wt");
        write(&admin.join("commondir"), "../..\n");
        write(&admin.join("HEAD"), "ref: refs/heads/task\n");
        write(&root.join("wt/.git"), &format!("gitdir: {}\n", admin.display()));
        std::fs::create_dir_all(root.join("wt/src")).unwrap();
        tmp
    }

    #[test]
    fn a_worktree_and_its_main_checkout_share_the_remote_key() {
        let tmp = repository(
            "[core]\n\tbare = false\n[remote \"upstream\"]\n\turl = https://example.com/x/y\n\
             [remote \"origin\"]\n\turl = git@GitHub.com:Owner/Repo.git\n",
        );
        let main = of_dir(&tmp.path().join("repo/src"), []).unwrap();
        let worktree = of_dir(&tmp.path().join("wt/src"), []).unwrap();
        assert_eq!(main.key, "github.com/owner/repo");
        assert_eq!(worktree, main);
        assert_eq!(
            main.root,
            tmp.path().join("repo").canonicalize().unwrap().display().to_string()
        );
    }

    #[test]
    fn without_a_remote_the_main_checkout_names_the_key() {
        let tmp = repository("[core]\n\tbare = false\n");
        let root = tmp.path().join("repo").canonicalize().unwrap();
        let expected = format!("path:{}", root.display());
        assert_eq!(of_dir(&tmp.path().join("wt"), []).unwrap().key, expected);
        // A link to the checkout is the same repository.
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&root, &link).unwrap();
        assert_eq!(of_dir(&link.join("src"), []).unwrap().key, expected);
    }

    #[test]
    fn outside_git_the_qcc_project_folder_names_the_key() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("notes");
        std::fs::create_dir_all(project.join("a/b")).unwrap();
        let project = project.canonicalize().unwrap();
        let folders = [project.display().to_string()];
        let key = of_dir(&project.join("a/b"), folders.iter().map(String::as_str)).unwrap();
        assert_eq!(key.key, format!("path:{}", project.display()));
        let alone = of_dir(&project.join("a"), []).unwrap();
        assert_eq!(alone.key, format!("path:{}", project.join("a").display()));
        assert!(of_dir(&tmp.path().join("missing"), []).is_err());
    }

    #[test]
    fn remotes_are_read_from_their_sections() {
        let config = "[remote \"a\"]\n\turl = one\n\turl = two\n[branch \"main\"]\n\turl = no\n";
        assert_eq!(remotes(config), [("a".to_owned(), "one".to_owned())]);
    }
}
