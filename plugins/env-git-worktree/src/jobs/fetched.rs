//! A worktree of a change someone else made: its commits come from the remote, and the
//! checkout it is made from keeps its files, its branches and its remote-tracking refs.

use qcc_domain::remote;
use qcc_plugin_sdk::types::{EnvironmentFetch, MovedFile};

use super::{
    Answer, Cmd, Exit, FILES_LIMIT, GIT_TIMEOUT_MS, OUTPUT_LIMIT, RENAME_LIMIT, RENAMES_TIMEOUT_MS,
    Record, SIMILARITY, Step, allow_bare, git, git_worktree, join, parse_moved, renames_arg,
};

/// A large repository over a slow line.
const FETCH_TIMEOUT_MS: u64 = 10 * 60 * 1000;

/// The hooks of a checkout may be files of the commit itself (`core.hooksPath` inside
/// the tree), and that is someone else's code.
const NO_HOOKS: [&str; 2] = ["-c", "core.hooksPath=/dev/null"];

mod tag {
    pub const TOPLEVEL: u32 = 0;
    pub const REMOTES: u32 = 1;
    pub const FETCH: u32 = 2;
    pub const ADD: u32 = 3;
    pub const UNDO_WORKTREE: u32 = 4;
    pub const UNDO_REFS: u32 = 5;
    pub const MOVE: u32 = 6;
    pub const BARE: u32 = 7;
    pub const MOVED_BEFORE: u32 = 8;
    pub const MOVED_NOW: u32 = 9;
}

/// Gets the two refs under names of the thread's own, checks that the commit asked for
/// is among them and prints `base=<commit>`, where it parted from the branch it goes
/// into. `--refmap=` keeps git from moving the remote-tracking branches along. `$1`
/// checkout, `$2` remote, `$3` ref of the change, `$4` ref it goes into, `$5` commit,
/// `$6` prefix of the thread's refs. A refusal of its own exits with 3.
const FETCH_SCRIPT: &str = r#"
set -euo pipefail
top=$1; remote=$2; head=$3; base=$4; commit=$5; refs=$6
no_prompts "$top"
fail() {
  git -C "$top" update-ref -d "$refs/head" 2>/dev/null || true
  git -C "$top" update-ref -d "$refs/base" 2>/dev/null || true
  echo "$1" >&2; exit 3
}
git -C "$top" -c core.hooksPath=/dev/null fetch --quiet --no-tags --no-prune --no-write-fetch-head \
  --refmap= --no-recurse-submodules --no-auto-maintenance -- "$remote" \
  "+$head:$refs/head" "+$base:$refs/base"
git -C "$top" cat-file -e "$commit^{commit}" 2>/dev/null ||
  fail "the change moved on meanwhile: commit ${commit:0:12} is no longer there; try again"
git -C "$top" update-ref "$refs/head" "$commit"
if ! start=$(git -C "$top" merge-base "$commit" "$refs/base"); then
  if [ "$(git -C "$top" rev-parse --is-shallow-repository)" = true ]; then
    fail "$top is a shallow clone without the commit the change started from; run \`git fetch --unshallow\` there and try again"
  fi
  fail "the change and ${base#refs/heads/} have no commit in common"
fi
# Nobody else moves the branches of a clone made for reviews. After the fetch, not by it:
# two reviews opened at once would fail over the lock of the branch.
if [ "$(git -C "$top" rev-parse --is-bare-repository)" = true ] && [ "$base" != "${base#refs/heads/}" ]; then
  git -C "$top" update-ref "refs/remotes/$remote/${base#refs/heads/}" "$refs/base" 2>/dev/null || true
fi
echo "base=$start"
"#;

/// Moves the worktree to a commit [`FETCH_SCRIPT`] got under `next`, unless work done in
/// it would be lost, and prints NUL-separated the files whose changes read the same as
/// before. The commits it held keep a ref: an agent told of them may ask what changed since.
/// `$1` checkout, `$2` worktree, `$3` prefix of the thread's refs, `$4` and `$5` the base
/// and the commit until now, `$6` and `$7` the new ones, then the files, each as three: its
/// path and the ones it moved from in the change until now and in the new one, empty where
/// it did not. A refusal of its own exits with 3.
///
/// `head` is moved before the files, so that whenever this is cut short, `HEAD` is one of
/// the commits it takes for its own.
const MOVE_SCRIPT: &str = r#"
set -euo pipefail
top=$1; tree=$2; refs=$3; base=$4; commit=$5; new_base=$6; new_commit=$7; shift 7
fail() { echo "$1" >&2; exit 3; }
ref() { git -C "$top" rev-parse --verify --quiet "$1" || true; }
trap 'git -C "$top" update-ref -d "$refs/next/head" || true
      git -C "$top" update-ref -d "$refs/next/base" || true' EXIT
here=$(git -C "$tree" rev-parse --verify HEAD) || fail "$tree is not a git checkout any more"
known=$(ref "$refs/head")
case $here in
  "$commit"|"$known"|"$new_commit") ;;
  *) fail "$tree has commits made in it, at ${here:0:12}; keep them on a branch and check out ${commit:0:12} again" ;;
esac
dirty=$(git -C "$tree" status --porcelain --untracked-files=normal)
if [ -n "$dirty" ]; then
  count=$(printf '%s
' "$dirty" | wc -l)
  first=$(printf '%s
' "$dirty" | sed -n '1s/^...//p')
  if [ "$count" -eq 1 ]; then what="an uncommitted change in $first"
  else what="$count uncommitted changes, the first in $first"; fi
  fail "$tree has $what; nothing was updated, to keep that work: save it elsewhere or discard it, then update"
fi
# The changes of a file without what moving them along changes: line numbers and the
# names of its versions. `--binary` has the content of binary files in it.
changes() {
  if [ -z "$4" ]; then
    git -C "$top" --literal-pathspecs diff --no-ext-diff --no-textconv --no-color --no-renames \
      --binary "$1" "$2" -- "$3"
  else
    printf 'from %s\n' "$4"
    git -C "$top" diff --no-ext-diff --no-textconv --no-color --binary "$1:$4" "$2:$3"
  fi | sed -e '/^index /d' -e 's/^@@ .*/@@/' | git -C "$top" hash-object --stdin
}
nothing=$(git -C "$top" hash-object --stdin </dev/null)
same=()
while [ $# -gt 0 ]; do
  now=$(changes "$new_base" "$new_commit" "$1" "$3")
  if [ "$now" != "$nothing" ] && [ "$now" = "$(changes "$base" "$commit" "$1" "$2")" ]; then
    same+=("$1")
  fi
  shift 3
done
git -C "$top" update-ref "$refs/head" "$new_commit"
if ! git -C "$tree" -c core.hooksPath=/dev/null checkout --quiet --detach --no-overwrite-ignore   --no-recurse-submodules "$new_commit"; then
  git -C "$top" update-ref "$refs/head" "$commit"
  exit 1
fi
git -C "$top" update-ref "$refs/base" "$new_base"
[ "$commit" = "$new_commit" ] || git -C "$top" update-ref "$refs/seen/$commit" "$commit"
if [ ${#same[@]} -gt 0 ]; then printf '%s\0' "${same[@]}"; fi
"#;

const DROP_REFS_SCRIPT: &str = r#"
set -euo pipefail
git -C "$1" for-each-ref --format='delete %(refname)' "$2/" | git -C "$1" update-ref --stdin
"#;

fn refs_of(thread: &str) -> String {
    format!("refs/qcc/reviews/{thread}")
}

/// Tells the ssh of the repository `$1` not to ask either; one that is not OpenSSH has
/// options of its own and is left as it is.
const NO_PROMPTS: &str = r#"
no_prompts() {
  local ssh; ssh=$(git -C "$1" config core.sshCommand) || ssh=ssh
  case ${ssh%% *} in ssh|*/ssh) export GIT_SSH_COMMAND="$ssh -o BatchMode=yes" ;; esac
}
"#;

/// Runs `script` with nobody there to type a password.
pub(super) fn bash(tag: u32, script: &str, args: &[&str], timeout_ms: u64) -> Cmd {
    let mut all = vec!["-c".to_owned(), format!("{NO_PROMPTS}{script}"), "qcc".to_owned()];
    all.extend(args.iter().map(|arg| (*arg).to_owned()));
    let env = [
        ("LC_ALL", "C"),
        ("GIT_TERMINAL_PROMPT", "0"),
        // Empty also turns `core.askPass` off, which would open a window.
        ("GIT_ASKPASS", ""),
        ("SSH_ASKPASS_REQUIRE", "never"),
        ("GCM_INTERACTIVE", "never"),
    ];
    allow_bare(Cmd {
        tag,
        program: "bash",
        args: all,
        cwd: None,
        env: env.map(|(name, value)| (name.to_owned(), value.to_owned())).to_vec(),
        limit: OUTPUT_LIMIT,
        timeout_ms,
        lock: None,
        workload: false,
        stoppable: false,
    })
}

/// Forgets the refs that kept the commits of a thread's change.
pub(super) fn drop_refs(tag: u32, toplevel: &str, thread: &str) -> Cmd {
    bash(tag, DROP_REFS_SCRIPT, &[toplevel, &refs_of(thread)], GIT_TIMEOUT_MS)
}

/// The names of the remotes in `git config -z --get-regexp` output whose URL is one of
/// `keys`, whichever way each is reached.
pub fn matching_remote(config: &[u8], keys: &[String]) -> Option<String> {
    super::nul_separated(config).into_iter().find_map(|entry| {
        let (name, url) = entry.split_once('\n')?;
        let name = name.strip_prefix("remote.")?.strip_suffix(".url")?;
        let key = remote::parse(url)?.key();
        keys.iter().any(|wanted| wanted.eq_ignore_ascii_case(&key)).then(|| name.to_owned())
    })
}

/// Only what can stand in a refspec as itself.
fn plain_ref(name: &str) -> bool {
    name.starts_with("refs/")
        && !name.contains([':', '*', '+', '^', '~', '?', '[', '\\'])
        && !name.contains(|c: char| c.is_whitespace() || c.is_control())
}

fn check_names(fetch: &EnvironmentFetch) -> Result<(), String> {
    let EnvironmentFetch { head_ref, base_ref, commit, .. } = fetch;
    if plain_ref(head_ref) && plain_ref(base_ref) && super::commit_id(commit).is_ok() {
        return Ok(());
    }
    Err(format!(
        "cannot fetch {commit:?} from {head_ref:?} against {base_ref:?}: these are not names of a \
         commit and of refs"
    ))
}

fn list_remotes(toplevel: &str) -> Cmd {
    let args = ["config", "-z", "--get-regexp", r"^remote\..*\.url$"];
    allow_bare(git(tag::REMOTES, toplevel, &args))
}

/// Gets the commits of `fetch` under `refs` from the remote that has them, once
/// [`list_remotes`] is answered.
fn get_commits(
    remotes: &Exit,
    toplevel: &str,
    fetch: &EnvironmentFetch,
    refs: &str,
) -> Result<Cmd, String> {
    let Some(remote) = matching_remote(&remotes.stdout, &fetch.remotes) else {
        return Err(format!("no remote of {toplevel} is {}", fetch.remotes.join(" or ")));
    };
    let args = [toplevel, &remote, &fetch.head_ref, &fetch.base_ref, &fetch.commit, refs];
    Ok(bash(tag::FETCH, FETCH_SCRIPT, &args, FETCH_TIMEOUT_MS))
}

/// The commit the change parted from its target at, as [`FETCH_SCRIPT`] prints it.
fn fetched_base(exit: &Exit) -> Result<String, String> {
    let text = exit.text();
    match text.lines().find_map(|line| line.strip_prefix("base=")).filter(|_| exit.ok()) {
        Some(base) => Ok(base.trim().to_owned()),
        None => Err(refusal(exit, "cannot fetch the change")),
    }
}

/// What a script says of its own is for the user as it is; the rest needs to be told
/// what was being done.
pub(super) fn refusal(exit: &Exit, doing: &str) -> String {
    if exit.code == Some(3) && !exit.timed_out {
        exit.reason()
    } else {
        format!("{doing}: {}", exit.reason())
    }
}

/// Fetches a change and checks its commit out in a worktree of its own, on no branch: a
/// branch would show up among the user's. Neither the setup script nor the files of
/// `.worktreeinclude` go in, since both would be as the author of the change has them.
pub struct Fetched {
    thread: String,
    source: String,
    root: String,
    fetch: EnvironmentFetch,
    record: Record,
    failure: Option<String>,
}

/// The name of the worktree of a repository: that of its folder, without the `.git` a
/// bare one has.
fn worktree_name(toplevel: &str) -> &str {
    let name = toplevel.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    match name.strip_suffix(".git").unwrap_or(name) {
        "" => "repo",
        name => name,
    }
}

impl Fetched {
    pub fn new(thread: String, source: String, root: String, fetch: EnvironmentFetch) -> Self {
        let record = Record {
            toplevel: String::new(),
            worktree: String::new(),
            cwd: String::new(),
            branch: String::new(),
            base: String::new(),
            placed: false,
            named: false,
            reused: false,
            fetched: Some(fetch.commit.clone()),
            similarity: fetch.rename_similarity,
            before: Vec::new(),
        };
        Self { thread, source, root, fetch, record, failure: None }
    }

    pub(super) fn start(&mut self) -> Step {
        if let Err(error) = check_names(&self.fetch) {
            return Step::Finish(Err(error));
        }
        Step::Run(vec![git(tag::TOPLEVEL, &self.source, &["rev-parse", "--show-toplevel"])])
    }

    fn found(&mut self, toplevel: String) -> Step {
        let dir = join(&self.root, &self.thread);
        self.record.worktree = join(&dir, worktree_name(&toplevel));
        self.record.cwd = self.record.worktree.clone();
        self.record.toplevel = toplevel;
        Step::Run(vec![list_remotes(&self.record.toplevel)])
    }

    pub(super) fn on_exit(&mut self, tag: u32, exit: Exit) -> Step {
        match tag {
            tag::TOPLEVEL => {
                let toplevel = exit.text().trim_end_matches('\n').to_owned();
                if exit.ok() && !toplevel.is_empty() {
                    return self.found(toplevel);
                }
                self.failure =
                    Some(format!("{} is not in a git checkout: {}", self.source, exit.reason()));
                let args = ["rev-parse", "--is-bare-repository", "--absolute-git-dir"];
                Step::Run(vec![allow_bare(git(tag::BARE, &self.source, &args))])
            }
            tag::BARE => match exit.text().trim_end_matches('\n').strip_prefix("true\n") {
                Some(toplevel) if exit.ok() => self.found(toplevel.to_owned()),
                _ => Step::Finish(Err(self.failure.take().unwrap_or_default())),
            },
            tag::REMOTES => {
                let refs = refs_of(&self.thread);
                match get_commits(&exit, &self.record.toplevel, &self.fetch, &refs) {
                    Ok(fetch) => Step::Run(vec![fetch]),
                    Err(error) => Step::Finish(Err(error)),
                }
            }
            tag::FETCH => {
                self.record.base = match fetched_base(&exit) {
                    Ok(base) => base,
                    Err(error) => return Step::Finish(Err(error)),
                };
                let Record { toplevel, worktree, .. } = &self.record;
                let [flag, no_hooks] = NO_HOOKS;
                let args =
                    [flag, no_hooks, "worktree", "add", "--detach", worktree, &self.fetch.commit];
                Step::Run(vec![git_worktree(tag::ADD, toplevel, &args)])
            }
            tag::ADD if exit.ok() => {
                Step::Finish(Ok(Answer::Ready { record: self.record.clone(), made_parent: false }))
            }
            tag::ADD => {
                self.failure = Some(format!("git worktree add: {}", exit.reason()));
                let Record { toplevel, worktree, .. } = &self.record;
                let args = ["worktree", "remove", "--force", worktree];
                Step::Run(vec![git_worktree(tag::UNDO_WORKTREE, toplevel, &args)])
            }
            tag::UNDO_WORKTREE => {
                Step::Run(vec![drop_refs(tag::UNDO_REFS, &self.record.toplevel, &self.thread)])
            }
            _ => Step::Finish(Err(self.failure.take().unwrap_or_default())),
        }
    }
}

/// Takes the worktree of a fetched change on to a newer commit of it.
pub struct Update {
    thread: String,
    record: Record,
    fetch: EnvironmentFetch,
    paths: Vec<String>,
    /// The commit and the base the worktree had.
    before: (String, String),
    similarity: u32,
    /// Commands that look for renames and are not done.
    asked: u8,
    /// The files that moved, in the change until now and in the new one.
    moved: [Option<Vec<MovedFile>>; 2],
}

impl Update {
    pub fn new(
        thread: String,
        record: Record,
        fetch: EnvironmentFetch,
        paths: Vec<String>,
    ) -> Result<Self, String> {
        let Some(commit) = record.fetched.clone() else {
            return Err("only a change that was fetched to be read can be updated".into());
        };
        let before = (commit, record.base.clone());
        let similarity = fetch.rename_similarity.unwrap_or(SIMILARITY);
        let moved = [None, None];
        Ok(Self { thread, record, fetch, paths, before, similarity, asked: 2, moved })
    }

    fn find_moved(&self, tag: u32, base: &str, commit: &str) -> Cmd {
        let renames = renames_arg(Some(self.similarity));
        let args = ["diff", &renames, RENAME_LIMIT, "--raw", "-z", "--diff-filter=R", base, commit];
        let mut cmd = allow_bare(git(tag, &self.record.toplevel, &args));
        (cmd.limit, cmd.timeout_ms) = (FILES_LIMIT, RENAMES_TIMEOUT_MS);
        cmd
    }

    fn move_on(&self) -> Cmd {
        let refs = refs_of(&self.thread);
        let Record { toplevel, worktree, base, .. } = &self.record;
        let (old_commit, old_base) = &self.before;
        let mut args: Vec<&str> =
            vec![toplevel, worktree, &refs, old_base, old_commit, base, &self.fetch.commit];
        let from = |moved: &'_ Option<Vec<MovedFile>>, path: &str| -> String {
            let moved = moved.iter().flatten().find(|file| file.path == path);
            moved.map(|file| file.old_path.clone()).unwrap_or_default()
        };
        let known = self.moved.iter().all(Option::is_some);
        let files: Vec<[String; 3]> = self
            .paths
            .iter()
            .map(|path| {
                // One change with its renames and one without do not compare.
                let [before, now] = [0, 1]
                    .map(|at| if known { from(&self.moved[at], path) } else { String::new() });
                [path.clone(), before, now]
            })
            .collect();
        args.extend(files.iter().flatten().map(String::as_str));
        bash(tag::MOVE, MOVE_SCRIPT, &args, GIT_TIMEOUT_MS)
    }

    pub(super) fn start(&mut self) -> Step {
        if let Err(error) = check_names(&self.fetch) {
            return Step::Finish(Err(error));
        }
        Step::Run(vec![list_remotes(&self.record.toplevel)])
    }

    pub(super) fn on_exit(&mut self, tag: u32, exit: Exit) -> Step {
        let refs = refs_of(&self.thread);
        let step = match tag {
            tag::REMOTES => {
                let next = format!("{refs}/next");
                get_commits(&exit, &self.record.toplevel, &self.fetch, &next)
            }
            tag::FETCH => match fetched_base(&exit) {
                Ok(base) => {
                    self.record.base = base;
                    self.record.fetched = Some(self.fetch.commit.clone());
                    self.record.similarity = self.fetch.rename_similarity;
                    if self.before.0 != self.fetch.commit {
                        self.record.before.retain(|(commit, _)| *commit != self.before.0);
                        self.record.before.push(self.before.clone());
                    }
                    if self.paths.is_empty() {
                        return Step::Run(vec![self.move_on()]);
                    }
                    let (old_commit, old_base) = &self.before;
                    return Step::Run(vec![
                        self.find_moved(tag::MOVED_BEFORE, old_base, old_commit),
                        self.find_moved(tag::MOVED_NOW, &self.record.base, &self.fetch.commit),
                    ]);
                }
                Err(error) => Err(error),
            },
            tag::MOVED_BEFORE | tag::MOVED_NOW => {
                let found = if exit.ok() && !exit.truncated {
                    Some(parse_moved(&exit.stdout))
                } else {
                    None
                };
                self.moved[usize::from(tag == tag::MOVED_NOW)] = found;
                self.asked -= 1;
                if self.asked > 0 {
                    return Step::Wait;
                }
                Ok(self.move_on())
            }
            _ if exit.ok() => {
                let unchanged = super::nul_separated(&exit.stdout);
                return Step::Finish(Ok(Answer::Updated {
                    record: self.record.clone(),
                    unchanged,
                }));
            }
            _ => Err(refusal(&exit, "cannot check out the new commit")),
        };
        match step {
            Ok(cmd) => Step::Run(vec![cmd]),
            Err(error) => Step::Finish(Err(error)),
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    use super::super::{Answer, Cmd, Exit, Job, Remove, Step};
    use super::*;

    /// The user's checkout, on a branch of its own with uncommitted work, and the
    /// server it was cloned from, which has a change from a fork under
    /// `refs/merge-requests/7/head`.
    struct Scratch {
        dir: PathBuf,
        head: String,
        start: String,
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const SETUP: &str = r#"
set -euo pipefail
git init --quiet --bare --initial-branch main server.git
git clone --quiet server.git author 2>/dev/null
cd author
git checkout --quiet -B main
printf 'one\n' >a.txt; git add .; git commit --quiet -m one; git push --quiet origin main
start=$(git rev-parse HEAD)
git clone --quiet ../server.git ../app
printf '#!/bin/sh\ntouch hook-ran\n' >post-checkout; chmod +x post-checkout
printf 'touch setup-ran\n' >.qcc-env-setup.sh
printf 'change\n' >a.txt; git add .; git commit --quiet -m change
git push --quiet origin HEAD:refs/merge-requests/7/head
head=$(git rev-parse HEAD)
git reset --quiet --hard "$start"
printf 'two\n' >b.txt; git add .; git commit --quiet -m two; git push --quiet origin main
cd ../app
git checkout --quiet -b mine
printf 'not committed\n' >a.txt
git remote set-url origin git@git.example.com:shop/api.git
git config "url.$PWD/../server.git.insteadOf" git@git.example.com:shop/api.git
git config core.hooksPath .
echo "$head $start"
"#;

    /// What must not change in the user's checkout.
    const STATE: &str = "git status --porcelain; git symbolic-ref HEAD; cat a.txt; ls .git/FETCH_HEAD 2>&1; \
                         git for-each-ref refs/heads refs/remotes refs/tags";

    pub(in crate::jobs) fn isolated(command: &mut Command) -> &mut Command {
        command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
    }

    pub(in crate::jobs) fn sh(dir: &Path, script: &str) -> String {
        let output = isolated(Command::new("bash").args(["-c", script]).current_dir(dir))
            .output()
            .expect("bash runs");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    }

    fn scratch(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("qcc-fetched-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let out = sh(&dir, SETUP);
        let (head, start) = out.trim().split_once(' ').unwrap();
        Scratch { head: head.into(), start: start.into(), dir }
    }

    impl Scratch {
        fn app(&self) -> PathBuf {
            self.dir.join("app")
        }

        fn worktree(&self) -> PathBuf {
            self.dir.join("data/thr_1/app")
        }

        fn fetch(&self) -> EnvironmentFetch {
            EnvironmentFetch {
                remotes: vec!["git.example.com/shop/api".into()],
                head_ref: "refs/merge-requests/7/head".into(),
                base_ref: "refs/heads/main".into(),
                commit: self.head.clone(),
                rename_similarity: None,
            }
        }

        fn open(&self, source: &Path, fetch: EnvironmentFetch) -> Result<Record, String> {
            let job = Fetched::new(
                "thr_1".into(),
                source.to_str().unwrap().into(),
                self.dir.join("data").to_str().unwrap().into(),
                fetch,
            );
            match drive(Job::Fetched(job))? {
                Answer::Ready { record, .. } => Ok(record),
                other => panic!("not ready: {other:?}"),
            }
        }
    }

    pub(in crate::jobs) fn execute(cmd: &Cmd) -> Exit {
        execute_with(cmd, &[])
    }

    pub(in crate::jobs) fn execute_with(cmd: &Cmd, env: &[(&str, &Path)]) -> Exit {
        let mut command = Command::new(cmd.program);
        command.args(&cmd.args).envs(cmd.env.iter().cloned());
        if let Some(cwd) = &cmd.cwd {
            command.current_dir(cwd);
        }
        isolated(&mut command).envs(env.iter().copied());
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().expect("the command runs");
        // Open until it ends, which is what keeps a stoppable one going.
        let stdin = child.stdin.take();
        let output = child.wait_with_output().expect("the command runs");
        drop(stdin);
        Exit {
            code: output.status.code(),
            stdout: output.stdout,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            ..Exit::default()
        }
    }

    pub(in crate::jobs) fn drive(job: Job) -> Result<Answer, String> {
        drive_with(job, execute)
    }

    pub(in crate::jobs) fn drive_with(
        mut job: Job,
        execute: impl Fn(&Cmd) -> Exit,
    ) -> Result<Answer, String> {
        let mut step = job.start();
        let mut running = VecDeque::new();
        loop {
            match step {
                Step::Run(commands) => running.extend(commands),
                Step::Finish(answer) => return answer,
                Step::Wait => {}
            }
            let cmd = running.pop_front().expect("something to wait for");
            step = job.on_exit(cmd.tag, execute(&cmd));
        }
    }

    #[test]
    fn a_change_of_a_fork_opens_beside_a_checkout_that_stays_as_it_was() {
        let scratch = scratch("fork");
        let before = sh(&scratch.app(), STATE);

        let record = scratch.open(&scratch.app(), scratch.fetch()).unwrap();
        assert_eq!(record.base, scratch.start, "the diff starts where the change parted");
        assert_eq!(Record::from_json(&record.to_json()), Some(record.clone()));
        let worktree = scratch.worktree();
        assert_eq!(record.cwd, worktree.to_str().unwrap());
        assert_eq!(sh(&worktree, "cat a.txt; git rev-parse HEAD"), {
            format!("change\n{}\n", scratch.head)
        });
        assert_eq!(sh(&worktree, "git branch --show-current"), "");
        assert!(!worktree.join("hook-ran").exists(), "a hook of the change ran");
        assert!(!worktree.join("setup-ran").exists(), "the setup script of the change ran");
        assert_eq!(sh(&scratch.app(), STATE), before);

        let remove = Remove::new("thr_1".into(), record, false);
        assert_eq!(drive(Job::Remove(remove)), Ok(Answer::Removed { parent_gone: true }));
        assert!(!worktree.exists());
        assert_eq!(sh(&scratch.app(), "git for-each-ref refs/qcc"), "");
        assert_eq!(sh(&scratch.app(), STATE), before);
    }

    #[test]
    fn work_committed_on_a_change_is_not_removed_unless_forced() {
        let scratch = scratch("tip");
        let record = scratch.open(&scratch.app(), scratch.fetch()).unwrap();
        sh(&scratch.worktree(), "echo mine >c.txt; git add .; git commit --quiet -m mine");
        let kept = drive(Job::Remove(Remove::new("thr_1".into(), record.clone(), false)));
        assert!(kept.unwrap_err().contains("not at the commit it was opened at"));
        assert!(scratch.worktree().exists());
        drive(Job::Remove(Remove::new("thr_1".into(), record, true))).unwrap();
        assert!(!scratch.worktree().exists());
    }

    #[test]
    fn a_change_that_cannot_be_opened_leaves_nothing_behind() {
        let scratch = scratch("refused");
        let refusal = |fetch| scratch.open(&scratch.app(), fetch).unwrap_err();

        let gone = "0123456789012345678901234567890123456789";
        let error = refusal(EnvironmentFetch { commit: gone.into(), ..scratch.fetch() });
        assert!(error.starts_with("the change moved on"), "{error}");
        let error =
            refusal(EnvironmentFetch { remotes: vec!["other.host/x".into()], ..scratch.fetch() });
        assert!(error.starts_with("no remote of"), "{error}");
        let head_ref = "refs/merge-requests/8/head".into();
        let error = refusal(EnvironmentFetch { head_ref, ..scratch.fetch() });
        assert!(error.starts_with("cannot fetch the change"), "{error}");
        let error =
            refusal(EnvironmentFetch { head_ref: "--upload-pack=x".into(), ..scratch.fetch() });
        assert!(error.contains("not names of a commit and of refs"), "{error}");

        // The place is taken: the refs that came go again.
        std::fs::create_dir_all(scratch.worktree()).unwrap();
        std::fs::write(scratch.worktree().join("file"), "x").unwrap();
        let error = refusal(scratch.fetch());
        assert!(error.starts_with("git worktree add"), "{error}");
        assert_eq!(std::fs::read(scratch.worktree().join("file")).unwrap(), b"x");
        assert_eq!(sh(&scratch.app(), "git for-each-ref refs/qcc"), "");
    }

    #[test]
    fn a_shallow_clone_says_what_is_missing() {
        let scratch = scratch("shallow");
        sh(
            &scratch.dir,
            "git clone --quiet --depth 1 file://$PWD/server.git shallow; cd shallow; \
             git remote set-url origin https://git.example.com/shop/api.git; \
             git config url.file://$PWD/../server.git.insteadOf https://git.example.com/shop/api.git",
        );
        let fetched = scratch.open(&scratch.dir.join("shallow"), scratch.fetch());
        // Git deepens the clone by itself when the server lets it.
        match fetched {
            Ok(record) => assert_eq!(record.base, scratch.start),
            Err(error) => assert!(error.contains("--unshallow"), "{error}"),
        }
    }

    #[test]
    fn remotes_match_by_server_and_path_however_they_are_reached() {
        let config = b"remote.fork.url\ngit@git.example.com:me/api.git\0\
                       remote.up.stream.url\nssh://git@git.example.com:2222/shop/api.git\0";
        let named = |key: &str| matching_remote(config, &[key.to_owned()]);
        assert_eq!(named("git.example.com/shop/api").as_deref(), Some("up.stream"));
        assert_eq!(named("git.example.com/me/api").as_deref(), Some("fork"));
        assert_eq!(named("git.example.com/shop/web"), None);
    }

    /// The author takes the target in, changes one file again and moves another's change
    /// down; prints the new head and where it parts from the target.
    const PUSH: &str = r#"
set -euo pipefail
cd author
git checkout --quiet --detach main
printf '0\n1\n2\n3\n4\n5\n6\n7\n8\n9\n' >moved.txt; printf 'x\n' >same.txt; printf '\0\1' >logo.png
git add .; git commit --quiet -m files; git push --quiet origin HEAD:main; start=$(git rev-parse HEAD)
printf '0\n1\n2\n3\n4\n5\n6\n7\n8\nnine\n' >moved.txt; printf 'y\n' >same.txt; printf '\0\2' >logo.png
printf 'mine\n' >again.txt; printf 'one\n' >gone.txt; git add .; git commit --quiet -m first
git push --quiet --force origin HEAD:refs/merge-requests/7/head; first=$(git rev-parse HEAD)
git checkout --quiet --detach "$start"
{ printf 'a new line\n'; cat moved.txt; } >m; mv m moved.txt
git commit --quiet -am target; git push --quiet origin HEAD:main; base=$(git rev-parse HEAD)
sed -i 's/^9$/nine/' moved.txt; printf 'y\n' >same.txt; printf '\0\3' >logo.png
printf 'mine, again\n' >again.txt; printf 'build\n' >ignored.txt; git add -f .; git commit --quiet -m second
echo "$first $base $(git rev-parse HEAD)"
"#;

    struct Pushed {
        scratch: Scratch,
        record: Record,
        base: String,
        next: EnvironmentFetch,
    }

    /// A worktree at the first commit of a change whose second is on the server.
    fn pushed(name: &str) -> Pushed {
        let mut scratch = scratch(name);
        let out = sh(&scratch.dir, PUSH);
        let [first, base, second] = out.split_whitespace().collect::<Vec<_>>()[..] else {
            panic!("three commits: {out}")
        };
        scratch.head = first.into();
        let record = scratch.open(&scratch.app(), scratch.fetch()).unwrap();
        let push = "cd author; git push --quiet --force origin HEAD:refs/merge-requests/7/head";
        sh(&scratch.dir, push);
        let next = EnvironmentFetch { commit: second.into(), ..scratch.fetch() };
        Pushed { base: base.into(), next, record, scratch }
    }

    impl Pushed {
        fn update(&self, fetch: EnvironmentFetch) -> Result<Answer, String> {
            let paths = ["again.txt", "gone.txt", "logo.png", "moved.txt", "same.txt"];
            let paths = paths.map(str::to_owned).to_vec();
            drive(Job::Update(Update::new("thr_1".into(), self.record.clone(), fetch, paths)?))
        }

        /// Refused, with everything as it was.
        fn refused(&self, fetch: EnvironmentFetch) -> String {
            let state = "git rev-parse HEAD; git status --porcelain; cat again.txt";
            let refs = "git for-each-ref refs/qcc";
            let before = (sh(&self.scratch.worktree(), state), sh(&self.scratch.app(), refs));
            let error = self.update(fetch).unwrap_err();
            let after = (sh(&self.scratch.worktree(), state), sh(&self.scratch.app(), refs));
            assert_eq!(after, before);
            error
        }
    }

    #[test]
    fn an_update_moves_the_worktree_and_tells_which_changes_stayed_the_same() {
        let pushed = pushed("update");
        let scratch = &pushed.scratch;
        let before = sh(&scratch.app(), STATE);
        let Answer::Updated { record, unchanged } = pushed.update(pushed.next.clone()).unwrap()
        else {
            panic!("not updated")
        };
        assert_eq!(unchanged, ["moved.txt", "same.txt"]);
        assert_eq!(
            (&record.base, record.fetched.as_ref()),
            (&pushed.base, Some(&pushed.next.commit))
        );
        assert_eq!(record.before, [(scratch.head.clone(), pushed.record.base.clone())]);
        assert_eq!(Record::from_json(&record.to_json()), Some(record.clone()));
        assert_eq!(
            sh(&scratch.worktree(), "cat again.txt; git status --porcelain"),
            "mine, again\n"
        );
        assert_eq!(sh(&scratch.worktree(), "git rev-parse HEAD").trim(), pushed.next.commit);
        assert_eq!(sh(&scratch.app(), STATE), before);
        // An agent told of the commit it was at can still compare with it.
        let seen = sh(&scratch.app(), "git for-each-ref --format='%(refname)' refs/qcc");
        let refs = refs_of("thr_1");
        assert_eq!(seen, format!("{refs}/base\n{refs}/head\n{refs}/seen/{}\n", scratch.head));

        // The same again, as after an answer that never arrived.
        assert!(pushed.update(pushed.next.clone()).is_ok());
        drive(Job::Remove(Remove::new("thr_1".into(), record, false))).unwrap();
        assert_eq!(sh(&scratch.app(), "git for-each-ref refs/qcc"), "");
    }

    /// The author renames files as well: `kept` the same way as before, `again` to a third
    /// name, `first` only now, and `edited` with another edit.
    const PUSH_MOVED: &str = r#"
set -euo pipefail
cd author
git checkout --quiet --detach main
for name in kept again first edited; do seq -f "$name %g" 20 >$name.txt; done
git add .; git commit --quiet -m files; git push --quiet origin HEAD:main; start=$(git rev-parse HEAD)
mkdir "to here"; git mv kept.txt "to here/kept.txt"; echo more >>"to here/kept.txt"
git mv again.txt second.txt; echo more >>second.txt; echo more >>first.txt
git mv edited.txt changed.txt; echo more >>changed.txt
git commit --quiet -am first; git push --quiet --force origin HEAD:refs/merge-requests/7/head
first=$(git rev-parse HEAD)
git checkout --quiet --detach "$start"
{ echo 'a line of the target'; cat kept.txt; } >m; mv m kept.txt
git commit --quiet -am target; git push --quiet origin HEAD:main
mkdir -p "to here"; git mv kept.txt "to here/kept.txt"; echo more >>"to here/kept.txt"
git mv again.txt third.txt; echo more >>third.txt; git mv first.txt moved.txt; echo more >>moved.txt
git mv edited.txt changed.txt; echo another >>changed.txt
git commit --quiet -am second
echo "$first $(git rev-parse HEAD)"
"#;

    #[test]
    fn a_file_renamed_as_it_was_before_is_still_the_same_after_an_update() {
        let mut scratch = scratch("moved");
        let out = sh(&scratch.dir, PUSH_MOVED);
        let (first, second) = out.trim().split_once(' ').unwrap();
        scratch.head = first.into();
        let record = scratch.open(&scratch.app(), scratch.fetch()).unwrap();
        let push = "cd author; git push --quiet --force origin HEAD:refs/merge-requests/7/head";
        sh(&scratch.dir, push);
        let next = EnvironmentFetch { commit: second.into(), ..scratch.fetch() };
        let viewed = ["to here/kept.txt", "second.txt", "first.txt", "changed.txt"];
        let viewed = viewed.map(str::to_owned).to_vec();
        let update = Update::new("thr_1".into(), record, next, viewed).unwrap();
        let Ok(Answer::Updated { unchanged, .. }) = drive(Job::Update(update)) else {
            panic!("not updated")
        };
        assert_eq!(unchanged, ["to here/kept.txt"]);
    }

    #[test]
    fn an_update_that_cannot_look_for_renames_goes_on_without() {
        let pushed = pushed("unsearched");
        let slow = |cmd: &Cmd| match cmd.tag {
            tag::MOVED_NOW => Exit { timed_out: true, ..Exit::default() },
            _ => execute(cmd),
        };
        let paths = vec!["again.txt".to_owned(), "same.txt".to_owned()];
        let update =
            Update::new("thr_1".into(), pushed.record.clone(), pushed.next.clone(), paths).unwrap();
        let Ok(Answer::Updated { unchanged, .. }) = drive_with(Job::Update(update), slow) else {
            panic!("not updated")
        };
        assert_eq!(unchanged, ["same.txt"]);
    }

    #[test]
    fn an_update_that_would_lose_work_is_refused() {
        let pushed = pushed("dirty");
        let worktree = pushed.scratch.worktree();
        sh(&worktree, "echo note >notes.txt");
        let error = pushed.refused(pushed.next.clone());
        assert!(error.contains("an uncommitted change in notes.txt"), "{error}");
        sh(&worktree, "echo edit >>again.txt");
        let error = pushed.refused(pushed.next.clone());
        assert!(error.contains("2 uncommitted changes, the first in again.txt"), "{error}");

        // Hidden from `git status`, and in the way of a file of the new commit.
        sh(
            &worktree,
            "git checkout --quiet again.txt; rm notes.txt; echo built >ignored.txt; \
                       echo ignored.txt >>\"$(git rev-parse --git-path info/exclude)\"",
        );
        let error = pushed.refused(pushed.next.clone());
        assert!(error.starts_with("cannot check out the new commit"), "{error}");
        assert_eq!(sh(&worktree, "cat ignored.txt"), "built\n");

        sh(
            &worktree,
            "rm ignored.txt; echo mine >c.txt; git add c.txt; git commit --quiet -m mine",
        );
        let error = pushed.refused(pushed.next.clone());
        assert!(error.contains("has commits made in it"), "{error}");
    }

    #[test]
    fn an_update_that_cannot_be_fetched_leaves_the_review_where_it_was() {
        let pushed = pushed("offline");
        let gone = "0123456789012345678901234567890123456789";
        let error = pushed.refused(EnvironmentFetch { commit: gone.into(), ..pushed.next.clone() });
        assert!(error.starts_with("the change moved on"), "{error}");
        std::fs::rename(pushed.scratch.dir.join("server.git"), pushed.scratch.dir.join("away"))
            .unwrap();
        let error = pushed.refused(pushed.next.clone());
        assert!(error.starts_with("cannot fetch the change"), "{error}");
        std::fs::rename(pushed.scratch.dir.join("away"), pushed.scratch.dir.join("server.git"))
            .unwrap();
        assert!(pushed.update(pushed.next.clone()).is_ok());
    }
}
