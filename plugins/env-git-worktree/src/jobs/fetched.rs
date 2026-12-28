//! A worktree of a change someone else made: its commits come from the remote, and the
//! checkout it is made from keeps its files, its branches and its remote-tracking refs.

use qcc_domain::remote;
use qcc_plugin_sdk::types::EnvironmentFetch;

use super::{
    Answer, Cmd, Exit, GIT_TIMEOUT_MS, OUTPUT_LIMIT, Record, Step, git, git_worktree, join,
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
}

/// Gets the two refs under names of the thread's own, checks that the commit asked for
/// is among them and prints `base=<commit>`, where it parted from the branch it goes
/// into. `--refmap=` keeps git from moving the remote-tracking branches along. `$1`
/// checkout, `$2` remote, `$3` ref of the change, `$4` ref it goes into, `$5` commit,
/// `$6` prefix of the thread's refs. A refusal of its own exits with 3.
const FETCH_SCRIPT: &str = r#"
set -euo pipefail
top=$1; remote=$2; head=$3; base=$4; commit=$5; refs=$6
fail() {
  git -C "$top" update-ref -d "$refs/head" 2>/dev/null || true
  git -C "$top" update-ref -d "$refs/base" 2>/dev/null || true
  echo "$1" >&2; exit 3
}
git -C "$top" -c core.hooksPath=/dev/null fetch --quiet --no-tags --no-prune --no-write-fetch-head \
  --refmap= --no-recurse-submodules --no-auto-maintenance -- "$remote" \
  "+$head:$refs/head" "+$base:$refs/base"
git -C "$top" cat-file -e "$commit^{commit}" 2>/dev/null ||
  fail "the change moved on while it was being opened: commit ${commit:0:12} is no longer there; try again"
git -C "$top" update-ref "$refs/head" "$commit"
if ! start=$(git -C "$top" merge-base "$commit" "$refs/base"); then
  if [ "$(git -C "$top" rev-parse --is-shallow-repository)" = true ]; then
    fail "$top is a shallow clone without the commit the change started from; run \`git fetch --unshallow\` there and try again"
  fi
  fail "the change and ${base#refs/heads/} have no commit in common"
fi
echo "base=$start"
"#;

const DROP_REFS_SCRIPT: &str = r#"
set -euo pipefail
git -C "$1" for-each-ref --format='delete %(refname)' "$2/" | git -C "$1" update-ref --stdin
"#;

fn refs_of(thread: &str) -> String {
    format!("refs/qcc/reviews/{thread}")
}

fn bash(tag: u32, script: &str, args: &[&str], timeout_ms: u64) -> Cmd {
    let mut all = vec!["-c".to_owned(), script.to_owned(), "qcc".to_owned()];
    all.extend(args.iter().map(|arg| (*arg).to_owned()));
    Cmd {
        tag,
        program: "bash",
        args: all,
        cwd: None,
        // Nobody is there to type a password.
        env: vec![
            ("LC_ALL".to_owned(), "C".to_owned()),
            ("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned()),
        ],
        limit: OUTPUT_LIMIT,
        timeout_ms,
        lock: None,
        workload: false,
    }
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
        };
        Self { thread, source, root, fetch, record, failure: None }
    }

    pub(super) fn start(&mut self) -> Step {
        let EnvironmentFetch { head_ref, base_ref, commit, .. } = &self.fetch;
        if !plain_ref(head_ref) || !plain_ref(base_ref) || super::commit_id(commit).is_err() {
            return Step::Finish(Err(format!(
                "cannot fetch {commit:?} from {head_ref:?} against {base_ref:?}: these are not \
                 names of a commit and of refs"
            )));
        }
        Step::Run(vec![git(tag::TOPLEVEL, &self.source, &["rev-parse", "--show-toplevel"])])
    }

    pub(super) fn on_exit(&mut self, tag: u32, exit: Exit) -> Step {
        match tag {
            tag::TOPLEVEL => {
                let toplevel = exit.text().trim_end_matches('\n').to_owned();
                if !exit.ok() || toplevel.is_empty() {
                    return Step::Finish(Err(format!(
                        "{} is not in a git checkout: {}",
                        self.source,
                        exit.reason()
                    )));
                }
                let name = toplevel.trim_end_matches('/').rsplit('/').next().unwrap_or("repo");
                self.record.worktree = join(&join(&self.root, &self.thread), name);
                self.record.cwd = self.record.worktree.clone();
                self.record.toplevel = toplevel;
                Step::Run(vec![git(
                    tag::REMOTES,
                    &self.record.toplevel,
                    &["config", "-z", "--get-regexp", r"^remote\..*\.url$"],
                )])
            }
            tag::REMOTES => {
                let Some(remote) = matching_remote(&exit.stdout, &self.fetch.remotes) else {
                    return Step::Finish(Err(format!(
                        "no remote of {} is {}",
                        self.record.toplevel,
                        self.fetch.remotes.join(" or ")
                    )));
                };
                let args = [
                    self.record.toplevel.as_str(),
                    &remote,
                    &self.fetch.head_ref,
                    &self.fetch.base_ref,
                    &self.fetch.commit,
                    &refs_of(&self.thread),
                ];
                Step::Run(vec![bash(tag::FETCH, FETCH_SCRIPT, &args, FETCH_TIMEOUT_MS)])
            }
            tag::FETCH => {
                let text = exit.text();
                let base = text.lines().find_map(|line| line.strip_prefix("base="));
                let Some(base) = base.filter(|_| exit.ok()) else {
                    return Step::Finish(Err(if exit.code == Some(3) && !exit.timed_out {
                        exit.reason()
                    } else {
                        format!("cannot fetch the change: {}", exit.reason())
                    }));
                };
                self.record.base = base.trim().to_owned();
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

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::process::Command;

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

    fn isolated(command: &mut Command) -> &mut Command {
        command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
    }

    fn sh(dir: &Path, script: &str) -> String {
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

    fn execute(cmd: &Cmd) -> Exit {
        let mut command = Command::new(cmd.program);
        command.args(&cmd.args).envs(cmd.env.iter().cloned());
        if let Some(cwd) = &cmd.cwd {
            command.current_dir(cwd);
        }
        let output = isolated(&mut command).output().expect("the command runs");
        Exit {
            code: output.status.code(),
            stdout: output.stdout,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            ..Exit::default()
        }
    }

    fn drive(mut job: Job) -> Result<Answer, String> {
        let mut step = job.start();
        loop {
            match step {
                Step::Run(commands) => {
                    let [cmd] = commands.as_slice() else { panic!("one at a time: {commands:?}") };
                    step = job.on_exit(cmd.tag, execute(cmd));
                }
                Step::Finish(answer) => return answer,
                other => panic!("stuck at {other:?}"),
            }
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
}
