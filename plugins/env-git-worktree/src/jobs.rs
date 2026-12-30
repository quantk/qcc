//! Jobs as state machines over finished commands. Nothing here touches the host: a
//! job says which commands to run and is told how each one ended.

mod clone;
mod fetched;
mod new_files;
#[cfg(test)]
mod renames;
mod since;

use std::collections::{HashMap, HashSet};

use qcc_plugin_sdk::types::{
    ChangeKind, ChangeScope, ChangedFile, EnvironmentChanges, MovedFile, Revision, RevisionRange,
};
use serde_json::{Value, json};

pub use clone::{CheckClone, Clone};
pub use fetched::{Fetched, Update, matching_remote};
pub use since::{Since, Wanted, scoped};

/// A setup or teardown script may install dependencies; give it time.
pub const SCRIPT_TIMEOUT_MS: u64 = 15 * 60 * 1000;
const GIT_TIMEOUT_MS: u64 = 2 * 60 * 1000;
const OUTPUT_LIMIT: usize = 1024 * 1024;
pub const DIFF_LIMIT: usize = 2 * 1024 * 1024;
const MAX_UNTRACKED_DIFFS: usize = 100;

pub const SETUP_SCRIPT: &str = ".qcc-env-setup.sh";
pub const TEARDOWN_SCRIPT: &str = ".qcc-env-teardown.sh";
pub const INCLUDE_FILE: &str = ".worktreeinclude";

/// Copies the untracked files `.worktreeinclude` names from the source (`$1`) into
/// the worktree (`$2`). Never replaces a file the worktree has, never follows a symlink.
const INCLUDE_SCRIPT: &str = r#"
src=$1; dst=$2
[ -f "$dst/.worktreeinclude" ] || exit 0
git -C "$src" ls-files -z --others --ignored --exclude-from="$dst/.worktreeinclude" |
while IFS= read -r -d "" file; do
  [ -L "$src/$file" ] && continue
  { [ -e "$dst/$file" ] || [ -L "$dst/$file" ]; } && continue
  mkdir -p "$(dirname "$dst/$file")" && cp -p "$src/$file" "$dst/$file" ||
    echo "cannot copy $file" >&2
done
"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cmd {
    pub tag: u32,
    pub program: &'static str,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
    /// Stdout beyond this is dropped and the command is stopped.
    pub limit: usize,
    pub timeout_ms: u64,
    /// Commands that change one repository's worktree list run one at a time: git
    /// does not guard that list, and a `worktree add` can read the record another one
    /// is still writing.
    pub lock: Option<String>,
    /// The project's own script, or a repository of any size: what may take much memory
    /// runs as a workload.
    pub workload: bool,
    /// It ends by itself, with all it started, once its standard input is closed; killing
    /// it would leave some of that running.
    pub stoppable: bool,
}

/// `git -C` takes a bare repository only when told to by a user who has
/// `safe.bareRepository=explicit`. For commands on a repository worktrees are made from.
const BARE_ALLOWED: [(&str, &str); 3] = [
    ("GIT_CONFIG_COUNT", "1"),
    ("GIT_CONFIG_KEY_0", "safe.bareRepository"),
    ("GIT_CONFIG_VALUE_0", "all"),
];

fn allow_bare(mut cmd: Cmd) -> Cmd {
    cmd.env.extend(BARE_ALLOWED.map(|(name, value)| (name.to_owned(), value.to_owned())));
    cmd
}

fn git(tag: u32, dir: &str, args: &[&str]) -> Cmd {
    let mut all = vec!["-C".to_owned(), dir.to_owned()];
    all.extend(args.iter().map(|arg| (*arg).to_owned()));
    Cmd {
        tag,
        program: "git",
        args: all,
        cwd: None,
        limit: OUTPUT_LIMIT,
        timeout_ms: GIT_TIMEOUT_MS,
        // The jobs read git's messages; a translated one would not match.
        env: vec![("LC_ALL".to_owned(), "C".to_owned())],
        lock: None,
        workload: false,
        stoppable: false,
    }
}

fn git_worktree(tag: u32, dir: &str, args: &[&str]) -> Cmd {
    allow_bare(Cmd { lock: Some(dir.to_owned()), ..git(tag, dir, args) })
}

/// Run `script` from the root of `dir` if the checkout has it.
fn script(tag: u32, dir: &str, script: &str, env: Vec<(String, String)>) -> Cmd {
    Cmd {
        tag,
        program: "bash",
        args: vec![
            "-c".into(),
            r#"[ -f "$1" ] || exit 0; exec bash "$1""#.into(),
            "qcc".into(),
            script.to_owned(),
        ],
        cwd: Some(dir.to_owned()),
        env,
        limit: OUTPUT_LIMIT,
        timeout_ms: SCRIPT_TIMEOUT_MS,
        lock: None,
        workload: true,
        stoppable: false,
    }
}

fn rmdir(tag: u32, dir: &str) -> Cmd {
    Cmd {
        tag,
        program: "rmdir",
        args: vec![dir.to_owned()],
        cwd: None,
        env: Vec::new(),
        limit: OUTPUT_LIMIT,
        timeout_ms: GIT_TIMEOUT_MS,
        lock: None,
        workload: false,
        stoppable: false,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exit {
    /// Absent when a signal ended it or it could not be started.
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub truncated: bool,
    pub timed_out: bool,
}

impl Exit {
    fn ok(&self) -> bool {
        self.code == Some(0)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    fn reason(&self) -> String {
        if self.timed_out {
            return "timed out".into();
        }
        if self.truncated {
            return "produced too much output and was stopped".into();
        }
        let stderr = self.stderr.trim();
        match (stderr.is_empty(), self.code) {
            (false, _) => stderr.to_owned(),
            (true, Some(code)) => format!("exit code {code}"),
            (true, None) => "killed by a signal".into(),
        }
    }
}

/// A failed `git status` saying the worktree's directory is gone or git no longer
/// knows it.
fn worktree_gone(exit: &Exit) -> bool {
    exit.code == Some(128)
        && !exit.truncated
        && ["cannot change to", "not a git repository"]
            .iter()
            .any(|message| exit.stderr.contains(message))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Root of the checkout the worktree was made from.
    pub toplevel: String,
    pub worktree: String,
    /// The thread's working directory: the worktree, or the subdirectory of it that
    /// mirrors where in the checkout the thread was started.
    pub cwd: String,
    pub branch: String,
    /// The commit the changes of the thread are counted from: where the branch
    /// started, or where a branch that was there already stood.
    pub base: String,
    /// The user chose the directory; it is not under the plugin's root.
    pub placed: bool,
    pub named: bool,
    /// The branch was there before the worktree and was continued, not made.
    pub reused: bool,
    /// The commit of someone else's change, got from the remote and checked out on no
    /// branch (`branch` is empty). Such a worktree is for reading.
    pub fetched: Option<String>,
    /// `EnvironmentFetch::rename_similarity` of that change.
    pub similarity: Option<u32>,
    /// The commits such a worktree was at before, each with the base it had.
    pub before: Vec<(String, String)>,
}

impl Record {
    /// The base of a commit the worktree was at, as far as that was written down.
    fn base_at(&self, commit: &str) -> Option<String> {
        if self.fetched.as_deref() == Some(commit) {
            return Some(self.base.clone());
        }
        self.before.iter().rev().find(|(at, _)| at == commit).map(|(_, base)| base.clone())
    }

    pub fn parent(&self) -> &str {
        self.worktree.rsplit_once('/').map_or("", |(parent, _)| parent)
    }

    pub fn to_json(&self) -> Vec<u8> {
        let mut value = json!({
            "toplevel": self.toplevel,
            "worktree": self.worktree,
            "cwd": self.cwd,
            "branch": self.branch,
            "base": self.base,
        });
        // Written only when set, so older records and new unplaced ones look alike.
        for (name, set) in [("placed", self.placed), ("named", self.named), ("reused", self.reused)]
        {
            if set {
                value[name] = Value::Bool(true);
            }
        }
        if let Some(commit) = &self.fetched {
            value["fetched"] = Value::String(commit.clone());
        }
        if let Some(similarity) = self.similarity {
            value["similarity"] = Value::from(similarity);
        }
        if !self.before.is_empty() {
            value["before"] = json!(self.before);
        }
        value.to_string().into_bytes()
    }

    pub fn from_json(bytes: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(bytes).ok()?;
        let field = |name: &str| Some(value.get(name)?.as_str()?.to_owned());
        // Absent from records written before these flags existed.
        let flag = |name: &str| value.get(name).and_then(Value::as_bool).unwrap_or(false);
        Some(Self {
            toplevel: field("toplevel")?,
            worktree: field("worktree")?,
            cwd: field("cwd")?,
            branch: field("branch")?,
            base: field("base")?,
            placed: flag("placed"),
            named: flag("named"),
            reused: flag("reused"),
            fetched: field("fetched"),
            similarity: value
                .get("similarity")
                .and_then(Value::as_u64)
                .and_then(|percent| percent.try_into().ok()),
            before: value
                .get("before")
                .and_then(|before| serde_json::from_value(before.clone()).ok())
                .unwrap_or_default(),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Ready {
        record: Record,
        /// The folder holding the worktree's directory was made along with it.
        made_parent: bool,
    },
    Removed {
        /// The folder that held the worktree's directory is gone too.
        parent_gone: bool,
    },
    Changes(EnvironmentChanges),
    Diff {
        diff: String,
        truncated: bool,
    },
    Delivered(String),
    Checkpoint(String),
    Restored(Vec<ChangedFile>),
    Done,
    Updated {
        record: Record,
        /// The files asked about whose changes are as they were.
        unchanged: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Run(Vec<Cmd>),
    /// Other commands of the job are still running.
    Wait,
    Finish(Result<Answer, String>),
}

pub enum Job {
    Prepare(Prepare),
    Fetched(Fetched),
    Remove(Remove),
    Changes(Changes),
    Diff(Diff),
    Since(Box<Since>),
    Deliver(Deliver),
    Inspect(Inspect),
    Checkpoint(Checkpoint),
    Restore(Restore),
    Update(Update),
    Clone(Clone),
    CheckClone(CheckClone),
}

impl Job {
    pub fn start(&mut self) -> Step {
        match self {
            Self::Prepare(job) => job.start(),
            Self::Fetched(job) => job.start(),
            Self::Remove(job) => job.start(),
            Self::Changes(job) => job.start(),
            Self::Diff(job) => job.start(),
            Self::Since(job) => job.start(),
            Self::Deliver(job) => job.start(),
            Self::Inspect(job) => job.start(),
            Self::Checkpoint(job) => job.start(),
            Self::Restore(job) => job.start(),
            Self::Update(job) => job.start(),
            Self::Clone(job) => job.start(),
            Self::CheckClone(job) => job.start(),
        }
    }

    pub fn on_exit(&mut self, tag: u32, exit: Exit) -> Step {
        match self {
            Self::Prepare(job) => job.on_exit(tag, exit),
            Self::Fetched(job) => job.on_exit(tag, exit),
            Self::Remove(job) => job.on_exit(tag, exit),
            Self::Changes(job) => job.on_exit(tag, exit),
            Self::Diff(job) => job.on_exit(tag, exit),
            Self::Since(job) => job.on_exit(tag, exit),
            Self::Deliver(job) => job.on_exit(tag, exit),
            Self::Inspect(job) => job.on_exit(tag, exit),
            Self::Checkpoint(job) => job.on_exit(tag, exit),
            Self::Restore(job) => job.on_exit(tag, exit),
            Self::Update(job) => job.on_exit(tag, exit),
            Self::Clone(job) => job.on_exit(exit),
            Self::CheckClone(job) => job.on_exit(&exit),
        }
    }
}

fn join(dir: &str, name: &str) -> String {
    format!("{}/{name}", dir.trim_end_matches('/'))
}

mod prepare {
    pub const TOPLEVEL: u32 = 0;
    pub const BASE: u32 = 1;
    pub const ADD: u32 = 2;
    pub const INCLUDE: u32 = 3;
    pub const SETUP: u32 = 4;
    pub const UNDO_WORKTREE: u32 = 5;
    pub const UNDO_BRANCH: u32 = 6;
    pub const STASH: u32 = 7;
    pub const POP: u32 = 8;
    pub const RESTORE: u32 = 9;
    pub const PROBE: u32 = 10;
    pub const UNDO_PARENT: u32 = 11;
    pub const CHECKPOINT: u32 = 12;
}

/// Looks at the place the user asked the worktree to have before anything is
/// changed, and refuses whatever could damage or hide work that is not the
/// thread's. `$1` source checkout, `$2` the directory asked for (or empty), `$3` the
/// branch asked for (or empty), `$4` 1 when an existing branch may be continued,
/// `$5` the base commit, `$6` 1 when the user named the base.
///
/// Prints `parent=made|kept` (whether the folder holding the directory has to be
/// made), `branch=new|local|remote`, for a remote branch `upstream=<remote>/<name>`,
/// and for an existing one `base=<commit>`: where the changes of the thread are
/// counted from. A refusal exits with 3 and says why.
const PROBE_SCRIPT: &str = r#"
set -euo pipefail
src=$1; dir=$2; branch=$3; reuse=$4; base=$5; based=$6
fail() { echo "$1" >&2; exit 3; }
if [ -n "$dir" ]; then
  if [ -L "$dir" ]; then fail "$dir is a symbolic link; name the directory itself"; fi
  if [ -e "$dir" ]; then
    [ -d "$dir" ] || fail "$dir exists and is not a directory"
    if [ -e "$dir/.git" ]; then
      fail "$dir is a git checkout already; archive the thread that works there or name another directory"
    fi
    [ -z "$(ls -A "$dir")" ] || fail "$dir exists and is not empty"
  fi
  parent=$(dirname "$dir")
  if [ -d "$parent" ]; then echo "parent=kept"; else echo "parent=made"; fi
  up=$parent
  while [ ! -d "$up" ]; do up=$(dirname "$up"); done
  if [ "$(git -C "$up" rev-parse --is-inside-git-dir 2>/dev/null || true)" = true ]; then
    fail "$dir is inside the git directory of a repository"
  fi
  if outer=$(git -C "$up" rev-parse --show-toplevel 2>/dev/null) && [ -n "$outer" ]; then
    # Spelled the way git spells the checkout, so that a symlink on the way does
    # not make the directory look like it is outside.
    phys=$(cd "$up" && pwd -P); rest=${dir#"$up"}
    code=0
    # The trailing slash says it is a directory, which git cannot see of one that
    # is not there yet; a pattern like `tasks/` matches nothing else.
    git -C "$outer" check-ignore -q -- "${phys%/}/${rest#/}/" || code=$?
    case $code in
      0) ;;
      1) fail "$dir is inside the git checkout $outer, which does not ignore it: the worktree would show up there as untracked files. Ignore it there (.gitignore or .git/info/exclude) or name another directory" ;;
      *) fail "cannot tell whether the git checkout $outer ignores $dir" ;;
    esac
  fi
fi
if [ -n "$branch" ]; then
  case $branch in
    -*) fail "$branch is not a valid branch name" ;;
    qcc/*) fail "branch names under qcc/ are for the worktrees qcc names itself; pick another name" ;;
  esac
  git check-ref-format "refs/heads/$branch" || fail "$branch is not a valid branch name"
  tip=$(git -C "$src" rev-parse --verify --quiet "refs/heads/$branch^{commit}" || true)
  if [ -n "$tip" ]; then
    [ "$reuse" = 1 ] || fail "branch $branch exists already in $src; ask to reuse it (--reuse-branch) to continue on it, or pick another name"
    where=$(git -C "$src" worktree list --porcelain |
      awk -v want="branch refs/heads/$branch" '/^worktree /{dir=substr($0,10)} $0==want{print dir}')
    [ -z "$where" ] || fail "branch $branch is checked out in $where; two directories cannot work on one branch"
    echo "branch=local"
  else
    found=""; count=0; upstream=""
    for remote in $(git -C "$src" remote); do
      if there=$(git -C "$src" rev-parse --verify --quiet "refs/remotes/$remote/$branch^{commit}"); then
        found="$found $remote"; count=$((count + 1)); tip=$there; upstream="$remote/$branch"
      fi
    done
    case $count in
      0) echo "branch=new"; exit 0 ;;
      1) [ "$reuse" = 1 ] || fail "branch $branch exists already on the remote$found of $src (as last fetched); ask to reuse it (--reuse-branch) to continue on it, or pick another name"
         echo "branch=remote"; echo "upstream=$upstream" ;;
      *) fail "branch $branch exists on several remotes of $src ($found ); make the local branch yourself, then ask to reuse it" ;;
    esac
  fi
  if [ "$based" = 1 ]; then
    start=$(git -C "$src" merge-base "$base" "$tip") ||
      fail "branch $branch and the base asked for have no commit in common"
  else
    start=$tip
  fi
  echo "base=$start"
fi
"#;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Start {
    New,
    Local,
    /// A new local branch that follows this remote one.
    Remote(String),
}

/// `git worktree add`, then the `.worktreeinclude` files, then the setup script; a
/// failed setup takes the worktree down again.
///
/// Carried uncommitted work is stashed in the source before the worktree is made and
/// popped in it after setup; on any failure it is popped back in the source.
///
/// With a user-chosen place or branch ([`Prepare::placed`]), [`PROBE_SCRIPT`] checks
/// both first, and a branch that was there before is never deleted on failure.
pub struct Prepare {
    thread: String,
    source: String,
    root: String,
    base: Option<String>,
    dir: Option<String>,
    reuse: bool,
    start: Start,
    made_parent: bool,
    /// Where in the checkout the thread was started, with a trailing slash; empty at
    /// the root.
    prefix: String,
    record: Record,
    failure: Option<String>,
    carry: bool,
    /// Something was stashed in the source and is not back anywhere yet.
    stashed: bool,
    /// The checkpoint whose files the worktree starts with.
    checkpoint: Option<String>,
}

impl Prepare {
    pub fn carrying(mut self, carry: bool) -> Self {
        self.carry = carry;
        self
    }

    /// Start the worktree from the commit `checkpoint` was saved on, with its
    /// files on top as uncommitted changes.
    pub fn restoring(mut self, checkpoint: Option<String>) -> Self {
        self.checkpoint = checkpoint;
        self
    }

    /// Make the worktree in `dir` instead of under the root, and call its branch
    /// `branch` instead of `qcc/<thread>`; with `reuse`, continue on that branch if
    /// it exists.
    pub fn placed(mut self, dir: Option<String>, branch: Option<String>, reuse: bool) -> Self {
        self.record.placed = dir.is_some();
        self.dir = dir;
        if let Some(branch) = branch {
            self.record.branch = branch;
            self.record.named = true;
        }
        self.reuse = reuse;
        self
    }

    fn undo(&mut self, reason: String) -> Step {
        self.failure = Some(reason);
        Step::Run(vec![git_worktree(
            prepare::UNDO_WORKTREE,
            &self.record.toplevel,
            &["worktree", "remove", "--force", &self.record.worktree],
        )])
    }

    fn undo_rest(&mut self) -> Step {
        if std::mem::take(&mut self.made_parent) {
            // Only an empty folder goes: another thread may have moved in meanwhile.
            return Step::Run(vec![rmdir(prepare::UNDO_PARENT, self.record.parent())]);
        }
        if self.stashed {
            return Step::Run(vec![git(
                prepare::RESTORE,
                &self.record.toplevel,
                &["stash", "pop", "--index"],
            )]);
        }
        self.fail()
    }

    fn fail(&mut self) -> Step {
        Step::Finish(Err(self.failure.take().unwrap_or_else(|| "setup failed".into())))
    }

    fn ready(&self) -> Step {
        Step::Finish(Ok(Answer::Ready {
            record: self.record.clone(),
            made_parent: self.made_parent,
        }))
    }

    pub fn new(thread: String, source: String, root: String, base: Option<String>) -> Self {
        let record = Record {
            toplevel: String::new(),
            worktree: String::new(),
            cwd: String::new(),
            branch: format!("qcc/{thread}"),
            base: String::new(),
            placed: false,
            named: false,
            reused: false,
            fetched: None,
            similarity: None,
            before: Vec::new(),
        };
        Self {
            thread,
            source,
            root,
            base,
            dir: None,
            reuse: false,
            start: Start::New,
            made_parent: false,
            prefix: String::new(),
            record,
            failure: None,
            carry: false,
            stashed: false,
            checkpoint: None,
        }
    }

    fn start(&mut self) -> Step {
        Step::Run(vec![git(
            prepare::TOPLEVEL,
            &self.source,
            &["rev-parse", "--show-toplevel", "--show-prefix"],
        )])
    }

    fn proceed(&mut self) -> Step {
        if self.carry {
            let message = format!("qcc: thread {} moves into a worktree", self.thread);
            return Step::Run(vec![git(
                prepare::STASH,
                &self.record.toplevel,
                &["stash", "push", "--include-untracked", "-m", &message],
            )]);
        }
        Step::Run(vec![self.add()])
    }

    fn on_exit(&mut self, tag: u32, exit: Exit) -> Step {
        use prepare::*;
        let record = &mut self.record;
        match tag {
            TOPLEVEL => {
                let text = exit.text();
                let mut lines = text.lines();
                let toplevel = lines.next().unwrap_or("").to_owned();
                if !exit.ok() || toplevel.is_empty() {
                    return Step::Finish(Err(if exit.code == Some(128) {
                        format!("{} is not inside a git repository", self.source)
                    } else {
                        format!("git rev-parse in {}: {}", self.source, exit.reason())
                    }));
                }
                self.prefix = lines.next().unwrap_or("").to_owned();
                let name = toplevel.trim_end_matches('/').rsplit('/').next().unwrap_or("repo");
                record.worktree = match &self.dir {
                    Some(dir) => dir.clone(),
                    None => join(&join(&self.root, &self.thread), name),
                };
                record.cwd = match self.prefix.trim_end_matches('/') {
                    "" => record.worktree.clone(),
                    prefix => join(&record.worktree, prefix),
                };
                record.toplevel = toplevel;
                let commit = match &self.checkpoint {
                    Some(checkpoint) => format!("{checkpoint}^1^{{commit}}"),
                    None => format!("{}^{{commit}}", self.base.as_deref().unwrap_or("HEAD")),
                };
                Step::Run(vec![git(
                    BASE,
                    &record.toplevel,
                    &["rev-parse", "--verify", "--quiet", "--end-of-options", &commit],
                )])
            }
            BASE => {
                let commit = exit.text().trim().to_owned();
                // With `--quiet` a missing commit is a bare exit code 1; anything else
                // is git failing.
                if exit.timed_out || !matches!(exit.code, Some(0 | 1)) {
                    return Step::Finish(Err(format!("git rev-parse: {}", exit.reason())));
                }
                if !exit.ok() || commit.is_empty() {
                    return Step::Finish(Err(match (&self.checkpoint, &self.base) {
                        (Some(checkpoint), _) => format!(
                            "checkpoint {} is no longer in {}",
                            short(checkpoint),
                            record.toplevel
                        ),
                        (None, Some(base)) => {
                            format!("{base:?} does not name a commit in {}", record.toplevel)
                        }
                        (None, None) => format!(
                            "{} has no commits yet; a worktree needs one to start from",
                            record.toplevel
                        ),
                    }));
                }
                record.base = commit;
                if !record.placed && !record.named {
                    return self.proceed();
                }
                let flag = |on: bool| if on { "1" } else { "0" }.to_owned();
                Step::Run(vec![Cmd {
                    tag: PROBE,
                    program: "bash",
                    args: vec![
                        "-c".into(),
                        PROBE_SCRIPT.into(),
                        "qcc".into(),
                        record.toplevel.clone(),
                        self.dir.clone().unwrap_or_default(),
                        if record.named { record.branch.clone() } else { String::new() },
                        flag(self.reuse),
                        record.base.clone(),
                        flag(self.base.is_some()),
                    ],
                    cwd: None,
                    env: vec![("LC_ALL".to_owned(), "C".to_owned())],
                    limit: OUTPUT_LIMIT,
                    timeout_ms: GIT_TIMEOUT_MS,
                    lock: None,
                    workload: false,
                    stoppable: false,
                }])
            }
            PROBE => {
                if !exit.ok() {
                    // Exit code 3 is the script's own refusal.
                    return Step::Finish(Err(if exit.code == Some(3) && !exit.timed_out {
                        exit.reason()
                    } else {
                        format!(
                            "cannot check where the worktree was asked to be: {}",
                            exit.reason()
                        )
                    }));
                }
                let text = exit.text();
                let said = |key: &str| {
                    text.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
                };
                self.made_parent = said("parent") == Some("made");
                self.start = match (said("branch"), said("upstream")) {
                    (Some("local"), _) => Start::Local,
                    (Some("remote"), Some(upstream)) => Start::Remote(upstream.to_owned()),
                    _ => Start::New,
                };
                if self.start != Start::New {
                    let Some(base) = said("base").filter(|base| !base.is_empty()) else {
                        return Step::Finish(Err(format!(
                            "cannot tell where branch {} stands",
                            record.branch
                        )));
                    };
                    record.base = base.to_owned();
                    record.reused = true;
                }
                self.proceed()
            }
            STASH => {
                if !exit.ok() {
                    return Step::Finish(Err(format!(
                        "cannot set the uncommitted changes aside: {}",
                        exit.reason()
                    )));
                }
                self.stashed = !exit.text().contains("No local changes to save");
                Step::Run(vec![self.add()])
            }
            ADD => {
                if !exit.ok() {
                    let reason = format!("git worktree add: {}", exit.reason());
                    if self.stashed {
                        self.failure = Some(reason);
                        return Step::Run(vec![git(
                            RESTORE,
                            &self.record.toplevel,
                            &["stash", "pop", "--index"],
                        )]);
                    }
                    return Step::Finish(Err(reason));
                }
                if let Some(checkpoint) = &self.checkpoint {
                    return Step::Run(vec![Cmd {
                        tag: CHECKPOINT,
                        program: "bash",
                        args: vec![
                            "-c".into(),
                            RESTORE_SCRIPT.into(),
                            "qcc".into(),
                            record.worktree.clone(),
                            record.base.clone(),
                            checkpoint.clone(),
                        ],
                        cwd: None,
                        env: vec![("LC_ALL".to_owned(), "C".to_owned())],
                        limit: OUTPUT_LIMIT,
                        timeout_ms: GIT_TIMEOUT_MS,
                        lock: None,
                        workload: false,
                        stoppable: false,
                    }]);
                }
                Step::Run(vec![self.include()])
            }
            CHECKPOINT => {
                if !exit.ok() {
                    return self.undo(format!(
                        "cannot restore the files of checkpoint {}: {}",
                        self.checkpoint.as_deref().map(short).unwrap_or_default(),
                        exit.reason()
                    ));
                }
                Step::Run(vec![self.include()])
            }
            INCLUDE => {
                // A file that could not be copied is not a reason to give up.
                let env = vec![
                    ("QCC_SOURCE_DIR".to_owned(), record.toplevel.clone()),
                    ("QCC_THREAD_ID".to_owned(), self.thread.clone()),
                ];
                Step::Run(vec![script(SETUP, &record.worktree, SETUP_SCRIPT, env)])
            }
            SETUP => {
                if !exit.ok() {
                    return self.undo(format!("{SETUP_SCRIPT}: {}", exit.reason()));
                }
                if self.stashed {
                    return Step::Run(vec![git(
                        POP,
                        &record.worktree,
                        &["stash", "pop", "--index"],
                    )]);
                }
                self.ready()
            }
            POP => {
                if !exit.ok() {
                    return self.undo(format!(
                        "cannot bring the uncommitted changes into the worktree: {}",
                        exit.reason()
                    ));
                }
                self.stashed = false;
                self.ready()
            }
            // A branch that existed before the worktree is not ours to delete.
            UNDO_WORKTREE if record.reused => self.undo_rest(),
            UNDO_WORKTREE => Step::Run(vec![git(
                UNDO_BRANCH,
                &record.toplevel,
                &["branch", "-D", &record.branch],
            )]),
            UNDO_BRANCH | UNDO_PARENT => self.undo_rest(),
            RESTORE if !exit.ok() => {
                let reason = self.failure.take().unwrap_or_default();
                Step::Finish(Err(format!(
                    "{reason}; the uncommitted changes could not be put back either ({}) \
                     and are kept in `git stash` of {}",
                    exit.reason(),
                    record.toplevel
                )))
            }
            _ => self.fail(),
        }
    }

    fn include(&self) -> Cmd {
        Cmd {
            tag: prepare::INCLUDE,
            program: "bash",
            args: vec![
                "-c".into(),
                INCLUDE_SCRIPT.into(),
                "qcc".into(),
                self.record.toplevel.clone(),
                self.record.worktree.clone(),
            ],
            cwd: None,
            env: Vec::new(),
            limit: OUTPUT_LIMIT,
            timeout_ms: SCRIPT_TIMEOUT_MS,
            lock: None,
            workload: false,
            stoppable: false,
        }
    }

    fn add(&self) -> Cmd {
        let record = &self.record;
        let args: Vec<&str> = match &self.start {
            // `--no-track` whatever `branch.autoSetupMerge` says: the branch is the
            // thread's own, not a follower of its base.
            Start::New => vec![
                "worktree",
                "add",
                "--no-track",
                "-b",
                &record.branch,
                &record.worktree,
                &record.base,
            ],
            Start::Local => vec!["worktree", "add", &record.worktree, &record.branch],
            Start::Remote(upstream) => {
                vec!["worktree", "add", "--track", "-b", &record.branch, &record.worktree, upstream]
            }
        };
        git_worktree(prepare::ADD, &record.toplevel, &args)
    }
}

mod remove {
    pub const STATUS: u32 = 0;
    pub const TEARDOWN: u32 = 1;
    pub const WORKTREE: u32 = 2;
    pub const BRANCH: u32 = 3;
    pub const RMDIR: u32 = 4;
    pub const TIP: u32 = 5;
    pub const FETCHED_TIP: u32 = 6;
    pub const REFS: u32 = 7;
}

/// The teardown script, `git worktree remove`, and the branch if nothing on it would
/// be lost. Uncommitted work stops it unless forced.
///
/// A branch the user named may be pushed or about to be: it goes only when this
/// plugin made it and nothing was committed on it.
///
/// A fetched change has no branch to keep commits made on it: they stop the removal too
/// unless forced. Its teardown script is its author's and is not run.
pub struct Remove {
    thread: String,
    record: Record,
    force: bool,
    tidy_parent: bool,
}

impl Remove {
    pub fn new(thread: String, record: Record, force: bool) -> Self {
        let tidy_parent = !record.placed;
        Self { thread, record, force, tidy_parent }
    }

    /// For a directory the user chose, its emptied parent goes only if this plugin
    /// made it; the parent under the plugin's root always goes.
    pub fn tidying_parent(mut self, tidy: bool) -> Self {
        self.tidy_parent = tidy || !self.record.placed;
        self
    }

    fn teardown(&self) -> Step {
        if self.record.fetched.is_some() {
            return self.remove_worktree();
        }
        Step::Run(vec![script(
            remove::TEARDOWN,
            &self.record.worktree,
            TEARDOWN_SCRIPT,
            vec![("QCC_SOURCE_DIR".to_owned(), self.record.toplevel.clone())],
        )])
    }

    fn remove_worktree(&self) -> Step {
        let Record { toplevel, worktree, .. } = &self.record;
        let args = ["worktree", "remove", "--force", worktree];
        Step::Run(vec![git_worktree(remove::WORKTREE, toplevel, &args)])
    }

    fn start(&mut self) -> Step {
        if self.force {
            return self.teardown();
        }
        // Said outright, or `status.showUntrackedFiles=no` would hide files from it.
        let args = ["status", "--porcelain", "--untracked-files=normal"];
        Step::Run(vec![git(remove::STATUS, &self.record.worktree, &args)])
    }

    /// `-d`, not `-D`: git keeps a branch with commits that are nowhere else.
    fn delete_branch(&self) -> Step {
        let record = &self.record;
        Step::Run(vec![git(remove::BRANCH, &record.toplevel, &["branch", "-d", &record.branch])])
    }

    fn tidy(&self) -> Step {
        if !self.tidy_parent {
            return Step::Finish(Ok(Answer::Removed { parent_gone: false }));
        }
        Step::Run(vec![rmdir(remove::RMDIR, self.record.parent())])
    }

    fn on_exit(&mut self, tag: u32, exit: Exit) -> Step {
        use remove::*;
        let record = &self.record;
        match tag {
            STATUS => {
                // Only a worktree that is really gone lets a failed status through:
                // a timeout or too much output says nothing about uncommitted work,
                // and the next step is `--force`.
                if !exit.ok() {
                    if worktree_gone(&exit) {
                        return self.teardown();
                    }
                    return Step::Finish(Err(format!(
                        "cannot check {} for uncommitted changes: {}",
                        record.worktree,
                        exit.reason()
                    )));
                }
                let dirty = exit.text().lines().filter(|line| !line.is_empty()).count();
                if dirty > 0 {
                    return Step::Finish(Err(format!(
                        "{} has {dirty} uncommitted change{}; commit them or force the removal",
                        record.worktree,
                        if dirty == 1 { "" } else { "s" }
                    )));
                }
                if record.fetched.is_some() {
                    let args = ["rev-parse", "--verify", "HEAD"];
                    return Step::Run(vec![git(FETCHED_TIP, &record.worktree, &args)]);
                }
                self.teardown()
            }
            FETCHED_TIP if !exit.ok() || Some(exit.text().trim()) != record.fetched.as_deref() => {
                Step::Finish(Err(format!(
                    "{} is not at the commit it was opened at; keep what was committed there on a \
                     branch, or force the removal",
                    record.worktree
                )))
            }
            FETCHED_TIP => self.teardown(),
            // A failing teardown never keeps the worktree alive.
            TEARDOWN => self.remove_worktree(),
            WORKTREE => {
                if !exit.ok() && !exit.stderr.contains("is not a working tree") {
                    return Step::Finish(Err(format!("git worktree remove: {}", exit.reason())));
                }
                if record.fetched.is_some() {
                    return Step::Run(vec![fetched::drop_refs(
                        REFS,
                        &record.toplevel,
                        &self.thread,
                    )]);
                }
                if !record.named {
                    return self.delete_branch();
                }
                if record.reused {
                    return self.tidy();
                }
                let commit = format!("refs/heads/{}^{{commit}}", record.branch);
                Step::Run(vec![git(
                    TIP,
                    &record.toplevel,
                    &["rev-parse", "--verify", "--quiet", &commit],
                )])
            }
            // Still where it started: nothing on it to lose.
            TIP if exit.ok() && exit.text().trim() == record.base => self.delete_branch(),
            TIP | BRANCH | REFS => self.tidy(),
            _ => Step::Finish(Ok(Answer::Removed {
                parent_gone: exit.ok() || exit.stderr.contains("No such file or directory"),
            })),
        }
    }
}

/// Changes or diff of a checkout that is not one of our worktrees: uncommitted work
/// against HEAD, measured from the top of the checkout so paths read as a worktree's.
pub struct Inspect {
    cwd: String,
    diff: bool,
    paths: Vec<String>,
    scope: ChangeScope,
    renames: bool,
    moved: Vec<MovedFile>,
    full: bool,
    inner: Option<Box<Job>>,
}

/// Kept apart from the tags of the inner job.
const TOPLEVEL_OF: u32 = u32::MAX;

impl Inspect {
    pub fn new(cwd: String, diff: bool, paths: Vec<String>, scope: ChangeScope) -> Self {
        let moved = Vec::new();
        Self { cwd, diff, paths, scope, renames: false, moved, full: false, inner: None }
    }

    #[must_use]
    pub fn renames(mut self, renames: bool) -> Self {
        self.renames = renames;
        self
    }

    #[must_use]
    pub fn moved(mut self, moved: Vec<MovedFile>) -> Self {
        self.moved = moved;
        self
    }

    #[must_use]
    pub fn whole_files(mut self, full: bool) -> Self {
        self.full = full;
        self
    }

    fn start(&mut self) -> Step {
        Step::Run(vec![git(TOPLEVEL_OF, &self.cwd, &["rev-parse", "--show-toplevel"])])
    }

    fn on_exit(&mut self, tag: u32, exit: Exit) -> Step {
        if let Some(inner) = &mut self.inner {
            return inner.on_exit(tag, exit);
        }
        if !exit.ok() {
            return Step::Finish(Err(format!(
                "{} is not in a git checkout: {}",
                self.cwd,
                exit.reason()
            )));
        }
        let toplevel = exit.text().trim().to_owned();
        let record = Record {
            toplevel: toplevel.clone(),
            worktree: toplevel,
            cwd: self.cwd.clone(),
            branch: String::new(),
            base: "HEAD".to_owned(),
            placed: false,
            named: false,
            reused: false,
            fetched: None,
            similarity: None,
            before: Vec::new(),
        };
        let paths = std::mem::take(&mut self.paths);
        let scope = std::mem::replace(&mut self.scope, ChangeScope::All);
        let mut inner = Box::new(if self.diff {
            let moved = std::mem::take(&mut self.moved);
            Job::Diff(Diff::new(record, paths, scope).moved(moved).whole_files(self.full))
        } else {
            Job::Changes(Changes::new(record, paths, scope).renames(self.renames))
        });
        let step = inner.start();
        self.inner = Some(inner);
        step
    }
}

const NO_RENAMES: &str = "--no-renames";

/// What git takes by default.
const SIMILARITY: u32 = 50;

/// Every file that is gone may be compared with every new one: the time goes up with the
/// product of the two. With more than this of both, git's default, only those are paired
/// that read the same or alone have their name. Given to git, so that the user's
/// `diff.renameLimit` does not make one change read in two ways.
const RENAME_LIMIT: &str = "-l1000";

/// Within the limit very large files still take minutes. Then they are told without renames.
const RENAMES_TIMEOUT_MS: u64 = 20 * 1000;

/// How git is asked for renames; `None` for none.
fn renames_arg(similarity: Option<u32>) -> String {
    similarity.map_or_else(|| NO_RENAMES.to_owned(), |percent| format!("-M{}%", percent.min(100)))
}

fn untracked(tag: u32, worktree: &str, paths: &[String]) -> Cmd {
    only(git(tag, worktree, &["ls-files", "-z", "--others", "--exclude-standard"]), paths)
}

/// Paths are taken literally, not as patterns: a file may well be named `*.rs`.
fn only(mut cmd: Cmd, paths: &[String]) -> Cmd {
    if !paths.is_empty() {
        cmd.args.push("--".to_owned());
        cmd.args.extend(paths.iter().cloned());
        cmd.env.push(("GIT_LITERAL_PATHSPECS".to_owned(), "1".to_owned()));
    }
    cmd
}

fn nul_separated(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect()
}

/// `git diff --raw --numstat -z`: a record of each file, then the counts of each.
pub fn parse_changes(bytes: &[u8]) -> Vec<ChangedFile> {
    let mut parts = nul_separated(bytes).into_iter().peekable();
    let mut files: Vec<ChangedFile> = Vec::new();
    let mut same = HashSet::new();
    while let Some(record) = parts.next_if(|part| part.starts_with(':')) {
        let status = record.rsplit(' ').next().unwrap_or_default();
        let old_path = if status.starts_with('R') { parts.next() } else { None };
        let Some(path) = parts.next() else { break };
        if status == "R100" {
            same.insert(path.clone());
        }
        let kind = match status {
            "A" => ChangeKind::Added,
            "D" => ChangeKind::Deleted,
            _ => ChangeKind::Modified,
        };
        files.push(ChangedFile { path, old_path, kind, additions: None, deletions: None });
    }
    let mut counts = HashMap::new();
    while let Some(entry) = parts.next() {
        let mut fields = entry.splitn(3, '\t');
        let (Some(additions), Some(deletions), Some(path)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        // A file that moved has both of its paths after this.
        let path = if path.is_empty() { parts.nth(1).unwrap_or_default() } else { path.to_owned() };
        // Binary files have dashes for counts.
        counts.insert(path, (additions.parse().ok(), deletions.parse().ok()));
    }
    for file in &mut files {
        (file.additions, file.deletions) = match counts.get(&file.path).copied() {
            Some((None, None)) if same.contains(&file.path) => (Some(0), Some(0)),
            counted => counted.unwrap_or_default(),
        };
    }
    files
}

/// `git diff --raw -z --diff-filter=R`: where each file is that moved, and where it was.
pub fn parse_moved(bytes: &[u8]) -> Vec<MovedFile> {
    let moved = |file: ChangedFile| Some(MovedFile { path: file.path, old_path: file.old_path? });
    parse_changes(bytes).into_iter().filter_map(moved).collect()
}

/// Without `to` the scope ends at the working tree, whose new files then count too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ends {
    from: String,
    to: Option<String>,
}

impl Ends {
    pub fn of(scope: &ChangeScope, base: &str) -> Result<Self, String> {
        Ok(match scope {
            ChangeScope::All => Self { from: base.to_owned(), to: None },
            ChangeScope::Unsaved => Self { from: "HEAD".to_owned(), to: None },
            ChangeScope::Revisions(RevisionRange { from, to }) => Self {
                from: match from {
                    Some(id) => commit_id(id)?,
                    None => base.to_owned(),
                },
                to: to.as_deref().map(commit_id).transpose()?,
            },
            // Of a directory that was made from no fetched change nothing else is known.
            ChangeScope::Since(commit) => Self { from: commit_id(commit)?, to: None },
        })
    }

    fn args(&self) -> Vec<&str> {
        let mut args = vec![self.from.as_str()];
        args.extend(self.to.as_deref());
        args
    }

    /// Untracked files belong to the working tree only, never to a range of commits.
    fn untracked(&self) -> bool {
        self.to.is_none()
    }
}

fn listed_nothing() -> Exit {
    Exit { code: Some(0), ..Exit::default() }
}

/// Only a commit hash: anything else could pass for an option once it reaches git.
fn commit_id(id: &str) -> Result<String, String> {
    if (4..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(id.to_owned())
    } else {
        Err(format!("{id:?} does not name a commit"))
    }
}

pub fn parse_log(bytes: &[u8]) -> Vec<Revision> {
    nul_separated(bytes)
        .into_iter()
        .filter_map(|entry| {
            let mut fields = entry.splitn(4, '\x1f');
            let id = fields.next()?.trim().to_owned();
            let time = fields.next()?.parse::<u64>().ok().map(|seconds| seconds * 1000);
            let author = fields.next().filter(|name| !name.is_empty()).map(str::to_owned);
            let title = fields.next().unwrap_or_default().to_owned();
            (!id.is_empty()).then_some(Revision { id, title, time, author })
        })
        .collect()
}

mod changes {
    pub const FILES: u32 = 0;
    pub const UNTRACKED: u32 = 1;
    pub const BRANCH: u32 = 2;
    pub const LOG: u32 = 3;
    pub const COUNT: usize = 4;
}

/// A record and the counts of each file are some 100 bytes and its paths.
const FILES_LIMIT: usize = 4 * OUTPUT_LIMIT;

const MAX_REVISIONS: usize = 300;

/// What [`parse_log`] reads.
const LOG_FORMAT: &str = "--format=%H%x1f%ct%x1f%an%x1f%s";

pub struct Changes {
    record: Record,
    paths: Vec<String>,
    scope: ChangeScope,
    renames: bool,
    exits: Vec<Option<Exit>>,
}

impl Changes {
    pub fn new(record: Record, paths: Vec<String>, scope: ChangeScope) -> Self {
        Self { record, paths, scope, renames: false, exits: vec![None; changes::COUNT] }
    }

    #[must_use]
    pub fn renames(mut self, renames: bool) -> Self {
        self.renames = renames;
        self
    }

    /// Everything there is beyond `base`, whatever the scope was.
    fn against(mut self, base: String) -> Self {
        (self.record.base, self.scope) = (base, ChangeScope::All);
        self
    }

    fn files(&self, ends: &Ends) -> Cmd {
        let similarity = self.renames.then(|| self.record.similarity.unwrap_or(SIMILARITY));
        let renames = renames_arg(similarity);
        let mut args = vec!["diff", &renames, RENAME_LIMIT, "--raw", "--numstat", "-z"];
        args.extend(ends.args());
        let mut cmd = only(git(changes::FILES, &self.record.worktree, &args), &self.paths);
        cmd.limit = FILES_LIMIT;
        if self.renames {
            cmd.timeout_ms = RENAMES_TIMEOUT_MS;
        }
        cmd
    }

    fn start(&mut self) -> Step {
        use changes::*;
        let ends = match Ends::of(&self.scope, &self.record.base) {
            Ok(ends) => ends,
            Err(error) => return Step::Finish(Err(error)),
        };
        let (worktree, base, paths) = (&self.record.worktree, &self.record.base, &self.paths);
        let log_range = format!("{base}..HEAD");
        let max = format!("--max-count={MAX_REVISIONS}");
        // A merge of another branch is one commit here, not every commit it brought.
        let log = ["log", "--first-parent", &max, "-z", LOG_FORMAT, &log_range];
        let mut run = vec![self.files(&ends)];
        if ends.untracked() {
            run.push(untracked(UNTRACKED, worktree, paths));
        } else {
            self.exits[UNTRACKED as usize] = Some(listed_nothing());
        }
        run.push(git(BRANCH, worktree, &["rev-parse", "--abbrev-ref", "HEAD"]));
        run.push(git(LOG, worktree, &log));
        Step::Run(run)
    }

    fn on_exit(&mut self, tag: u32, exit: Exit) -> Step {
        use changes::*;
        if tag == FILES && exit.timed_out && self.renames {
            self.renames = false;
            return match Ends::of(&self.scope, &self.record.base) {
                Ok(ends) => Step::Run(vec![self.files(&ends)]),
                Err(error) => Step::Finish(Err(error)),
            };
        }
        if let Some(slot) = self.exits.get_mut(tag as usize) {
            *slot = Some(exit);
        }
        if self.exits.iter().any(Option::is_none) {
            return Step::Wait;
        }
        let exits: Vec<Exit> = self.exits.drain(..).flatten().collect();
        // The branch and the log are decoration; only the rest may fail the job.
        if let Some(failed) = exits[..BRANCH as usize].iter().find(|exit| !exit.ok()) {
            return Step::Finish(Err(format!("git: {}", failed.reason())));
        }
        let mut files = parse_changes(&exits[FILES as usize].stdout);
        files.extend(nul_separated(&exits[UNTRACKED as usize].stdout).into_iter().map(|path| {
            ChangedFile {
                path,
                old_path: None,
                kind: ChangeKind::Untracked,
                additions: None,
                deletions: None,
            }
        }));
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let branch = exits[BRANCH as usize].text().trim().to_owned();
        let revisions = if exits[LOG as usize].ok() {
            parse_log(&exits[LOG as usize].stdout)
        } else {
            Vec::new()
        };
        Step::Finish(Ok(Answer::Changes(EnvironmentChanges {
            branch: (exits[BRANCH as usize].ok() && branch != "HEAD" && !branch.is_empty())
                .then_some(branch),
            base: Some(self.record.base.clone()),
            files,
            revisions,
            mixed: Vec::new(),
        })))
    }
}

/// Applies everything since the base (commits, uncommitted and new files) to the
/// source as uncommitted changes, all or nothing. New files are added to a copy of
/// the worktree's index so its own is left alone; the copy keeps the index's
/// time, see [`CHECKPOINT_SCRIPT`]. `$1` worktree, `$2` base, `$3` source; the last
/// output line is the number of files changed.
const APPLY_SCRIPT: &str = r#"
set -euo pipefail
wt=$1; base=$2; src=$3
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cp -p "$(git -C "$wt" rev-parse --path-format=absolute --git-path index)" "$tmp/index"
GIT_INDEX_FILE="$tmp/index" git -C "$wt" add -A
GIT_INDEX_FILE="$tmp/index" git -C "$wt" diff --cached --binary --no-color --no-ext-diff --no-renames "$base" >"$tmp/patch"
if [ ! -s "$tmp/patch" ]; then echo 0; exit 0; fi
if ! git -C "$src" apply --check "$tmp/patch" 2>"$tmp/err"; then
  echo "the changes do not apply to $src as it is now: $(tail -n 3 "$tmp/err" | tr '
' ' ')" >&2
  exit 3
fi
git -C "$src" apply "$tmp/patch"
git -C "$src" apply --numstat "$tmp/patch" | wc -l
"#;

/// The files of a checkpoint, put into a fresh worktree of the commit it was saved
/// on as uncommitted changes: new files untracked, the index untouched. `$1`
/// worktree, `$2` that commit, `$3` the checkpoint.
const RESTORE_SCRIPT: &str = r#"
set -euo pipefail
wt=$1; base=$2; checkpoint=$3
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
git -C "$wt" diff --binary --no-color --no-ext-diff --no-renames "$base" "$checkpoint" >"$tmp/patch"
if [ -s "$tmp/patch" ]; then git -C "$wt" apply "$tmp/patch"; fi
"#;

/// Saves every file of the checkout `$1` that git does not ignore, as it is now,
/// as a commit on top of `HEAD`, kept by the ref `refs/qcc/checkpoints/$2/<commit>`;
/// only the latest `$3` checkpoints of a thread are kept. The checkout's index,
/// branches and files are left alone: the files are added to a copy of the index.
/// The copy keeps the index's modification time: git trusts an entry whose stat
/// data matches the file only if the index is newer than the file, and a file
/// rewritten with the same size within the second the index was written would
/// otherwise be taken as unchanged and left out.
/// Refuses when the untracked files take more than `$4` bytes, which are more
/// likely build output than work. The last output line is the commit.
const CHECKPOINT_SCRIPT: &str = r#"
set -euo pipefail
dir=$1; thread=$2; keep=$3; max=$4
top=$(git -C "$dir" rev-parse --show-toplevel)
head=$(git -C "$top" rev-parse --verify --quiet 'HEAD^{commit}') || {
  echo "$top has no commits yet" >&2; exit 3
}
size=$(cd "$top" && git ls-files -z --others --exclude-standard |
  xargs -0r stat -c %s -- 2>/dev/null | awk '{ s += $1 } END { print s + 0 }')
if [ "$size" -gt "$max" ]; then
  echo "the untracked files of $top take $((size / 1048576)) MiB, more than a checkpoint keeps" >&2
  exit 3
fi
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
index=$(git -C "$top" rev-parse --path-format=absolute --git-path index)
if [ -f "$index" ]; then cp -p "$index" "$tmp/index"; fi
export GIT_INDEX_FILE="$tmp/index"
git -C "$top" add -A
tree=$(git -C "$top" write-tree)
export GIT_AUTHOR_NAME=qcc GIT_AUTHOR_EMAIL=qcc@localhost
export GIT_COMMITTER_NAME=qcc GIT_COMMITTER_EMAIL=qcc@localhost
commit=$(git -C "$top" commit-tree "$tree" -p "$head" -m "qcc: checkpoint of thread $thread")
prefix="refs/qcc/checkpoints/$thread/"
git -C "$top" update-ref "$prefix$commit" "$commit"
git -C "$top" for-each-ref --sort=-creatordate --format='%(refname)' "$prefix" |
  tail -n +"$((keep + 1))" | while IFS= read -r ref; do git -C "$top" update-ref -d "$ref"; done
echo "$commit"
"#;

/// How many checkpoints of one thread are kept; older ones go, and a fork from a
/// turn that far back can no longer restore its files.
pub const CHECKPOINTS_KEPT: u32 = 100;

/// Untracked files larger than this in all are not saved in a checkpoint.
pub const CHECKPOINT_MAX_UNTRACKED_BYTES: u64 = 100 * 1024 * 1024;

/// Saves the files of a checkout with [`CHECKPOINT_SCRIPT`].
pub struct Checkpoint {
    dir: String,
    thread: String,
}

impl Checkpoint {
    pub fn new(dir: String, thread: String) -> Self {
        Self { dir, thread }
    }

    fn start(&mut self) -> Step {
        Step::Run(vec![Cmd {
            tag: 0,
            program: "bash",
            args: vec![
                "-c".into(),
                CHECKPOINT_SCRIPT.into(),
                "qcc".into(),
                self.dir.clone(),
                self.thread.clone(),
                CHECKPOINTS_KEPT.to_string(),
                CHECKPOINT_MAX_UNTRACKED_BYTES.to_string(),
            ],
            cwd: None,
            env: vec![("LC_ALL".to_owned(), "C".to_owned())],
            limit: OUTPUT_LIMIT,
            timeout_ms: GIT_TIMEOUT_MS,
            lock: None,
            workload: false,
            stoppable: false,
        }])
    }

    fn on_exit(&mut self, _tag: u32, exit: Exit) -> Step {
        let text = exit.text();
        let commit = text.lines().last().unwrap_or("").trim();
        if !exit.ok() || commit.is_empty() {
            return Step::Finish(Err(format!("cannot save a checkpoint: {}", exit.reason())));
        }
        Step::Finish(Ok(Answer::Checkpoint(commit.to_owned())))
    }
}

/// Puts the files of checkpoint `$2` back into the checkout of `$1`, or with `$3`
/// not `1` only tells what would change. The files as they are now are added to a
/// copy of the index, as for a checkpoint, and the difference between that tree
/// and the checkpoint's is applied to the files with `git apply`, which writes
/// nothing unless all of it applies. The index, `HEAD`, the branches and files git
/// ignores are left alone. Prints `git diff --name-status -z` from now to the
/// checkpoint, a `\0--numstat--\0` line, then `--numstat -z`; `$4` is the most the
/// untracked files may take, in bytes.
const RESTORE_IN_PLACE_SCRIPT: &str = r#"
set -euo pipefail
dir=$1; checkpoint=$2; apply=$3; max=$4
top=$(git -C "$dir" rev-parse --show-toplevel)
target=$(git -C "$top" rev-parse --verify --quiet "$checkpoint^{tree}") || {
  echo "checkpoint ${checkpoint:0:12} is no longer in $top" >&2; exit 3
}
size=$(cd "$top" && git ls-files -z --others --exclude-standard |
  xargs -0r stat -c %s -- 2>/dev/null | awk '{ s += $1 } END { print s + 0 }')
if [ "$size" -gt "$max" ]; then
  echo "the untracked files of $top take $((size / 1048576)) MiB, more than a checkpoint keeps" >&2
  exit 3
fi
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
index=$(git -C "$top" rev-parse --path-format=absolute --git-path index)
if [ -f "$index" ]; then cp -p "$index" "$tmp/index"; fi
GIT_INDEX_FILE="$tmp/index" git -C "$top" add -A
now=$(GIT_INDEX_FILE="$tmp/index" git -C "$top" write-tree)
git -C "$top" diff-tree -r -z --no-renames --name-status "$now" "$target" >"$tmp/status"
git -C "$top" diff-tree -r -z --no-renames --numstat "$now" "$target" >"$tmp/numstat"
if [ "$apply" = 1 ] && [ -s "$tmp/status" ]; then
  git -C "$top" diff-tree -r -p --binary --no-color --no-ext-diff --no-renames --full-index \
    "$now" "$target" >"$tmp/patch"
  if ! git -C "$top" apply --whitespace=nowarn "$tmp/patch" 2>"$tmp/err"; then
    echo "the files cannot be put back, nothing was changed: $(tail -n 3 "$tmp/err" | tr '
' ' ')" >&2
    exit 3
  fi
fi
cat "$tmp/status"; printf '\0--numstat--\0'; cat "$tmp/numstat"
"#;

/// Puts a checkpoint back with [`RESTORE_IN_PLACE_SCRIPT`].
pub struct Restore {
    dir: String,
    checkpoint: String,
    apply: bool,
}

impl Restore {
    pub fn new(dir: String, checkpoint: String, apply: bool) -> Self {
        Self { dir, checkpoint, apply }
    }

    fn start(&mut self) -> Step {
        Step::Run(vec![Cmd {
            tag: 0,
            program: "bash",
            args: vec![
                "-c".into(),
                RESTORE_IN_PLACE_SCRIPT.into(),
                "qcc".into(),
                self.dir.clone(),
                self.checkpoint.clone(),
                if self.apply { "1" } else { "0" }.into(),
                CHECKPOINT_MAX_UNTRACKED_BYTES.to_string(),
            ],
            cwd: None,
            env: vec![("LC_ALL".to_owned(), "C".to_owned())],
            limit: OUTPUT_LIMIT,
            timeout_ms: GIT_TIMEOUT_MS,
            lock: None,
            workload: false,
            stoppable: false,
        }])
    }

    fn on_exit(&mut self, _tag: u32, exit: Exit) -> Step {
        if !exit.ok() || exit.truncated {
            let what = if self.apply { "restore" } else { "compare with" };
            return Step::Finish(Err(format!(
                "cannot {what} checkpoint {}: {}",
                short(&self.checkpoint),
                exit.reason()
            )));
        }
        Step::Finish(Ok(Answer::Restored(restored_files(&exit.text()))))
    }
}

/// The files [`RESTORE_IN_PLACE_SCRIPT`] reports, from the files now to the
/// checkpoint: one that only the checkpoint has comes back (`Added`), one it does
/// not have is removed (`Deleted`).
fn restored_files(out: &str) -> Vec<ChangedFile> {
    let (status, numstat) = out.split_once("\0--numstat--\0").unwrap_or((out, ""));
    let mut counts: HashMap<&str, (Option<u32>, Option<u32>)> = HashMap::new();
    for entry in numstat.split('\0').filter(|entry| !entry.is_empty()) {
        let mut fields = entry.splitn(3, '\t');
        let (Some(added), Some(deleted), Some(path)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        // Binary files are counted as `-`.
        counts.insert(path, (added.parse().ok(), deleted.parse().ok()));
    }
    let mut files = Vec::new();
    let mut fields = status.split('\0').filter(|field| !field.is_empty());
    while let (Some(code), Some(path)) = (fields.next(), fields.next()) {
        let kind = match code.chars().next() {
            Some('A') => ChangeKind::Added,
            Some('D') => ChangeKind::Deleted,
            _ => ChangeKind::Modified,
        };
        let (additions, deletions) = counts.get(path).copied().unwrap_or_default();
        let path = path.to_owned();
        files.push(ChangedFile { path, old_path: None, kind, additions, deletions });
    }
    files
}

fn short(commit: &str) -> &str {
    commit.get(..12).unwrap_or(commit)
}

/// Commits the worktree's uncommitted work, then merges the branch into whatever the
/// source has checked out; a conflict undoes the merge. `$1` worktree, `$2` branch,
/// `$3` source, `$4` thread; the last output line names the branch merged into.
const MERGE_SCRIPT: &str = r#"
set -euo pipefail
wt=$1; branch=$2; src=$3; thread=$4
target=$(git -C "$src" symbolic-ref --quiet --short HEAD) || {
  echo "$src has no branch checked out (detached HEAD); check one out to merge into" >&2
  exit 3
}
if [ -n "$(git -C "$wt" status --porcelain)" ]; then
  git -C "$wt" add -A
  git -C "$wt" commit --quiet -m "qcc: work of thread $thread" || {
    echo "cannot commit the uncommitted work in the worktree (is git user.name/user.email set?)" >&2
    exit 3
  }
fi
if ! out=$(git -C "$src" merge --no-ff --no-edit "$branch" 2>&1); then
  files=$(git -C "$src" diff --name-only --diff-filter=U | head -n 10 | tr '
' ' ')
  git -C "$src" merge --abort >/dev/null 2>&1 || true
  if [ -n "$files" ]; then
    echo "merging $branch into $target conflicts in: $files; nothing was merged" >&2
  else
    echo "git merge refused: $(printf '%s' "$out" | tail -n 3 | tr '
' ' ')" >&2
  fi
  exit 3
fi
echo "$target"
"#;

pub struct Deliver {
    record: Record,
    thread: String,
    merge: bool,
}

impl Deliver {
    pub fn new(record: Record, thread: String, merge: bool) -> Self {
        Self { record, thread, merge }
    }

    fn start(&mut self) -> Step {
        let record = &self.record;
        let (script, args) = if self.merge {
            (
                MERGE_SCRIPT,
                vec![
                    record.worktree.clone(),
                    record.branch.clone(),
                    record.toplevel.clone(),
                    self.thread.clone(),
                ],
            )
        } else {
            (
                APPLY_SCRIPT,
                vec![record.worktree.clone(), record.base.clone(), record.toplevel.clone()],
            )
        };
        let mut all = vec!["-c".to_owned(), script.to_owned(), "qcc".to_owned()];
        all.extend(args);
        Step::Run(vec![Cmd {
            tag: 0,
            program: "bash",
            args: all,
            cwd: None,
            env: vec![("LC_ALL".to_owned(), "C".to_owned())],
            limit: OUTPUT_LIMIT,
            timeout_ms: GIT_TIMEOUT_MS,
            lock: None,
            workload: false,
            stoppable: false,
        }])
    }

    fn on_exit(&mut self, _tag: u32, exit: Exit) -> Step {
        if !exit.ok() {
            return Step::Finish(Err(exit.reason()));
        }
        let text = exit.text();
        let last = text.lines().last().unwrap_or("").trim();
        let source = &self.record.toplevel;
        Step::Finish(Ok(Answer::Delivered(if self.merge {
            format!("Merged {} into {last} in {source}", self.record.branch)
        } else {
            match last.parse::<u32>().unwrap_or(0) {
                0 => "Nothing to apply: the thread changed no files".to_owned(),
                1 => format!("Applied the changes to 1 file in {source}, uncommitted"),
                count => format!("Applied the changes to {count} files in {source}, uncommitted"),
            }
        })))
    }
}

mod diff {
    pub const TRACKED: u32 = 0;
    pub const UNTRACKED: u32 = 1;
    pub const NEW_FILE: u32 = 2;
    pub const MOVED: u32 = 3;
    pub const NEW_FILES: u32 = 4;
}

/// A file whose diff takes a command of its own.
enum Alone {
    New(String),
    Moved(MovedFile),
}

/// More context than any file has, so each file's hunks merge into one. Far below
/// `i32::MAX`, which git keeps it in, so adding a line number cannot overflow.
const WHOLE_FILE_CONTEXT: &str = "--unified=100000000";

/// New files are diffed against nothing, one by one, because git only diffs what it
/// tracks. More than [`new_files::ONE_BY_ONE_UP_TO`] of them go to [`new_files`], one command
/// for all, and one by one only if it fails. One that moved is diffed against the file it
/// was: among a few of the files git would pair them another way than among all.
pub struct Diff {
    record: Record,
    paths: Vec<String>,
    moved: Vec<MovedFile>,
    scope: ChangeScope,
    full: bool,
    tracked: Option<Exit>,
    untracked: Option<Exit>,
    /// Still to diff, last first.
    pending: Vec<Alone>,
    /// New files to diff in one command once `pending` is done.
    together: Vec<String>,
    out: String,
    truncated: bool,
}

impl Diff {
    pub fn new(record: Record, paths: Vec<String>, scope: ChangeScope) -> Self {
        Self {
            record,
            paths,
            moved: Vec::new(),
            scope,
            full: false,
            tracked: None,
            untracked: None,
            pending: Vec::new(),
            together: Vec::new(),
            out: String::new(),
            truncated: false,
        }
    }

    /// Those of the paths that are not where they were.
    #[must_use]
    pub fn moved(mut self, moved: Vec<MovedFile>) -> Self {
        self.paths.retain(|path| !moved.iter().any(|file| &file.path == path));
        self.moved = moved;
        self
    }

    /// Everything there is beyond `base`, whatever the scope was.
    fn against(mut self, base: String) -> Self {
        (self.record.base, self.scope) = (base, ChangeScope::All);
        self
    }

    /// Each changed file whole, as the context of one hunk. The size limit stays: a
    /// large file comes back cut short and says so.
    #[must_use]
    pub fn whole_files(mut self, full: bool) -> Self {
        self.full = full;
        self
    }

    fn start(&mut self) -> Step {
        let ends = match Ends::of(&self.scope, &self.record.base) {
            Ok(ends) => ends,
            Err(error) => return Step::Finish(Err(error)),
        };
        self.pending =
            std::mem::take(&mut self.moved).into_iter().rev().map(Alone::Moved).collect();
        if self.paths.is_empty() && !self.pending.is_empty() {
            return self.next_file();
        }
        let worktree = &self.record.worktree;
        let mut args = vec!["diff", "--no-color", "--no-ext-diff", NO_RENAMES];
        if self.full {
            args.push(WHOLE_FILE_CONTEXT);
        }
        args.extend(ends.args());
        let mut tracked = only(git(diff::TRACKED, worktree, &args), &self.paths);
        tracked.limit = DIFF_LIMIT;
        if !ends.untracked() {
            self.untracked = Some(listed_nothing());
            return Step::Run(vec![tracked]);
        }
        Step::Run(vec![tracked, untracked(diff::UNTRACKED, worktree, &self.paths)])
    }

    fn append(&mut self, exit: &Exit) {
        let room = DIFF_LIMIT.saturating_sub(self.out.len());
        let text = exit.text();
        if exit.truncated || text.len() > room {
            self.truncated = true;
        }
        let mut cut = text.len().min(room);
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        self.out.push_str(&text[..cut]);
    }

    fn next_file(&mut self) -> Step {
        if self.truncated {
            self.pending.clear();
            self.together.clear();
        }
        let Some(file) = self.pending.pop() else {
            if !self.together.is_empty() {
                let cmd =
                    new_files::command(diff::NEW_FILES, &self.record.worktree, &self.together);
                return Step::Run(vec![cmd]);
            }
            return Step::Finish(Ok(Answer::Diff {
                diff: std::mem::take(&mut self.out),
                truncated: self.truncated,
            }));
        };
        let mut cmd = match file {
            Alone::New(path) => git(
                diff::NEW_FILE,
                &self.record.worktree,
                &["diff", "--no-color", "--no-ext-diff", "--no-index", "--", "/dev/null", &path],
            ),
            Alone::Moved(file) => match self.against_old(&file) {
                Ok(cmd) => cmd,
                Err(error) => return Step::Finish(Err(error)),
            },
        };
        cmd.limit = DIFF_LIMIT;
        Step::Run(vec![cmd])
    }

    fn against_old(&self, MovedFile { path, old_path }: &MovedFile) -> Result<Cmd, String> {
        let ends = Ends::of(&self.scope, &self.record.base)?;
        let mut args = vec!["diff", "--no-color", "--no-ext-diff"];
        if self.full {
            args.push(WHOLE_FILE_CONTEXT);
        }
        let old = format!("{}:{old_path}", ends.from);
        args.push(&old);
        let new = ends.to.map(|to| format!("{to}:{path}"));
        args.extend(new.as_deref());
        let cmd = git(diff::MOVED, &self.record.worktree, &args);
        // Without a commit to end at, the file as it is in the worktree.
        Ok(if new.is_some() { cmd } else { only(cmd, std::slice::from_ref(path)) })
    }

    fn on_exit(&mut self, tag: u32, exit: Exit) -> Step {
        match tag {
            diff::TRACKED => self.tracked = Some(exit),
            diff::UNTRACKED => self.untracked = Some(exit),
            diff::MOVED if !exit.ok() && !exit.truncated => {
                return Step::Finish(Err(format!("git diff: {}", exit.reason())));
            }
            diff::NEW_FILES => {
                let files = std::mem::take(&mut self.together);
                // Past the limit git is cut off, and says it failed.
                if exit.ok() || exit.stdout.len() > DIFF_LIMIT {
                    self.append(&exit);
                } else {
                    // One file git cannot read fails them all; on its own it fails alone.
                    self.pending = files.into_iter().rev().map(Alone::New).collect();
                }
                return self.next_file();
            }
            _ => {
                // `--no-index` exits with 1 when the files differ, which they do.
                self.append(&exit);
                return self.next_file();
            }
        }
        if self.tracked.is_none() || self.untracked.is_none() {
            return Step::Wait;
        }
        let (Some(tracked), Some(untracked)) = (self.tracked.take(), self.untracked.take()) else {
            unreachable!("both exits were just checked");
        };
        if !tracked.ok() && !tracked.truncated {
            return Step::Finish(Err(format!("git diff: {}", tracked.reason())));
        }
        if !untracked.ok() {
            return Step::Finish(Err(format!("git ls-files: {}", untracked.reason())));
        }
        let mut files = nul_separated(&untracked.stdout);
        if files.len() > MAX_UNTRACKED_DIFFS {
            files.truncate(MAX_UNTRACKED_DIFFS);
            self.truncated = true;
        }
        self.append(&tracked);
        if files.len() <= new_files::ONE_BY_ONE_UP_TO {
            self.pending.splice(0..0, files.into_iter().rev().map(Alone::New));
        } else {
            self.together = files;
        }
        self.next_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(text: &str) -> Exit {
        Exit { code: Some(0), stdout: text.as_bytes().to_vec(), ..Exit::default() }
    }

    fn failed(stderr: &str) -> Exit {
        Exit { code: Some(1), stderr: stderr.into(), ..Exit::default() }
    }

    fn fatal(stderr: &str) -> Exit {
        Exit { code: Some(128), stderr: stderr.into(), ..Exit::default() }
    }

    fn run(step: Step) -> Vec<Cmd> {
        match step {
            Step::Run(cmds) => cmds,
            other => panic!("expected commands, got {other:?}"),
        }
    }

    fn record() -> Record {
        Record {
            toplevel: "/src/app".into(),
            worktree: "/data/thr_1/app".into(),
            cwd: "/data/thr_1/app".into(),
            branch: "qcc/thr_1".into(),
            base: "abc123".into(),
            placed: false,
            named: false,
            reused: false,
            fetched: None,
            similarity: None,
            before: Vec::new(),
        }
    }

    #[test]
    fn prepare_makes_a_worktree_on_its_own_branch() {
        let mut job = Prepare::new("thr_1".into(), "/src/app/web".into(), "/data".into(), None);
        let first = run(job.start());
        assert_eq!(
            first[0].args,
            ["-C", "/src/app/web", "rev-parse", "--show-toplevel", "--show-prefix"]
        );

        let base = run(job.on_exit(prepare::TOPLEVEL, out("/src/app\nweb/\n")));
        assert_eq!(base[0].args.last().unwrap(), "HEAD^{commit}");

        let add = run(job.on_exit(prepare::BASE, out("abc123\n")));
        assert_eq!(
            add[0].args,
            [
                "-C",
                "/src/app",
                "worktree",
                "add",
                "--no-track",
                "-b",
                "qcc/thr_1",
                "/data/thr_1/app",
                "abc123"
            ]
        );
        assert_eq!(add[0].lock.as_deref(), Some("/src/app"));
        assert_eq!(base[0].lock, None);

        let include = run(job.on_exit(prepare::ADD, out("")));
        assert_eq!(include[0].program, "bash");
        assert_eq!(&include[0].args[3..], ["/src/app", "/data/thr_1/app"]);

        let setup = run(job.on_exit(prepare::INCLUDE, failed("cannot copy .env")));
        assert_eq!(setup[0].cwd.as_deref(), Some("/data/thr_1/app"));
        assert_eq!(setup[0].args.last().unwrap(), SETUP_SCRIPT);
        assert_eq!(setup[0].timeout_ms, SCRIPT_TIMEOUT_MS);

        let Step::Finish(Ok(Answer::Ready { record, made_parent: false })) =
            job.on_exit(prepare::SETUP, out(""))
        else {
            panic!("not ready");
        };
        assert_eq!(record.cwd, "/data/thr_1/app/web");
        assert_eq!(Record::from_json(&record.to_json()), Some(record));
    }

    #[test]
    fn prepare_starts_from_a_checkpoint_on_the_commit_it_was_saved_on() {
        let checkpoint = "c0ffee0000000000000000000000000000000000";
        let mut job = Prepare::new("thr_2".into(), "/src/app".into(), "/data".into(), None)
            .restoring(Some(checkpoint.into()));
        job.start();
        let base = run(job.on_exit(prepare::TOPLEVEL, out("/src/app\n\n")));
        assert_eq!(base[0].args.last().unwrap(), &format!("{checkpoint}^1^{{commit}}"));
        let add = run(job.on_exit(prepare::BASE, out("abc123\n")));
        assert_eq!(add[0].args.last().unwrap(), "abc123");
        let restore = run(job.on_exit(prepare::ADD, out("")));
        assert_eq!(&restore[0].args[3..], ["/data/thr_2/app", "abc123", checkpoint]);
        let include = run(job.on_exit(prepare::CHECKPOINT, out("")));
        assert_eq!(include[0].args[1], INCLUDE_SCRIPT);

        // Files that cannot be restored take the new worktree down again.
        let mut job = Prepare::new("thr_2".into(), "/src/app".into(), "/data".into(), None)
            .restoring(Some(checkpoint.into()));
        job.start();
        job.on_exit(prepare::TOPLEVEL, out("/src/app\n\n"));
        job.on_exit(prepare::BASE, out("abc123\n"));
        job.on_exit(prepare::ADD, out(""));
        let undo = run(job.on_exit(prepare::CHECKPOINT, failed("patch does not apply")));
        assert_eq!(&undo[0].args[2..4], ["worktree", "remove"]);

        // A checkpoint that is gone is named as such.
        let mut job = Prepare::new("thr_2".into(), "/src/app".into(), "/data".into(), None)
            .restoring(Some(checkpoint.into()));
        job.start();
        job.on_exit(prepare::TOPLEVEL, out("/src/app\n\n"));
        let Step::Finish(Err(message)) = job.on_exit(prepare::BASE, failed("")) else {
            panic!("a missing checkpoint was accepted");
        };
        assert_eq!(message, "checkpoint c0ffee000000 is no longer in /src/app");
    }

    /// Runs `script` with bash the way the plugin does, in a scratch repository
    /// isolated from the configuration of whoever runs the tests.
    fn sh(dir: &std::path::Path, script: &str, args: &[&str]) -> String {
        let output = std::process::Command::new("bash")
            .arg("-c")
            .arg(script)
            .arg("qcc")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
            .output()
            .expect("bash runs");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{script}: {stderr}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// A file rewritten with the same size in the second its index was written
    /// looks unchanged by its stat data; git tells it apart only because the
    /// index is no older than the file. The checkpoint's copy of the index must
    /// stay that old, or the edit is left out of the checkpoint.
    #[test]
    fn a_checkpoint_sees_an_edit_made_in_the_second_the_index_was_written() {
        let dir = std::env::temp_dir().join(format!(
            "qcc-checkpoint-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir_arg = dir.to_str().unwrap();
        // The same second for the checkout, the edit and the index; ctime cannot
        // be set back, so it is left out of the comparison.
        let setup = r#"
set -euo pipefail
t=@1700000000
git init --quiet --initial-branch main
git config core.trustctime false
printf 'one\n' >a.txt; touch -d "$t" a.txt
git add a.txt; git commit --quiet -m one
printf 'two\n' >a.txt; touch -d "$t" a.txt
touch -d "$t" .git/index
"#;
        sh(&dir, setup, &[]);

        let max = CHECKPOINT_MAX_UNTRACKED_BYTES.to_string();
        let out = sh(&dir, CHECKPOINT_SCRIPT, &[dir_arg, "thr_1", "100", &max]);
        let commit = out.lines().last().unwrap().trim();
        assert_eq!(sh(&dir, &format!("git show {commit}:a.txt"), &[]), "two\n");
        // The checkout's own index is as it was, and git sees the edit too.
        assert_eq!(sh(&dir, "git status --porcelain", &[]), " M a.txt\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_checkpoint_is_put_back_in_place_leaving_ignored_files_and_the_index_alone() {
        let dir = std::env::temp_dir().join(format!(
            "qcc-restore-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir_arg = dir.to_str().unwrap();
        let setup = r#"
set -euo pipefail
git init --quiet --initial-branch main
printf 'ignored.txt\n' >.gitignore
printf 'one\n' >a.txt; printf 'keep\n' >b.txt
git add .; git commit --quiet -m one
printf 'two\n' >a.txt; mkdir -p sub; printf 'new\n' >sub/new.txt
"#;
        sh(&dir, setup, &[]);
        let max = CHECKPOINT_MAX_UNTRACKED_BYTES.to_string();
        let out = sh(&dir, CHECKPOINT_SCRIPT, &[dir_arg, "thr_1", "100", &max]);
        let checkpoint = out.lines().last().unwrap().trim().to_owned();
        // What came after the checkpoint: an edit, a deletion, a new file, a staged
        // edit and a file git ignores.
        let after = r#"
set -euo pipefail
printf 'three\n' >a.txt; rm sub/new.txt; printf 'later\n' >later.txt
printf 'staged\n' >b.txt; git add b.txt; printf 'local\n' >ignored.txt
"#;
        sh(&dir, after, &[]);
        let status = sh(&dir, "git status --porcelain", &[]);

        let preview = sh(&dir, RESTORE_IN_PLACE_SCRIPT, &[dir_arg, &checkpoint, "0", &max]);
        let mut files: Vec<_> =
            restored_files(&preview).into_iter().map(|file| (file.path, file.kind)).collect();
        files.sort();
        assert_eq!(
            files,
            [
                ("a.txt".to_owned(), ChangeKind::Modified),
                ("b.txt".to_owned(), ChangeKind::Modified),
                ("later.txt".to_owned(), ChangeKind::Deleted),
                ("sub/new.txt".to_owned(), ChangeKind::Added),
            ]
        );
        // A preview changes nothing.
        assert_eq!(sh(&dir, "git status --porcelain", &[]), status);

        sh(&dir, RESTORE_IN_PLACE_SCRIPT, &[dir_arg, &checkpoint, "1", &max]);
        let read = |path: &str| std::fs::read_to_string(dir.join(path)).ok();
        assert_eq!(read("a.txt").as_deref(), Some("two\n"));
        assert_eq!(read("b.txt").as_deref(), Some("keep\n"));
        assert_eq!(read("sub/new.txt").as_deref(), Some("new\n"));
        assert_eq!(read("later.txt"), None);
        assert_eq!(read("ignored.txt").as_deref(), Some("local\n"));
        // The staged edit is still staged; HEAD and the branch did not move.
        assert_eq!(sh(&dir, "git diff --cached --name-only", &[]), "b.txt\n");
        assert_eq!(sh(&dir, "git rev-list --count HEAD", &[]), "1\n");
        // Nothing left to put back.
        let again = sh(&dir, RESTORE_IN_PLACE_SCRIPT, &[dir_arg, &checkpoint, "0", &max]);
        assert!(restored_files(&again).is_empty(), "{again:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_restore_that_cannot_run_names_the_checkpoint() {
        let mut job = Restore::new("/src/app".into(), "c0ffee0000000000".into(), true);
        let cmds = run(job.start());
        assert_eq!(cmds[0].args[1], RESTORE_IN_PLACE_SCRIPT);
        assert_eq!(&cmds[0].args[3..6], ["/src/app", "c0ffee0000000000", "1"]);
        let step = job.on_exit(0, fatal("checkpoint c0ffee000000 is no longer in /src/app"));
        assert_eq!(
            step,
            Step::Finish(Err("cannot restore checkpoint c0ffee000000: checkpoint c0ffee000000 \
                              is no longer in /src/app"
                .into()))
        );
    }

    #[test]
    fn a_checkpoint_is_the_commit_its_script_prints() {
        let mut job = Checkpoint::new("/src/app/web".into(), "thr_1".into());
        let cmds = run(job.start());
        assert_eq!(cmds[0].args[1], CHECKPOINT_SCRIPT);
        assert_eq!(&cmds[0].args[3..5], ["/src/app/web", "thr_1"]);
        let step = job.on_exit(0, out("abc\ndef123\n"));
        assert_eq!(step, Step::Finish(Ok(Answer::Checkpoint("def123".into()))));

        let mut job = Checkpoint::new("/tmp".into(), "thr_1".into());
        job.start();
        let step = job.on_exit(0, fatal("fatal: not a git repository"));
        assert_eq!(
            step,
            Step::Finish(Err("cannot save a checkpoint: fatal: not a git repository".into()))
        );
    }

    #[test]
    fn prepare_explains_what_is_wrong_with_the_source() {
        let mut job = Prepare::new("thr_1".into(), "/tmp/x".into(), "/data".into(), None);
        job.start();
        let step = job.on_exit(prepare::TOPLEVEL, fatal("fatal: not a git repository"));
        assert_eq!(step, Step::Finish(Err("/tmp/x is not inside a git repository".into())));

        let mut job = Prepare::new("thr_1".into(), "/tmp/x".into(), "/data".into(), None);
        job.start();
        let step = job.on_exit(
            prepare::TOPLEVEL,
            Exit { stderr: "no such program".into(), ..Exit::default() },
        );
        assert_eq!(step, Step::Finish(Err("git rev-parse in /tmp/x: no such program".into())));

        let mut job = Prepare::new("thr_1".into(), "/src/app".into(), "/data".into(), None);
        job.start();
        job.on_exit(prepare::TOPLEVEL, out("/src/app\n\n"));
        let Step::Finish(Err(message)) = job.on_exit(prepare::BASE, failed("")) else {
            panic!("an empty repository was accepted");
        };
        assert!(message.contains("no commits yet"), "{message}");

        let base = Some("nope".to_owned());
        let mut job = Prepare::new("thr_1".into(), "/src/app".into(), "/data".into(), base);
        job.start();
        job.on_exit(prepare::TOPLEVEL, out("/src/app\n\n"));
        let Step::Finish(Err(message)) = job.on_exit(prepare::BASE, failed("")) else {
            panic!("an unknown base was accepted");
        };
        assert!(message.contains("\"nope\" does not name a commit"), "{message}");

        let mut job = Prepare::new("thr_1".into(), "/src/app".into(), "/data".into(), None);
        job.start();
        job.on_exit(prepare::TOPLEVEL, out("/src/app\n\n"));
        let timed_out = Exit { timed_out: true, ..Exit::default() };
        let step = job.on_exit(prepare::BASE, timed_out);
        assert_eq!(step, Step::Finish(Err("git rev-parse: timed out".into())));
    }

    #[test]
    fn carried_changes_go_into_the_worktree_or_back_where_they_were() {
        let carrying = || {
            let mut job = Prepare::new("thr_1".into(), "/src/app".into(), "/data".into(), None)
                .carrying(true);
            job.start();
            job.on_exit(prepare::TOPLEVEL, out("/src/app\n\n"));
            job
        };
        let mut job = carrying();
        let stash = run(job.on_exit(prepare::BASE, out("abc123\n")));
        assert_eq!(&stash[0].args[2..5], ["stash", "push", "--include-untracked"]);
        run(job.on_exit(prepare::STASH, out("Saved working directory and index state")));
        run(job.on_exit(prepare::ADD, out("")));
        run(job.on_exit(prepare::INCLUDE, out("")));
        let pop = run(job.on_exit(prepare::SETUP, out("")));
        assert_eq!(pop[0].args, ["-C", "/data/thr_1/app", "stash", "pop", "--index"]);
        assert!(matches!(
            job.on_exit(prepare::POP, out("")),
            Step::Finish(Ok(Answer::Ready { .. }))
        ));

        let mut job = carrying();
        job.on_exit(prepare::BASE, out("abc123\n"));
        job.on_exit(prepare::STASH, out("No local changes to save\n"));
        job.on_exit(prepare::ADD, out(""));
        job.on_exit(prepare::INCLUDE, out(""));
        assert!(matches!(
            job.on_exit(prepare::SETUP, out("")),
            Step::Finish(Ok(Answer::Ready { .. }))
        ));

        let mut job = carrying();
        job.on_exit(prepare::BASE, out("abc123\n"));
        job.on_exit(prepare::STASH, out("Saved"));
        job.on_exit(prepare::ADD, out(""));
        job.on_exit(prepare::INCLUDE, out(""));
        job.on_exit(prepare::SETUP, out(""));
        let undo = run(job.on_exit(prepare::POP, failed("conflict")));
        assert_eq!(&undo[0].args[2..4], ["worktree", "remove"]);
        run(job.on_exit(prepare::UNDO_WORKTREE, out("")));
        let restore = run(job.on_exit(prepare::UNDO_BRANCH, out("")));
        assert_eq!(restore[0].args, ["-C", "/src/app", "stash", "pop", "--index"]);
        let Step::Finish(Err(message)) = job.on_exit(prepare::RESTORE, out("")) else {
            panic!("a failed pop was accepted");
        };
        assert!(message.contains("cannot bring the uncommitted changes"), "{message}");
    }

    #[test]
    fn deliver_says_what_it_did() {
        let mut apply = Deliver::new(record(), "thr_1".into(), false);
        let script = run(apply.start());
        assert_eq!(&script[0].args[3..], ["/data/thr_1/app", "abc123", "/src/app"]);
        let Step::Finish(Ok(Answer::Delivered(said))) = apply.on_exit(0, out("2\n")) else {
            panic!("not delivered");
        };
        assert_eq!(said, "Applied the changes to 2 files in /src/app, uncommitted");

        let mut merge = Deliver::new(record(), "thr_1".into(), true);
        merge.start();
        let Step::Finish(Ok(Answer::Delivered(said))) = merge.on_exit(0, out("main\n")) else {
            panic!("not merged");
        };
        assert_eq!(said, "Merged qcc/thr_1 into main in /src/app");
        let refused = merge.on_exit(0, failed("conflicts in: a.txt"));
        assert_eq!(refused, Step::Finish(Err("conflicts in: a.txt".into())));
    }

    #[test]
    fn a_failed_setup_takes_the_worktree_down_again() {
        let mut job = Prepare::new("thr_1".into(), "/src/app".into(), "/data".into(), None);
        job.start();
        job.on_exit(prepare::TOPLEVEL, out("/src/app\n\n"));
        job.on_exit(prepare::BASE, out("abc123\n"));
        job.on_exit(prepare::ADD, out(""));
        job.on_exit(prepare::INCLUDE, out(""));

        let undo = run(job.on_exit(prepare::SETUP, failed("npm: command not found")));
        assert_eq!(&undo[0].args[2..], ["worktree", "remove", "--force", "/data/thr_1/app"]);
        let branch = run(job.on_exit(prepare::UNDO_WORKTREE, out("")));
        assert_eq!(&branch[0].args[2..], ["branch", "-D", "qcc/thr_1"]);
        assert_eq!(
            job.on_exit(prepare::UNDO_BRANCH, out("")),
            Step::Finish(Err(".qcc-env-setup.sh: npm: command not found".into()))
        );
    }

    #[test]
    fn remove_refuses_to_lose_uncommitted_work_unless_forced() {
        let mut job = Remove::new("thr_1".into(), record(), false);
        let status = run(job.start());
        assert_eq!(&status[0].args[2..], ["status", "--porcelain", "--untracked-files=normal"]);
        let Step::Finish(Err(message)) = job.on_exit(remove::STATUS, out(" M a.rs\n?? b.rs\n"))
        else {
            panic!("dirty worktree was removed");
        };
        assert!(message.contains("2 uncommitted changes"), "{message}");

        let mut job = Remove::new("thr_1".into(), record(), true);
        let teardown = run(job.start());
        assert_eq!(teardown[0].args.last().unwrap(), TEARDOWN_SCRIPT);
    }

    #[test]
    fn remove_runs_teardown_then_removes_worktree_branch_and_directory() {
        let mut job = Remove::new("thr_1".into(), record(), false);
        job.start();
        let teardown = run(job.on_exit(remove::STATUS, out("")));
        assert_eq!(teardown[0].cwd.as_deref(), Some("/data/thr_1/app"));
        let worktree = run(job.on_exit(remove::TEARDOWN, failed("docker: not found")));
        assert_eq!(&worktree[0].args[2..], ["worktree", "remove", "--force", "/data/thr_1/app"]);
        assert_eq!(worktree[0].lock.as_deref(), Some(record().toplevel.as_str()));
        let branch = run(job.on_exit(remove::WORKTREE, out("")));
        assert_eq!(&branch[0].args[2..], ["branch", "-d", "qcc/thr_1"]);
        let rmdir = run(job.on_exit(remove::BRANCH, failed("not fully merged")));
        assert_eq!(
            (rmdir[0].program, rmdir[0].args.as_slice()),
            ("rmdir", &["/data/thr_1".to_owned()][..])
        );
        assert_eq!(
            job.on_exit(remove::RMDIR, out("")),
            Step::Finish(Ok(Answer::Removed { parent_gone: true }))
        );
    }

    #[test]
    fn remove_never_forces_a_worktree_it_could_not_check() {
        // Each of these says nothing about uncommitted work; a dirty worktree with
        // more than the output limit of changes is the case that matters most.
        let unknown = [
            Exit { truncated: true, ..Exit::default() },
            Exit { timed_out: true, ..Exit::default() },
            Exit { stderr: "cannot run git".into(), ..Exit::default() },
            fatal("fatal: unable to read index"),
        ];
        for exit in unknown {
            let mut job = Remove::new("thr_1".into(), record(), false);
            job.start();
            let step = job.on_exit(remove::STATUS, exit.clone());
            let Step::Finish(Err(message)) = &step else { panic!("{exit:?} let {step:?} through") };
            assert!(message.starts_with("cannot check /data/thr_1/app"), "{message}");
        }
    }

    #[test]
    fn remove_cleans_up_after_a_worktree_that_is_already_gone() {
        let mut job = Remove::new("thr_1".into(), record(), false);
        job.start();
        let missing = fatal("fatal: cannot change to '/data/thr_1/app': No such file or directory");
        run(job.on_exit(remove::STATUS, missing));
        let gone = failed("fatal: '/data/thr_1/app' is not a working tree");
        run(job.on_exit(remove::TEARDOWN, Exit::default()));
        let branch = run(job.on_exit(remove::WORKTREE, gone));
        assert_eq!(&branch[0].args[2..], ["branch", "-d", "qcc/thr_1"]);

        let mut job = Remove::new("thr_1".into(), record(), true);
        job.start();
        job.on_exit(remove::TEARDOWN, out(""));
        let step = job.on_exit(remove::WORKTREE, failed("fatal: permission denied"));
        assert_eq!(step, Step::Finish(Err("git worktree remove: fatal: permission denied".into())));
    }

    const ONE_FILE: &str = ":100644 100644 aaaa bbbb M\0src/a.rs\x001\t1\tsrc/a.rs\0";

    #[test]
    fn changes_join_names_stats_and_untracked_files() {
        let mut job = Changes::new(record(), Vec::new(), ChangeScope::All);
        assert_eq!(run(job.start()).len(), changes::COUNT);
        assert_eq!(job.on_exit(changes::BRANCH, out("qcc/thr_1\n")), Step::Wait);
        let log =
            "f00d\x1f1700000000\x1fAda\x1fFix the parser\0beef\x1f1690000000\x1f\x1fAdd a parser\0";
        assert_eq!(job.on_exit(changes::LOG, out(log)), Step::Wait);
        assert_eq!(job.on_exit(changes::UNTRACKED, out("notes.md\0")), Step::Wait);
        let files = [
            ":100644 100644 aaaa bbbb M\0src/a.rs\0",
            ":000000 100644 0000 cccc A\0img.png\0",
            ":100644 000000 dddd 0000 D\0old.txt\0",
            "3\t1\tsrc/a.rs\0-\t-\timg.png\x000\t7\told.txt\0",
        ];
        let step = job.on_exit(changes::FILES, out(&files.concat()));
        let Step::Finish(Ok(Answer::Changes(changes))) = step else { panic!("{step:?}") };
        assert_eq!(changes.branch.as_deref(), Some("qcc/thr_1"));
        assert_eq!(changes.base.as_deref(), Some("abc123"));
        let revisions: Vec<_> =
            changes.revisions.iter().map(|r| (r.id.as_str(), r.title.as_str(), r.time)).collect();
        assert_eq!(
            revisions,
            [
                ("f00d", "Fix the parser", Some(1_700_000_000_000)),
                ("beef", "Add a parser", Some(1_690_000_000_000))
            ]
        );
        let rows: Vec<_> = changes
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.kind, f.additions, f.deletions))
            .collect();
        assert_eq!(
            rows,
            [
                ("img.png", ChangeKind::Added, None, None),
                ("notes.md", ChangeKind::Untracked, None, None),
                ("old.txt", ChangeKind::Deleted, Some(0), Some(7)),
                ("src/a.rs", ChangeKind::Modified, Some(3), Some(1)),
            ]
        );
    }

    #[test]
    fn a_checkout_of_the_users_own_is_measured_from_its_top_against_head() {
        let mut job = Inspect::new("/src/app/crates".into(), false, Vec::new(), ChangeScope::All);
        let first = run(job.start());
        assert_eq!(first[0].args, ["-C", "/src/app/crates", "rev-parse", "--show-toplevel"]);
        let next = run(job.on_exit(TOPLEVEL_OF, out("/src/app\n")));
        assert_eq!(next.len(), changes::COUNT);
        assert_eq!(next[0].args[..2], ["-C", "/src/app"]);
        assert_eq!(next[0].args.last().map(String::as_str), Some("HEAD"));
        job.on_exit(changes::BRANCH, out("main\n"));
        job.on_exit(changes::LOG, out(""));
        job.on_exit(changes::UNTRACKED, out(""));
        let step = job.on_exit(changes::FILES, out(ONE_FILE));
        let Step::Finish(Ok(Answer::Changes(changes))) = step else { panic!("{step:?}") };
        assert_eq!(
            (changes.branch.as_deref(), changes.base.as_deref()),
            (Some("main"), Some("HEAD"))
        );
        assert_eq!(changes.files.len(), 1);
    }

    #[test]
    fn a_directory_outside_git_says_so() {
        let mut job = Inspect::new("/tmp/notes".into(), true, Vec::new(), ChangeScope::All);
        job.start();
        let step = job.on_exit(TOPLEVEL_OF, fatal("fatal: not a git repository"));
        let Step::Finish(Err(error)) = step else { panic!("{step:?}") };
        assert!(error.contains("/tmp/notes is not in a git checkout"), "{error}");
    }

    #[test]
    fn changes_report_a_git_failure() {
        let mut job = Changes::new(record(), Vec::new(), ChangeScope::All);
        job.start();
        job.on_exit(changes::BRANCH, out("HEAD\n"));
        job.on_exit(changes::LOG, failed("fatal: bad object abc123"));
        job.on_exit(changes::FILES, failed("fatal: bad object abc123"));
        let step = job.on_exit(changes::UNTRACKED, out(""));
        assert_eq!(step, Step::Finish(Err("git: fatal: bad object abc123".into())));
    }

    fn range(from: Option<&str>, to: Option<&str>) -> ChangeScope {
        ChangeScope::Revisions(RevisionRange {
            from: from.map(str::to_owned),
            to: to.map(str::to_owned),
        })
    }

    #[test]
    fn a_scope_names_the_ends_of_the_diff() {
        let ends = |scope: ChangeScope| {
            Ends::of(&scope, "abc123").map(|ends| (ends.args().join(" "), ends.untracked()))
        };
        assert_eq!(ends(ChangeScope::All), Ok(("abc123".into(), true)));
        assert_eq!(ends(ChangeScope::Unsaved), Ok(("HEAD".into(), true)));
        assert_eq!(ends(range(Some("f00d"), Some("beef"))), Ok(("f00d beef".into(), false)));
        assert_eq!(ends(range(None, Some("beef"))), Ok(("abc123 beef".into(), false)));
        assert_eq!(ends(range(Some("f00d"), None)), Ok(("f00d".into(), true)));
        for bad in ["--output=/tmp/x", "HEAD", "f00d..beef", "abc"] {
            assert!(ends(range(Some(bad), None)).is_err(), "{bad}");
            assert!(ends(range(None, Some(bad))).is_err(), "{bad}");
        }
    }

    #[test]
    fn changes_between_commits_have_no_new_files() {
        let mut job = Changes::new(record(), Vec::new(), range(Some("f00d"), Some("beef")));
        let first = run(job.start());
        assert_eq!(first.len(), changes::COUNT - 1);
        let diff = ["diff", NO_RENAMES, RENAME_LIMIT, "--raw", "--numstat", "-z", "f00d", "beef"];
        assert_eq!(first[0].args[2..], diff);
        assert!(first.iter().all(|cmd| cmd.tag != changes::UNTRACKED));
        assert_eq!(first.last().unwrap().args.last().unwrap(), "abc123..HEAD");
        job.on_exit(changes::BRANCH, out("qcc/thr_1\n"));
        job.on_exit(changes::LOG, out(""));
        let step = job.on_exit(changes::FILES, out(ONE_FILE));
        let Step::Finish(Ok(Answer::Changes(changes))) = step else { panic!("{step:?}") };
        assert_eq!(changes.files.len(), 1);

        let mut job = Changes::new(record(), Vec::new(), range(Some("-x"), None));
        assert_eq!(job.start(), Step::Finish(Err("\"-x\" does not name a commit".into())));
    }

    #[test]
    fn a_diff_of_uncommitted_work_is_against_head_with_new_files() {
        let mut job = Diff::new(record(), Vec::new(), ChangeScope::Unsaved);
        let first = run(job.start());
        assert_eq!(first[0].args.last().unwrap(), "HEAD");
        assert_eq!(first[1].tag, diff::UNTRACKED);

        let mut job = Diff::new(record(), Vec::new(), range(Some("f00d"), Some("beef")));
        let first = run(job.start());
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].args[first[0].args.len() - 2..], ["f00d", "beef"]);
        let step = job.on_exit(diff::TRACKED, out("diff --git a/x b/x\n"));
        assert_eq!(
            step,
            Step::Finish(Ok(Answer::Diff {
                diff: "diff --git a/x b/x\n".into(),
                truncated: false
            }))
        );
    }

    #[test]
    fn diff_appends_new_files_to_the_tracked_patch() {
        let mut job = Diff::new(record(), Vec::new(), ChangeScope::All);
        let first = run(job.start());
        assert_eq!(first[0].limit, DIFF_LIMIT);
        assert_eq!(job.on_exit(diff::UNTRACKED, out("b.txt\0a.txt\0")), Step::Wait);
        let next = run(job.on_exit(diff::TRACKED, out("diff --git a/x b/x\n")));
        assert_eq!(&next[0].args[5..], ["--no-index", "--", "/dev/null", "b.txt"]);
        let differ = |text: &str| Exit { code: Some(1), ..out(text) };
        let next = run(job.on_exit(diff::NEW_FILE, differ("diff --git a/b.txt b/b.txt\n")));
        assert_eq!(next[0].args.last().unwrap(), "a.txt");
        let step = job.on_exit(diff::NEW_FILE, differ("diff --git a/a.txt b/a.txt\n"));
        assert_eq!(
            step,
            Step::Finish(Ok(Answer::Diff {
                diff:
                    "diff --git a/x b/x\ndiff --git a/b.txt b/b.txt\ndiff --git a/a.txt b/a.txt\n"
                        .into(),
                truncated: false,
            }))
        );
    }

    /// A diff that has been told of `count` new files and asks for their patch.
    fn told_of(count: usize) -> (Diff, Vec<String>, Vec<Cmd>) {
        let files: Vec<String> = (0..count).map(|number| format!("new{number:02}")).collect();
        let mut job = Diff::new(record(), Vec::new(), ChangeScope::All);
        job.start();
        let listed: String = files.iter().map(|file| format!("{file}\0")).collect();
        job.on_exit(diff::UNTRACKED, out(&listed));
        let next = run(job.on_exit(diff::TRACKED, out("diff --git a/x b/x\n")));
        (job, files, next)
    }

    #[test]
    fn more_than_a_few_new_files_are_asked_for_in_one_command() {
        let (_, _, next) = told_of(new_files::ONE_BY_ONE_UP_TO);
        assert_eq!((next.len(), next[0].tag), (1, diff::NEW_FILE));
        assert_eq!(next[0].args.last().unwrap(), "new00");

        let (mut job, files, next) = told_of(new_files::ONE_BY_ONE_UP_TO + 1);
        assert_eq!((next.len(), next[0].tag, next[0].program), (1, diff::NEW_FILES, "bash"));
        assert_eq!(next[0].args[3..5], ["/data/thr_1/app", "2097153"]);
        assert_eq!(next[0].args[5..], files);
        assert!(next[0].stoppable);
        let step = job.on_exit(diff::NEW_FILES, out("diff --git a/new00 b/new00\n"));
        assert_eq!(
            step,
            Step::Finish(Ok(Answer::Diff {
                diff: "diff --git a/x b/x\ndiff --git a/new00 b/new00\n".into(),
                truncated: false,
            }))
        );
    }

    #[test]
    fn new_files_that_fail_together_are_diffed_one_by_one() {
        let (mut job, files, _) = told_of(new_files::ONE_BY_ONE_UP_TO + 1);
        let mut next = run(job.on_exit(diff::NEW_FILES, fatal("fatal: cannot hash new01")));
        for file in &files[..files.len() - 1] {
            assert_eq!(next[0].args[5..], ["--no-index", "--", "/dev/null", file]);
            next = run(job.on_exit(diff::NEW_FILE, Exit { code: Some(1), ..out("+\n") }));
        }
        let step = job.on_exit(diff::NEW_FILE, fatal("fatal: cannot hash the last one"));
        let diff = format!("diff --git a/x b/x\n{}", "+\n".repeat(files.len() - 1));
        assert_eq!(step, Step::Finish(Ok(Answer::Diff { diff, truncated: false })));
    }

    #[test]
    fn a_diff_of_some_files_names_them_literally() {
        let paths = vec!["src/*.rs".to_owned(), "new.txt".to_owned()];
        let mut job = Diff::new(record(), paths.clone(), ChangeScope::All);
        let first = run(job.start());
        for cmd in &first {
            assert_eq!(cmd.args[cmd.args.len() - 3..], ["--", "src/*.rs", "new.txt"]);
            assert!(cmd.env.contains(&("GIT_LITERAL_PATHSPECS".to_owned(), "1".to_owned())));
        }
        assert_eq!(job.on_exit(diff::UNTRACKED, out("new.txt\0")), Step::Wait);
        let next = run(job.on_exit(diff::TRACKED, out("")));
        assert_eq!(next[0].args.last().unwrap(), "new.txt");

        let mut job = Changes::new(record(), paths, ChangeScope::All);
        let first = run(job.start());
        assert!(
            first[..2].iter().all(|cmd| cmd.args.ends_with(&["src/*.rs".into(), "new.txt".into()]))
        );
    }

    #[test]
    fn a_diff_of_whole_files_asks_git_for_all_their_lines() {
        let mut job = Diff::new(record(), vec!["a.txt".into()], ChangeScope::All).whole_files(true);
        let first = run(job.start());
        assert_eq!(
            first[0].args[2..],
            [
                "diff",
                "--no-color",
                "--no-ext-diff",
                NO_RENAMES,
                WHOLE_FILE_CONTEXT,
                "abc123",
                "--",
                "a.txt"
            ]
        );
        assert!(!first[1].args.iter().any(|arg| arg == WHOLE_FILE_CONTEXT));
        assert_eq!(job.on_exit(diff::UNTRACKED, out("a.txt\0")), Step::Wait);
        let next = run(job.on_exit(diff::TRACKED, out("")));
        assert_eq!(
            &next[0].args[2..],
            ["diff", "--no-color", "--no-ext-diff", "--no-index", "--", "/dev/null", "a.txt"]
        );
        assert_eq!(next[0].limit, DIFF_LIMIT);

        let first = run(Diff::new(record(), Vec::new(), ChangeScope::All).start());
        assert!(!first[0].args.iter().any(|arg| arg == WHOLE_FILE_CONTEXT));
    }

    #[test]
    fn an_inspected_checkout_can_show_whole_files_too() {
        let mut job = Inspect::new("/src/app/web".into(), true, Vec::new(), ChangeScope::All)
            .whole_files(true);
        job.start();
        let first = run(job.on_exit(TOPLEVEL_OF, out("/src/app\n")));
        assert!(first[0].args.iter().any(|arg| arg == WHOLE_FILE_CONTEXT), "{:?}", first[0].args);
    }

    #[test]
    fn a_whole_file_too_large_is_cut_and_says_so() {
        let mut job = Diff::new(record(), vec!["big".into()], ChangeScope::All).whole_files(true);
        let first = run(job.start());
        assert_eq!(first[0].limit, DIFF_LIMIT);
        job.on_exit(diff::UNTRACKED, out(""));
        let big = Exit { code: None, truncated: true, ..out("diff --git a/big b/big\n") };
        let step = job.on_exit(diff::TRACKED, big);
        assert_eq!(
            step,
            Step::Finish(Ok(Answer::Diff {
                diff: "diff --git a/big b/big\n".into(),
                truncated: true
            }))
        );
    }

    #[test]
    fn an_oversized_diff_is_cut_and_says_so() {
        let mut job = Diff::new(record(), Vec::new(), ChangeScope::All);
        job.start();
        job.on_exit(diff::UNTRACKED, out("new.txt\0"));
        let big = Exit { code: None, truncated: true, ..out("diff --git a/x b/x\n") };
        let step = job.on_exit(diff::TRACKED, big);
        assert_eq!(
            step,
            Step::Finish(Ok(Answer::Diff { diff: "diff --git a/x b/x\n".into(), truncated: true }))
        );
    }

    fn placing(branch: Option<&str>, reuse: bool) -> Prepare {
        let mut job = Prepare::new("thr_1".into(), "/src/app/web".into(), "/data".into(), None)
            .placed(Some("/tasks/T-1/app".into()), branch.map(str::to_owned), reuse);
        job.start();
        job.on_exit(prepare::TOPLEVEL, out("/src/app\nweb/\n"));
        job
    }

    #[test]
    fn a_placed_worktree_is_probed_before_anything_changes() {
        let mut job = placing(Some("feature/T-1"), false);
        let probe = run(job.on_exit(prepare::BASE, out("abc123\n")));
        assert_eq!(probe[0].program, "bash");
        // Source, directory, branch, reuse, base, whether the base was named.
        assert_eq!(
            &probe[0].args[3..],
            ["/src/app", "/tasks/T-1/app", "feature/T-1", "0", "abc123", "0"]
        );
        let add = run(job.on_exit(prepare::PROBE, out("parent=made\nbranch=new\n")));
        assert_eq!(
            &add[0].args[2..],
            ["worktree", "add", "--no-track", "-b", "feature/T-1", "/tasks/T-1/app", "abc123"]
        );
        job.on_exit(prepare::ADD, out(""));
        job.on_exit(prepare::INCLUDE, out(""));
        let step = job.on_exit(prepare::SETUP, out(""));
        let Step::Finish(Ok(Answer::Ready { record, made_parent: true })) = step else {
            panic!("{step:?}");
        };
        assert_eq!(record.cwd, "/tasks/T-1/app/web");
        assert_eq!(record.parent(), "/tasks/T-1");
        assert!(record.placed && record.named && !record.reused);
        assert_eq!(Record::from_json(&record.to_json()), Some(record));

        let mut job = placing(None, false);
        let probe = run(job.on_exit(prepare::BASE, out("abc123\n")));
        assert_eq!(&probe[0].args[4..6], ["/tasks/T-1/app", ""]);
        let add = run(job.on_exit(prepare::PROBE, out("parent=kept\n")));
        assert_eq!(&add[0].args[5..7], ["-b", "qcc/thr_1"]);

        let mut job = placing(Some("feature/T-1"), false);
        job.on_exit(prepare::BASE, out("abc123\n"));
        let refused = Exit {
            code: Some(3),
            stderr: "/tasks/T-1/app exists and is not empty".into(),
            ..Exit::default()
        };
        assert_eq!(
            job.on_exit(prepare::PROBE, refused),
            Step::Finish(Err("/tasks/T-1/app exists and is not empty".into()))
        );
        let mut job = placing(Some("feature/T-1"), false);
        job.on_exit(prepare::BASE, out("abc123\n"));
        let step = job.on_exit(prepare::PROBE, Exit { timed_out: true, ..Exit::default() });
        let Step::Finish(Err(message)) = step else { panic!("{step:?}") };
        assert!(
            message.starts_with("cannot check where the worktree was asked to be"),
            "{message}"
        );
    }

    #[test]
    fn a_branch_that_exists_is_continued_and_never_deleted() {
        let mut job = placing(Some("feature/T-1"), true);
        let probe = run(job.on_exit(prepare::BASE, out("abc123\n")));
        assert_eq!(probe[0].args[6], "1");
        let add = run(job.on_exit(prepare::PROBE, out("parent=kept\nbranch=local\nbase=def456\n")));
        assert_eq!(&add[0].args[2..], ["worktree", "add", "/tasks/T-1/app", "feature/T-1"]);
        job.on_exit(prepare::ADD, out(""));
        job.on_exit(prepare::INCLUDE, out(""));
        let undo = run(job.on_exit(prepare::SETUP, failed("no deps")));
        assert_eq!(&undo[0].args[2..4], ["worktree", "remove"]);
        assert_eq!(
            job.on_exit(prepare::UNDO_WORKTREE, out("")),
            Step::Finish(Err(".qcc-env-setup.sh: no deps".into()))
        );

        let mut job = placing(Some("feature/T-1"), true);
        job.on_exit(prepare::BASE, out("abc123\n"));
        let said = "parent=kept\nbranch=remote\nupstream=origin/feature/T-1\nbase=def456\n";
        let add = run(job.on_exit(prepare::PROBE, out(said)));
        assert_eq!(
            &add[0].args[2..],
            [
                "worktree",
                "add",
                "--track",
                "-b",
                "feature/T-1",
                "/tasks/T-1/app",
                "origin/feature/T-1"
            ]
        );
        job.on_exit(prepare::ADD, out(""));
        job.on_exit(prepare::INCLUDE, out(""));
        let step = job.on_exit(prepare::SETUP, out(""));
        let Step::Finish(Ok(Answer::Ready { record, made_parent: false })) = step else {
            panic!("{step:?}");
        };
        assert_eq!(record.base, "def456");
        assert!(record.reused);
    }

    #[test]
    fn a_failed_setup_removes_the_branch_and_the_folder_it_made() {
        let mut job = placing(Some("feature/T-1"), false);
        job.on_exit(prepare::BASE, out("abc123\n"));
        job.on_exit(prepare::PROBE, out("parent=made\nbranch=new\n"));
        job.on_exit(prepare::ADD, out(""));
        job.on_exit(prepare::INCLUDE, out(""));
        run(job.on_exit(prepare::SETUP, failed("no deps")));
        let branch = run(job.on_exit(prepare::UNDO_WORKTREE, out("")));
        assert_eq!(&branch[0].args[2..], ["branch", "-D", "feature/T-1"]);
        let folder = run(job.on_exit(prepare::UNDO_BRANCH, out("")));
        assert_eq!(
            (folder[0].program, folder[0].args.as_slice()),
            ("rmdir", &["/tasks/T-1".to_owned()][..])
        );
        assert_eq!(
            job.on_exit(prepare::UNDO_PARENT, out("")),
            Step::Finish(Err(".qcc-env-setup.sh: no deps".into()))
        );
    }

    fn placed_record(reused: bool) -> Record {
        Record {
            worktree: "/tasks/T-1/app".into(),
            cwd: "/tasks/T-1/app".into(),
            branch: "feature/T-1".into(),
            placed: true,
            named: true,
            reused,
            ..record()
        }
    }

    fn removing(record: Record, tidy: bool) -> Remove {
        let mut job = Remove::new("thr_1".into(), record, false).tidying_parent(tidy);
        job.start();
        job.on_exit(remove::STATUS, out(""));
        job.on_exit(remove::TEARDOWN, out(""));
        job
    }

    #[test]
    fn a_branch_the_user_named_goes_only_when_nothing_is_on_it() {
        let mut job = removing(placed_record(false), true);
        let tip = run(job.on_exit(remove::WORKTREE, out("")));
        assert_eq!(
            &tip[0].args[2..],
            ["rev-parse", "--verify", "--quiet", "refs/heads/feature/T-1^{commit}"]
        );
        let branch = run(job.on_exit(remove::TIP, out("abc123\n")));
        assert_eq!(&branch[0].args[2..], ["branch", "-d", "feature/T-1"]);
        let folder = run(job.on_exit(remove::BRANCH, out("")));
        assert_eq!(folder[0].args, ["/tasks/T-1"]);
        assert_eq!(
            job.on_exit(remove::RMDIR, out("")),
            Step::Finish(Ok(Answer::Removed { parent_gone: true }))
        );

        for tip in [out("def456\n"), failed("")] {
            let mut job = removing(placed_record(false), true);
            job.on_exit(remove::WORKTREE, out(""));
            let folder = run(job.on_exit(remove::TIP, tip));
            assert_eq!(folder[0].program, "rmdir");
        }

        let mut job = removing(placed_record(true), true);
        let folder = run(job.on_exit(remove::WORKTREE, out("")));
        assert_eq!(folder[0].program, "rmdir");
        // Still used by another worktree: it stays, and so does the note that it is
        // ours to remove.
        let busy = failed("rmdir: /tasks/T-1: Directory not empty");
        assert_eq!(
            job.on_exit(remove::RMDIR, busy),
            Step::Finish(Ok(Answer::Removed { parent_gone: false }))
        );
    }

    #[test]
    fn a_folder_the_user_had_is_left_alone() {
        let mut job = removing(placed_record(true), false);
        assert_eq!(
            job.on_exit(remove::WORKTREE, out("")),
            Step::Finish(Ok(Answer::Removed { parent_gone: false }))
        );
        let mut job = removing(record(), false);
        job.on_exit(remove::WORKTREE, out(""));
        let folder = run(job.on_exit(remove::BRANCH, out("")));
        assert_eq!(folder[0].args, ["/data/thr_1"]);
    }

    #[test]
    fn records_made_before_placement_read_as_they_were() {
        let old = br#"{"toplevel":"/src/app","worktree":"/data/thr_1/app","cwd":"/data/thr_1/app","branch":"qcc/thr_1","base":"abc123"}"#;
        assert_eq!(Record::from_json(old), Some(record()));
        let written: Value = serde_json::from_slice(&record().to_json()).unwrap();
        assert_eq!(written, serde_json::from_slice::<Value>(old).unwrap());
    }
}
