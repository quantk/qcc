//! What a change has beyond what it had at an earlier commit, without what the branch it
//! goes into brought meanwhile.
//!
//! The change as it was then is laid on the base it has now, and the files are compared with
//! that: after a rebase, or a merge of the target, the target's own changes are on both
//! sides. Only where the two touched the same lines is there no telling them apart.

use super::{
    Answer, ChangeScope, Changes, Cmd, Diff, Exit, FILES_LIMIT, Job, LOG_FORMAT, MAX_REVISIONS,
    Record, Step, commit_id, git, nul_separated, parse_log,
};

/// Kept apart from the tags of the inner job.
mod tag {
    pub const COMMIT: u32 = 100;
    pub const BASE: u32 = 101;
    pub const LAID: u32 = 102;
    pub const AGAIN: u32 = 103;
    pub const LOG: u32 = 104;
}

/// What is asked of the files once it is known what to compare them with. Its scope is
/// everything since the base, for the base [`Since`] gives it.
pub enum Wanted {
    Changes(Changes),
    Diff(Diff),
}

pub struct Since {
    record: Record,
    commit: String,
    /// The base the change had at that commit.
    base: String,
    wanted: Option<Wanted>,
    inner: Option<Box<Job>>,
    /// The files both sides changed in the same lines.
    mixed: Vec<String>,
    /// What to compare with if the lines both sides changed cannot be settled.
    laid: Option<String>,
    log: Option<Exit>,
    answer: Option<Answer>,
}

impl Since {
    pub fn new(record: Record, commit: &str, wanted: Wanted) -> Result<Self, String> {
        Ok(Self {
            record,
            commit: commit_id(commit)?,
            base: String::new(),
            wanted: Some(wanted),
            inner: None,
            mixed: Vec::new(),
            laid: None,
            log: None,
            answer: None,
        })
    }

    fn git(&self, tag: u32, args: &[&str]) -> Cmd {
        git(tag, &self.record.worktree, args)
    }

    /// Lays the earlier change on the base there is now.
    fn lay(&self, tag: u32, options: &[&str]) -> Step {
        let base = format!("--merge-base={}", self.base);
        let mut args = vec!["merge-tree", "--write-tree", &base, "-z", "--name-only"];
        args.push("--no-messages");
        args.extend(options);
        args.extend([self.record.base.as_str(), self.commit.as_str()]);
        let mut cmd = self.git(tag, &args);
        cmd.limit = FILES_LIMIT;
        Step::Run(vec![cmd])
    }

    fn on_base(&mut self, base: String) -> Step {
        self.base = base;
        if self.base == self.record.base {
            return self.compare(self.commit.clone());
        }
        self.lay(tag::LAID, &[])
    }

    fn compare(&mut self, with: String) -> Step {
        let base = std::mem::replace(&mut self.record.base, with.clone());
        let Some(wanted) = self.wanted.take() else {
            return Step::Finish(Err("the files were compared already".into()));
        };
        let log = matches!(wanted, Wanted::Changes(_)).then(|| {
            let max = format!("--max-count={MAX_REVISIONS}");
            let range = format!("{}...HEAD", self.commit);
            let not = format!("^{base}");
            // A commit that was only moved onto another base is not a new one.
            let args = ["log", "--cherry-pick", "--right-only", "--no-merges", &max, "-z"];
            self.git(tag::LOG, &[&args[..], &[LOG_FORMAT, &range, &not]].concat())
        });
        let mut inner = Box::new(match wanted {
            Wanted::Changes(changes) => Job::Changes(changes.against(with)),
            Wanted::Diff(diff) => Job::Diff(diff.against(with)),
        });
        let step = inner.start();
        self.inner = Some(inner);
        match (step, log) {
            (Step::Run(mut run), Some(log)) => {
                run.push(log);
                Step::Run(run)
            }
            (step, _) => step,
        }
    }

    /// The list and the commits come from commands that run side by side.
    fn both(&mut self) -> Step {
        let (Some(Answer::Changes(_)), Some(log)) = (&self.answer, &self.log) else {
            return Step::Wait;
        };
        let revisions = if log.ok() { parse_log(&log.stdout) } else { Vec::new() };
        let Some(Answer::Changes(mut changes)) = self.answer.take() else { return Step::Wait };
        changes.revisions = revisions;
        let known = |path: &String| {
            changes
                .files
                .iter()
                .any(|file| &file.path == path || file.old_path.as_ref() == Some(path))
        };
        changes.mixed = std::mem::take(&mut self.mixed).into_iter().filter(known).collect();
        Step::Finish(Ok(Answer::Changes(changes)))
    }

    pub(super) fn start(&mut self) -> Step {
        let commit = format!("{}^{{commit}}", self.commit);
        Step::Run(vec![self.git(tag::COMMIT, &["rev-parse", "--verify", "--quiet", &commit])])
    }

    pub(super) fn on_exit(&mut self, tag: u32, exit: Exit) -> Step {
        match tag {
            tag::COMMIT => {
                if !exit.ok() {
                    let commit = super::short(&self.commit);
                    return Step::Finish(Err(format!("commit {commit} is no longer here")));
                }
                exit.text().trim().clone_into(&mut self.commit);
                if let Some(base) = self.record.base_at(&self.commit) {
                    return self.on_base(base);
                }
                let args = ["merge-base", &self.commit, &self.record.base];
                Step::Run(vec![self.git(tag::BASE, &args)])
            }
            tag::BASE if exit.ok() => self.on_base(exit.text().trim().to_owned()),
            tag::BASE => Step::Finish(Err(format!(
                "commit {} has nothing in common with the change as it is now",
                super::short(&self.commit)
            ))),
            tag::LAID => {
                let mut told = nul_separated(&exit.stdout).into_iter();
                let tree = told.next().filter(|_| !exit.truncated);
                match (exit.code, tree) {
                    (Some(0), Some(tree)) => self.compare(tree),
                    (Some(1), Some(tree)) => {
                        self.mixed = told.collect();
                        self.mixed.dedup();
                        self.laid = Some(tree);
                        // Instead of conflict markers, which nobody wrote.
                        self.lay(tag::AGAIN, &["-X", "theirs"])
                    }
                    _ => Step::Finish(Err(format!(
                        "cannot lay the change as it was at {} on the base it has now (git 2.40 \
                         or newer is needed): {}",
                        super::short(&self.commit),
                        exit.reason()
                    ))),
                }
            }
            tag::AGAIN => {
                let settled = nul_separated(&exit.stdout).into_iter().next();
                let settled = settled.filter(|_| matches!(exit.code, Some(0 | 1)));
                match settled.or_else(|| self.laid.take()) {
                    Some(tree) => self.compare(tree),
                    None => Step::Finish(Err(exit.reason())),
                }
            }
            tag::LOG => {
                self.log = Some(exit);
                self.both()
            }
            _ => {
                let Some(inner) = &mut self.inner else { return Step::Wait };
                match inner.on_exit(tag, exit) {
                    Step::Finish(Ok(answer @ Answer::Changes(_))) => {
                        self.answer = Some(answer);
                        self.both()
                    }
                    step => step,
                }
            }
        }
    }
}

/// Whichever of the two jobs tells the scope, with [`Since`] around it where it takes one.
pub fn scoped(record: Record, scope: &ChangeScope, wanted: Wanted) -> Result<Job, String> {
    if let ChangeScope::Since(commit) = scope {
        return Ok(Job::Since(Box::new(Since::new(record, commit, wanted)?)));
    }
    Ok(match wanted {
        Wanted::Changes(changes) => Job::Changes(changes),
        Wanted::Diff(diff) => Job::Diff(diff),
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use qcc_plugin_sdk::types::EnvironmentChanges;

    use super::super::fetched::tests::{drive, sh};
    use super::*;

    /// A repository with a target branch and a change of it, which the scripts go on from.
    struct Repo {
        dir: PathBuf,
        /// Of the change as it was reviewed.
        before: (String, String),
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const PRELUDE: &str = r#"
set -euo pipefail
commit() { git add -A; git commit --quiet -m "$1"; }
edit() { sed -i "s/^$2 $3\$/$2 $3 $4/" "$1"; }
"#;

    /// `app.txt` and `lib.txt` are changed by the author, `lib.txt` and `other.txt` by others.
    const SETUP: &str = r#"
git init --quiet --initial-branch main
for name in app lib other; do seq -f "$name %g" 40 >$name.txt; done
commit start
git checkout --quiet -b change
edit app.txt app 5 reviewed; edit lib.txt lib 5 reviewed; echo helper >helper.txt
commit reviewed
"#;

    /// What others did to the target meanwhile, far from the author's lines.
    const TARGET: &str = r#"
git checkout --quiet main
edit lib.txt lib 35 others; edit other.txt other 5 others; echo theirs >theirs.txt
commit others
git checkout --quiet change
"#;

    const AUTHOR: &str = "edit app.txt app 30 fixed; edit lib.txt lib 15 fixed; commit 'Fix it'";

    impl Repo {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("qcc-since-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let mut repo = Self { dir: dir.canonicalize().unwrap(), before: Default::default() };
            repo.sh(SETUP);
            repo.before = repo.ends();
            repo
        }

        fn sh(&self, script: &str) -> String {
            sh(&self.dir, &format!("{PRELUDE}{script}"))
        }

        /// The commit the change is at and where it parts from the target.
        fn ends(&self) -> (String, String) {
            let out = self.sh("git rev-parse change; git merge-base change main");
            let (head, base) = out.trim().split_once('\n').unwrap();
            (head.to_owned(), base.to_owned())
        }

        fn record(&self) -> Record {
            let (head, base) = self.ends();
            let dir = self.dir.to_str().unwrap().to_owned();
            Record {
                toplevel: dir.clone(),
                worktree: dir.clone(),
                cwd: dir,
                branch: String::new(),
                base,
                placed: false,
                named: false,
                reused: false,
                fetched: Some(head),
                similarity: None,
                before: vec![self.before.clone()],
            }
        }

        fn ask(&self, record: &Record, commit: &str) -> Result<EnvironmentChanges, String> {
            let scope = ChangeScope::Since(commit.to_owned());
            let changes = Changes::new(record.clone(), Vec::new(), scope.clone()).renames(true);
            let job = scoped(record.clone(), &scope, Wanted::Changes(changes))?;
            match drive(job)? {
                Answer::Changes(changes) => Ok(changes),
                other => panic!("no changes: {other:?}"),
            }
        }

        fn new_since(&self) -> EnvironmentChanges {
            self.ask(&self.record(), &self.before.0).unwrap()
        }

        /// The lines added and removed since, in all files or in those told as moved.
        fn edits(&self, changes: &EnvironmentChanges) -> Vec<String> {
            let scope = ChangeScope::Since(self.before.0.clone());
            let paths = changes.files.iter().map(|file| file.path.clone()).collect();
            let moved = changes.files.iter().filter_map(|file| {
                let old_path = file.old_path.clone()?;
                Some(qcc_plugin_sdk::types::MovedFile { path: file.path.clone(), old_path })
            });
            let diff = Diff::new(self.record(), paths, scope.clone()).moved(moved.collect());
            let job = scoped(self.record(), &scope, Wanted::Diff(diff)).unwrap();
            let Answer::Diff { diff, truncated: false } = drive(job).unwrap() else {
                panic!("no diff")
            };
            let edit = |line: &&str| {
                line.starts_with(['+', '-']) && !line.starts_with("+++") && !line.starts_with("---")
            };
            diff.lines().filter(edit).map(str::to_owned).collect()
        }

        /// Only what [`AUTHOR`] did is new.
        fn tells_the_fix(&self) {
            let changes = self.new_since();
            let files: Vec<_> = changes.files.iter().map(|file| file.path.as_str()).collect();
            assert_eq!(files, ["app.txt", "lib.txt"]);
            assert_eq!(changes.mixed, [""; 0]);
            let commits: Vec<_> = changes.revisions.iter().map(|one| one.title.as_str()).collect();
            assert_eq!(commits, ["Fix it"]);
            assert_eq!(changes.revisions[0].author.as_deref(), Some("Test"));
            assert_eq!(
                self.edits(&changes),
                ["-app 30", "+app 30 fixed", "-lib 15", "+lib 15 fixed"]
            );
        }
    }

    #[test]
    fn an_ordinary_commit_is_what_is_new() {
        let repo = Repo::new("commit");
        assert!(repo.new_since().files.is_empty(), "nothing happened yet");
        repo.sh(AUTHOR);
        repo.tells_the_fix();
    }

    #[test]
    fn a_rebase_does_not_bring_the_changes_of_others() {
        let repo = Repo::new("rebase");
        repo.sh(TARGET);
        repo.sh("git rebase --quiet main");
        let changes = repo.new_since();
        assert!(changes.files.is_empty() && changes.revisions.is_empty(), "{changes:?}");
        repo.sh(AUTHOR);
        repo.tells_the_fix();
        // As a review that was opened before the bases were written down.
        let record = Record { before: Vec::new(), ..repo.record() };
        assert_eq!(repo.ask(&record, &repo.before.0).unwrap(), repo.new_since());
    }

    #[test]
    fn a_merge_of_the_target_does_not_bring_the_changes_of_others() {
        let repo = Repo::new("merge");
        repo.sh(TARGET);
        repo.sh(&format!("{AUTHOR}; git merge --quiet --no-edit main"));
        repo.tells_the_fix();
    }

    #[test]
    fn commits_written_anew_are_told_by_what_they_change() {
        let repo = Repo::new("force");
        repo.sh(TARGET);
        repo.sh(&format!(
            "git reset --quiet --hard main; edit app.txt app 5 reviewed; \
             edit lib.txt lib 5 reviewed; {AUTHOR}"
        ));
        let changes = repo.new_since();
        // The helper is no longer part of the change.
        assert_eq!(
            repo.edits(&changes),
            ["-app 30", "+app 30 fixed", "-helper", "-lib 15", "+lib 15 fixed"]
        );
    }

    #[test]
    fn a_file_renamed_since_is_one_file() {
        let repo = Repo::new("rename");
        repo.sh(TARGET);
        repo.sh("git rebase --quiet main; git mv lib.txt moved.txt; edit moved.txt lib 15 fixed; \
             commit rename");
        let changes = repo.new_since();
        let files: Vec<_> = changes
            .files
            .iter()
            .map(|file| (file.old_path.as_deref(), file.path.as_str()))
            .collect();
        assert_eq!(files, [(Some("lib.txt"), "moved.txt")]);
        assert_eq!(repo.edits(&changes), ["-lib 15", "+lib 15 fixed"]);
    }

    #[test]
    fn lines_both_sides_changed_are_told_as_mixed() {
        let repo = Repo::new("conflict");
        repo.sh(
            "git checkout --quiet main; edit app.txt app 5 others; edit other.txt other 5 others; \
             commit others; git checkout --quiet change
             git rebase --quiet main >/dev/null 2>&1 || true
             git checkout --quiet main -- app.txt; edit app.txt 'app 5' others 'and reviewed'
             git add app.txt; GIT_EDITOR=true git rebase --continue >/dev/null 2>&1",
        );
        repo.sh(AUTHOR);
        let changes = repo.new_since();
        let files: Vec<_> = changes.files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(files, ["app.txt", "lib.txt"]);
        assert_eq!(changes.mixed, ["app.txt"]);
        let edits = repo.edits(&changes);
        assert!(edits.contains(&"-app 5 reviewed".to_owned()), "{edits:?}");
        assert!(!edits.iter().any(|line| line.contains("<<<<")), "{edits:?}");
        assert!(edits.contains(&"+lib 15 fixed".to_owned()), "{edits:?}");
    }

    #[test]
    fn a_commit_that_is_gone_or_is_none_is_refused() {
        let repo = Repo::new("gone");
        let gone = "0123456789012345678901234567890123456789";
        let error = repo.ask(&repo.record(), gone).unwrap_err();
        assert_eq!(error, "commit 012345678901 is no longer here");
        assert!(repo.ask(&repo.record(), "--output=x").is_err());
    }
}
