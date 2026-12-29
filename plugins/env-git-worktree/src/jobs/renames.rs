//! Files that moved, on repositories of real git.

use std::path::{Path, PathBuf};

use qcc_plugin_sdk::types::{
    ChangeKind, ChangeScope, ChangedFile, EnvironmentChanges, MovedFile, RevisionRange,
};

use super::fetched::tests::{drive, drive_with, execute, sh};
use super::{
    Answer, Changes, Checkpoint, Cmd, Deliver, Diff, Exit, Job, RENAME_LIMIT, Record, Restore,
    changes,
};

/// A checkout with one commit, which the scripts of a test go on from.
struct Repo {
    dir: PathBuf,
    base: String,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `body <name> <lines>`: that many lines, all of them the file's own.
const BODY: &str = r#"
set -euo pipefail
body() { mkdir -p "$(dirname "$1")"; for i in $(seq "$3"); do echo "$2 line $i"; done >"$1"; }
commit() { git add -A; git commit --quiet -m "$1"; }
"#;

impl Repo {
    fn new(name: &str, script: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("qcc-renames-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("app")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut repo = Self { dir, base: String::new() };
        repo.sh("git init --quiet --initial-branch main; git config core.ignoreCase false");
        repo.sh(script);
        repo.sh("commit base");
        repo.base = repo.sh("git rev-parse HEAD").trim().to_owned();
        repo
    }

    fn app(&self) -> PathBuf {
        self.dir.join("app")
    }

    fn sh(&self, script: &str) -> String {
        sh(&self.app(), &format!("{BODY}{script}"))
    }

    fn record(&self) -> Record {
        let app = self.app().to_str().unwrap().to_owned();
        Record {
            toplevel: app.clone(),
            worktree: app.clone(),
            cwd: app,
            branch: "main".into(),
            base: self.base.clone(),
            placed: false,
            named: false,
            reused: false,
            fetched: None,
            similarity: None,
            before: Vec::new(),
        }
    }

    fn listed(&self, renames: bool, scope: ChangeScope) -> EnvironmentChanges {
        let job = Changes::new(self.record(), Vec::new(), scope).renames(renames);
        match drive(Job::Changes(job)).unwrap() {
            Answer::Changes(changes) => changes,
            other => panic!("no changes: {other:?}"),
        }
    }

    fn files(&self) -> Vec<String> {
        told(&self.listed(true, ChangeScope::All).files)
    }

    /// The diff of the files by these paths, as a view asks for them.
    fn diff(&self, scope: ChangeScope, paths: &[&str]) -> String {
        let files = self.listed(true, scope.clone()).files;
        let moved_of =
            |file: ChangedFile| Some(MovedFile { path: file.path, old_path: file.old_path? });
        let moved = files.into_iter().filter(|file| paths.contains(&file.path.as_str()));
        let moved = moved.filter_map(moved_of).collect();
        let paths = paths.iter().map(|path| (*path).to_owned()).collect();
        let job = Diff::new(self.record(), paths, scope).moved(moved);
        self.diff_of(job)
    }

    fn diff_of(&self, job: Diff) -> String {
        match drive(Job::Diff(job)).unwrap() {
            Answer::Diff { diff, truncated: false } => diff,
            other => panic!("no diff: {other:?}"),
        }
    }
}

fn told(files: &[ChangedFile]) -> Vec<String> {
    let one = |file: &ChangedFile| {
        let kind = match file.kind {
            ChangeKind::Added => "A",
            ChangeKind::Modified => "M",
            ChangeKind::Deleted => "D",
            ChangeKind::Untracked => "N",
        };
        let from = file.old_path.as_ref().map(|old| format!("{old} -> ")).unwrap_or_default();
        let count = |count: Option<u32>| count.map_or("-".into(), |count| count.to_string());
        format!("{kind} {from}{} {}/{}", file.path, count(file.additions), count(file.deletions))
    };
    files.iter().map(one).collect()
}

/// The lines added and removed, without the headers.
fn edits(diff: &str) -> Vec<&str> {
    diff.lines()
        .filter(|line| line.starts_with(['+', '-']))
        .filter(|line| !line.starts_with("+++") && !line.starts_with("---"))
        .collect()
}

#[test]
fn a_file_that_moved_is_one_file_with_the_lines_that_changed() {
    let repo = Repo::new(
        "one",
        r#"
body src/edited.rs edited 20; body src/Case.rs case 20; body src/same.rs same 5
body "docs/a b.md" spaces 20; body "docs/имя → \"q\".md" unicode 20
printf 'a\0b' >logo.png; head -c 4000 /dev/urandom >photo.png; body stays.rs stays 5; body gone.rs gone 3
"#,
    );
    repo.sh(r#"
mkdir -p lib
git mv src/edited.rs lib/edited.rs; sed -i 's/line 7$/line seven/' lib/edited.rs
git mv src/Case.rs src/case.rs; echo more >>src/case.rs
git mv src/same.rs lib/same.rs
git mv "docs/a b.md" "docs/c d.md"; sed -i 1d "docs/c d.md"
git mv "docs/имя → \"q\".md" "docs/новое имя.md"; sed -i 's/line 1$/первая/' "docs/новое имя.md"
git mv logo.png lib/logo.png; git mv photo.png lib/photo.png; printf x >>lib/photo.png
echo new >>stays.rs; git rm --quiet gone.rs; body new.rs new 4
"#);
    let expected = [
        "M docs/a b.md -> docs/c d.md 0/1",
        "M docs/имя → \"q\".md -> docs/новое имя.md 1/1",
        "D gone.rs 0/3",
        "M src/edited.rs -> lib/edited.rs 1/1",
        "M logo.png -> lib/logo.png 0/0",
        "M photo.png -> lib/photo.png -/-",
        "M src/same.rs -> lib/same.rs 0/0",
        "N new.rs -/-",
        "M src/Case.rs -> src/case.rs 1/0",
        "M stays.rs 1/0",
    ];
    // In the worktree, then in a commit.
    assert_eq!(repo.files(), expected);
    let check = |scope: &ChangeScope| {
        let diff = |path: &str| repo.diff(scope.clone(), &[path]);
        assert_eq!(
            edits(&diff("lib/edited.rs")),
            ["-edited line 7", "+edited line seven"],
            "{scope:?}"
        );
        assert_eq!(edits(&diff("src/case.rs")), ["+more"], "{scope:?}");
        assert_eq!(edits(&diff("docs/c d.md")), ["-spaces line 1"], "{scope:?}");
        assert_eq!(edits(&diff("docs/новое имя.md")), ["-unicode line 1", "+unicode первая"]);
        let several = repo.diff(scope.clone(), &["stays.rs", "src/case.rs", "lib/edited.rs"]);
        assert_eq!(several.matches("diff --git").count(), 3, "{several}");
        assert_eq!(edits(&several).len(), 4, "{several}");
    };
    check(&ChangeScope::All);
    repo.sh("commit work");
    let committed: Vec<_> = expected.map(|row| row.replace("N new.rs -/-", "A new.rs 4/0")).into();
    assert_eq!(repo.files(), committed);
    let head = repo.sh("git rev-parse HEAD").trim().to_owned();
    check(&ChangeScope::Revisions(RevisionRange { from: None, to: Some(head) }));
}

#[test]
fn a_whole_file_that_moved_is_read_against_what_it_was() {
    let repo = Repo::new("whole", "body a.rs a 200");
    repo.sh("git mv a.rs b.rs; sed -i 's/line 100$/line hundred/' b.rs");
    let moved = MovedFile { path: "b.rs".into(), old_path: "a.rs".into() };
    let job = Diff::new(repo.record(), vec!["b.rs".into()], ChangeScope::All);
    let diff = repo.diff_of(job.moved(vec![moved]).whole_files(true));
    assert!(diff.contains("@@ -1,200 +1,200 @@"), "{diff}");
    assert_eq!(edits(&diff), ["-a line 100", "+a line hundred"]);
}

#[test]
fn two_files_that_changed_places_are_two_edited_files() {
    let repo = Repo::new("swap", "body a.rs a 10; body b.rs b 10");
    repo.sh("git mv a.rs c.rs; git mv b.rs a.rs; git mv c.rs b.rs");
    assert_eq!(repo.files(), ["M a.rs 10/10", "M b.rs 10/10"]);
    assert_eq!(edits(&repo.diff(ChangeScope::All, &["a.rs"])).len(), 20);
}

#[test]
fn a_name_can_be_taken_over_by_another_file() {
    let repo = Repo::new("taken", "body a.rs a 10");
    repo.sh("git mv a.rs b.rs; body a.rs other 10");
    assert_eq!(repo.files(), ["N a.rs -/-", "M a.rs -> b.rs 0/0"]);
    // Git takes a file that is still there for edited, whatever is in it.
    repo.sh("git add -A");
    assert_eq!(repo.files(), ["M a.rs 10/10", "A b.rs 10/0"]);
}

#[test]
fn a_file_that_moved_twice_moved_once_in_the_whole_work() {
    let repo = Repo::new("chain", "body a.rs a 20");
    repo.sh("git mv a.rs b.rs; echo one >>b.rs; commit one");
    let first = repo.sh("git rev-parse HEAD").trim().to_owned();
    repo.sh("git mv b.rs c.rs; echo two >>c.rs; commit two");
    assert_eq!(repo.files(), ["M a.rs -> c.rs 2/0"]);
    let last = ChangeScope::Revisions(RevisionRange { from: Some(first), to: None });
    assert_eq!(told(&repo.listed(true, last.clone()).files), ["M b.rs -> c.rs 1/0"]);
    assert_eq!(edits(&repo.diff(last, &["c.rs"])), ["+two"]);
}

#[test]
fn half_of_a_file_is_enough_unless_the_service_says_otherwise() {
    let repo = Repo::new("alike", "body a.rs a 100");
    repo.sh("git mv a.rs b.rs; sed -i '1,60s/a line/b line/' b.rs");
    assert_eq!(repo.files(), ["D a.rs 0/100", "A b.rs 100/0"]);
    let mut job = Changes::new(repo.record(), Vec::new(), ChangeScope::All).renames(true);
    job.record.similarity = Some(30);
    let Ok(Answer::Changes(changes)) = drive(Job::Changes(job)) else { panic!("no changes") };
    assert_eq!(told(&changes.files), ["M a.rs -> b.rs 60/60"]);
}

#[test]
fn a_file_moved_past_git_is_a_new_one_until_git_is_told() {
    let repo = Repo::new("untold", "body a.rs a 10");
    repo.sh("mv a.rs b.rs");
    assert_eq!(repo.files(), ["D a.rs 0/10", "N b.rs -/-"]);
    repo.sh("git add -A");
    assert_eq!(repo.files(), ["M a.rs -> b.rs 0/0"]);
}

/// Past the limit git still pairs the files that are the same, and those the only ones of
/// their name; the rest are what they were without renames.
#[test]
fn a_change_with_too_many_files_is_shown_without_most_of_its_renames() {
    let limit: usize = RENAME_LIMIT.strip_prefix("-l").unwrap().parse().unwrap();
    let count = limit + 1;
    let script = |then: &str| {
        format!(
            "for i in $(seq {count}); do {then}; done; echo same >src/z.rs; body src/one.rs one 9"
        )
    };
    let repo = Repo::new(
        "limit",
        &format!("mkdir src; {}", script("printf '%s\\n' $i a b c d >src/$i.rs")),
    );
    repo.sh(&format!(
        "mkdir to; git mv src/z.rs to/y.rs; git mv src/one.rs to/one.rs; echo more >>to/one.rs
         for i in $(seq {count}); do printf '%s\\n' $i a b c e >to/n$i.rs; done; rm -r src; git add -A"
    ));
    let files = repo.listed(true, ChangeScope::All).files;
    let moved: Vec<_> = files.iter().filter(|file| file.old_path.is_some()).cloned().collect();
    assert_eq!(told(&moved), ["M src/one.rs -> to/one.rs 1/0", "M src/z.rs -> to/y.rs 0/0"]);
    assert_eq!(files.len(), 2 * count + 2);
}

#[test]
fn a_search_for_renames_that_takes_too_long_is_given_up() {
    let repo = Repo::new("slow", "body a.rs a 10");
    repo.sh("git mv a.rs b.rs");
    let slow = |cmd: &Cmd| {
        if cmd.tag == changes::FILES && cmd.args.iter().any(|arg| arg.starts_with("-M")) {
            return Exit { timed_out: true, ..Exit::default() };
        }
        execute(cmd)
    };
    let job = Changes::new(repo.record(), Vec::new(), ChangeScope::All).renames(true);
    let Ok(Answer::Changes(changes)) = drive_with(Job::Changes(job), slow) else {
        panic!("no changes")
    };
    assert_eq!(told(&changes.files), ["D a.rs 0/10", "A b.rs 10/0"]);
}

#[test]
fn whoever_does_not_ask_for_renames_gets_a_file_gone_and_a_file_new() {
    let repo = Repo::new("plain", "body a.rs a 10");
    // The user's own configuration does not turn them on.
    repo.sh("git config diff.renames copies; git mv a.rs b.rs; echo more >>b.rs");
    let plain = told(&repo.listed(false, ChangeScope::All).files);
    assert_eq!(plain, ["D a.rs 0/10", "A b.rs 11/0"]);
    let patch = repo.diff_of(Diff::new(repo.record(), Vec::new(), ChangeScope::All));
    assert!(!patch.contains("rename"), "{patch}");
    let target = repo.dir.join("target");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(repo.dir.join("patch"), patch).unwrap();
    let apply = "git clone --quiet ../app . ; git apply ../patch; ls; tail -n 1 b.rs";
    assert_eq!(sh(&target, apply), "b.rs\nmore\n");
}

#[test]
fn a_file_that_moved_is_carried_back_and_put_back_as_two() {
    let repo = Repo::new("carried", "body a.rs a 10; body b.rs b 10");
    let worktree = repo.dir.join("worktree");
    repo.sh("git worktree add --quiet -b work ../worktree");
    let save = |dir: &Path| {
        let dir = dir.to_str().unwrap().to_owned();
        match drive(Job::Checkpoint(Checkpoint::new(dir, "thr_1".into()))).unwrap() {
            Answer::Checkpoint(commit) => commit,
            other => panic!("no checkpoint: {other:?}"),
        }
    };
    let before = save(&worktree);
    sh(&worktree, "git mv a.rs c.rs; echo more >>c.rs");
    let after = save(&worktree);

    let restore = |to: &str| {
        let dir = worktree.to_str().unwrap().to_owned();
        match drive(Job::Restore(Restore::new(dir, to.to_owned(), true))).unwrap() {
            Answer::Restored(files) => told(&files),
            other => panic!("not restored: {other:?}"),
        }
    };
    assert_eq!(restore(&before), ["A a.rs 10/0", "D c.rs 0/11"]);
    assert_eq!(sh(&worktree, "ls; wc -l <a.rs"), "a.rs\nb.rs\n10\n");
    assert_eq!(restore(&after), ["D a.rs 0/10", "A c.rs 11/0"]);
    assert_eq!(sh(&worktree, "ls; tail -n 1 c.rs"), "b.rs\nc.rs\nmore\n");

    let record = Record {
        worktree: worktree.to_str().unwrap().into(),
        branch: "work".into(),
        ..repo.record()
    };
    let told = drive(Job::Deliver(Deliver::new(record, "thr_1".into(), false))).unwrap();
    assert!(matches!(&told, Answer::Delivered(text) if text.contains("2 files")), "{told:?}");
    assert_eq!(repo.sh("ls; tail -n 1 c.rs"), "b.rs\nc.rs\nmore\n");
}
