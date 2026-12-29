//! A copy of a whole repository to make worktrees from, for a user who has none of it:
//! bare, with the branches of the server as remote-tracking ones and no branch of its own.

use qcc_domain::remote;

use super::fetched::bash;
use super::{Answer, Cmd, Exit, GIT_TIMEOUT_MS, Step};

/// The history of a large repository over a slow line.
const CLONE_TIMEOUT_MS: u64 = 60 * 60 * 1000;

/// What [`CLONE_SCRIPT`] exits with when it was told to stop.
const STOPPED: i32 = 4;

/// Clones `$2` into the empty directory `$1`. Killing this script would leave git running,
/// so git gets a process group of its own, which is killed once standard input ends:
/// that also happens when the daemon dies.
///
/// The hash of the tags is kept for [`CHECK_SCRIPT`]: a tag of the user's looks like any other.
const CLONE_SCRIPT: &str = r#"
set -uo pipefail
dir=$1; url=$2
exec 3<&0 </dev/null
clone() {
  set -e
  git init --quiet --bare --template= "$dir"
  git -C "$dir" config core.hooksPath /dev/null
  git -C "$dir" config remote.origin.url "$url"
  git -C "$dir" config remote.origin.fetch "+refs/heads/*:refs/remotes/origin/*"
  no_prompts "$dir"
  git -C "$dir" fetch --quiet --tags --no-write-fetch-head --no-recurse-submodules \
    --no-auto-maintenance origin
  tags=$(git -C "$dir" for-each-ref refs/tags | git -C "$dir" hash-object --stdin)
  git -C "$dir" config qcc.tags "$tags"
}
set -m
clone 3<&- &
work=$!
# A signal of its own, so that a stop is told from git failing (128) or killed for its memory.
{
  while read -r -n 1 -u 3 _; do :; done
  kill -TERM -- "-$work"; sleep 5; kill -KILL -- "-$work"
} >/dev/null 2>&1 &
watch=$!
exec 3<&-
wait "$work"; code=$?
kill -KILL -- "-$watch" 2>/dev/null
[ "$code" = 143 ] || exit "$code"
# The directory is about to be deleted: nothing may still be writing to it.
for _ in {1..50}; do
  kill -0 -- "-$work" 2>/dev/null || exit 4
  sleep 0.1
done
kill -KILL -- "-$work" 2>/dev/null
exit 4
"#;

/// Refuses, saying why, unless the clone `$1` holds only what its server has: whatever is
/// not known to be git's own bookkeeping counts as the user's.
const CHECK_SCRIPT: &str = r#"
set -euo pipefail
dir=$1
keep() { echo "$1" >&2; exit 3; }
bare=$(git -C "$dir" rev-parse --is-bare-repository)
[ "$bare" = true ] || keep "it has files checked out"
shopt -s nullglob dotglob
for path in "$dir"/*; do
  [ -L "$path" ] && keep "it has a symbolic link in it, ${path##*/}"
  case ${path##*/} in
    HEAD|config|description|info|objects|refs|packed-refs|logs|worktrees|shallow) ;;
    FETCH_HEAD|ORIG_HEAD|gc.log) ;;
    *) keep "it has ${path##*/} in it, which is not qcc's" ;;
  esac
done
trees=$(git -C "$dir" worktree list --porcelain | sed -n 's/^worktree //p' | sed -n '2p')
[ -z "$trees" ] || keep "it has a worktree at $trees"
refs=$(git -C "$dir" for-each-ref --format='%(refname)')
while IFS= read -r ref; do
  case $ref in
    ""|refs/remotes/origin/*|refs/tags/*|refs/qcc/*) ;;
    refs/heads/*) keep "it has a branch, ${ref#refs/heads/}" ;;
    refs/stash) keep "it has stashed changes" ;;
    *) keep "it has $ref, which its server does not" ;;
  esac
done <<<"$refs"
tags=$(git -C "$dir" for-each-ref refs/tags | git -C "$dir" hash-object --stdin)
[ "$tags" = "$(git -C "$dir" config qcc.tags)" ] || keep "its tags are not the ones it was cloned with"
"#;

pub struct Clone {
    pub dir: String,
    addresses: Vec<String>,
    http_server: Option<String>,
    tried: usize,
    failures: Vec<String>,
    /// It is not to go on, whatever the command that runs now comes to.
    pub stopped: bool,
}

impl Clone {
    pub fn new(dir: String, addresses: Vec<String>, http_server: Option<String>) -> Self {
        Self { dir, addresses, http_server, tried: 0, failures: Vec::new(), stopped: false }
    }

    fn next(&mut self) -> Step {
        while let Some(address) = self.addresses.get(self.tried) {
            self.tried += 1;
            match remote::clone_address(address, self.http_server.as_deref()) {
                Ok(_) => {
                    let args = [self.dir.as_str(), address];
                    let cmd = bash(0, CLONE_SCRIPT, &args, CLONE_TIMEOUT_MS);
                    return Step::Run(vec![Cmd { stoppable: true, workload: true, ..cmd }]);
                }
                Err(problem) => {
                    self.failures.push(format!("{address:?} is not cloned from: {problem}"));
                }
            }
        }
        if self.failures.is_empty() {
            return Step::Finish(Err("the server names no address to clone from".into()));
        }
        Step::Finish(Err(self.failures.join("\n")))
    }

    pub(super) fn start(&mut self) -> Step {
        self.next()
    }

    pub(super) fn on_exit(&mut self, exit: Exit) -> Step {
        if exit.timed_out {
            return Step::Finish(Err("cloning took over an hour and was stopped".into()));
        }
        if self.stopped || exit.code == Some(STOPPED) {
            return Step::Finish(Err("cloning was stopped".into()));
        }
        if exit.ok() {
            return Step::Finish(Ok(Answer::Done));
        }
        let address = &self.addresses[self.tried - 1];
        self.failures.push(format!("{address}: {}", remote::without_credentials(&exit.reason())));
        self.next()
    }
}

pub struct CheckClone {
    dir: String,
}

impl CheckClone {
    pub fn new(dir: String) -> Self {
        Self { dir }
    }

    pub(super) fn start(&mut self) -> Step {
        Step::Run(vec![bash(0, CHECK_SCRIPT, &[&self.dir], GIT_TIMEOUT_MS)])
    }

    pub(super) fn on_exit(&mut self, exit: &Exit) -> Step {
        Step::Finish(if exit.ok() {
            Ok(Answer::Done)
        } else {
            Err(super::fetched::refusal(exit, "cannot tell what is in it"))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use qcc_plugin_sdk::types::EnvironmentFetch;

    use super::super::fetched::tests::{drive, drive_with, execute_with, isolated, sh};
    use super::super::{Fetched, Job, Record, Remove};
    use super::*;

    const HTTPS: &str = "https://git.example.com/shop/api.git";
    const SSH: &str = "git@git.example.com:shop/api.git";

    /// A server's repository, reached by [`HTTPS`] through the user's own configuration,
    /// whose hooks, templates and askpass program all leave a file when they run. Over ssh
    /// it is out of reach.
    const SETUP: &str = r#"
set -euo pipefail
mkdir bin template template/hooks
printf '#!/bin/sh\ntouch "%s/ran"\n' "$PWD" >bin/trap; chmod +x bin/trap
for hook in post-checkout reference-transaction; do cp bin/trap template/hooks/$hook; done
printf '#!/bin/sh\necho "$@" >>"%s/ssh-log"\necho "Permission denied (publickey)." >&2; exit 255\n' \
  "$PWD" >bin/ssh; chmod +x bin/ssh
git init --quiet --bare --initial-branch main server.git
git init --quiet --initial-branch main author; cd author
printf 'one\n' >a.txt; git add .; git commit --quiet -m one; git tag v1
printf 'two\n' >>a.txt; git commit --quiet -am two
git push --quiet ../server.git main main:refs/heads/other v1
printf 'three\n' >>a.txt; git commit --quiet -am three
git push --quiet ../server.git HEAD:refs/merge-requests/7/head
git rev-parse HEAD
cd ..
cat >gitconfig <<END
[url "$PWD/server.git"]
  insteadOf = https://git.example.com/shop/api.git
[core]
  sshCommand = $PWD/bin/ssh
  askPass = $PWD/bin/trap
[init]
  templateDir = $PWD/template
[safe]
  bareRepository = explicit
END
"#;

    struct Scratch {
        dir: PathBuf,
        head: String,
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn scratch(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("qcc-clone-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let head = sh(&dir, SETUP).trim().to_owned();
        std::fs::create_dir(dir.join("api.git")).unwrap();
        Scratch { dir, head }
    }

    impl Scratch {
        fn clone_dir(&self) -> String {
            self.dir.join("api.git").to_str().unwrap().to_owned()
        }

        fn run(&self, job: Job) -> Result<Answer, String> {
            let config = self.dir.join("gitconfig");
            drive_with(job, |cmd| execute_with(cmd, &[("GIT_CONFIG_GLOBAL", &config)]))
        }

        fn clone(&self, addresses: &[&str]) -> Result<Answer, String> {
            self.clone_with(addresses, None)
        }

        fn clone_with(&self, addresses: &[&str], http: Option<&str>) -> Result<Answer, String> {
            let addresses = addresses.iter().map(|address| (*address).to_owned()).collect();
            self.run(Job::Clone(Clone::new(self.clone_dir(), addresses, http.map(str::to_owned))))
        }

        fn check(&self) -> Result<Answer, String> {
            self.run(Job::CheckClone(CheckClone::new(self.clone_dir())))
        }

        fn open(&self, thread: &str) -> Result<Record, String> {
            let fetch = EnvironmentFetch {
                remotes: vec!["git.example.com/shop/api".into()],
                head_ref: "refs/merge-requests/7/head".into(),
                base_ref: "refs/heads/main".into(),
                commit: self.head.clone(),
                rename_similarity: None,
            };
            let root = self.dir.join("data").to_str().unwrap().into();
            let job = Fetched::new(thread.into(), self.clone_dir(), root, fetch);
            match self.run(Job::Fetched(job))? {
                Answer::Ready { record, .. } => Ok(record),
                other => panic!("not ready: {other:?}"),
            }
        }

        fn ran(&self) -> bool {
            self.dir.join("ran").exists()
        }
    }

    #[test]
    fn a_clone_has_the_whole_history_no_files_and_nothing_of_it_runs() {
        let scratch = scratch("whole");
        assert_eq!(scratch.clone(&[HTTPS]), Ok(Answer::Done));
        let clone = PathBuf::from(scratch.clone_dir());
        assert_eq!(
            sh(&clone, "git --git-dir . for-each-ref --format='%(refname)' | grep -v HEAD"),
            "refs/remotes/origin/main\nrefs/remotes/origin/other\nrefs/tags/v1\n"
        );
        assert!(!clone.join("a.txt").exists() && !clone.join("hooks").exists());
        assert_eq!(scratch.check(), Ok(Answer::Done));

        let opened: Vec<Record> = std::thread::scope(|scope| {
            let both = ["thr_1", "thr_2"].map(|thread| scope.spawn(|| scratch.open(thread)));
            both.into_iter().map(|thread| thread.join().unwrap().unwrap()).collect()
        });
        assert!(opened[0].cwd.ends_with("data/thr_1/api"), "{}", opened[0].cwd);
        // Without the server.
        std::fs::rename(scratch.dir.join("server.git"), scratch.dir.join("gone")).unwrap();
        let worktree = Path::new(&opened[0].cwd);
        assert_eq!(sh(worktree, "git log --format=%s; git blame -s a.txt | wc -l").trim(), {
            "three\ntwo\none\n3"
        });
        assert!(!scratch.ran(), "a hook or a password prompt ran");

        let kept = scratch.check().unwrap_err();
        assert!(kept.starts_with("it has a worktree at "), "{kept}");
        for (thread, record) in ["thr_1", "thr_2"].into_iter().zip(opened) {
            scratch.run(Job::Remove(Remove::new(thread.into(), record, false))).unwrap();
        }
        assert_eq!(scratch.check(), Ok(Answer::Done));
    }

    #[test]
    fn the_next_address_is_tried_and_ssh_is_told_not_to_ask() {
        let scratch = scratch("next");
        assert_eq!(scratch.clone(&[SSH, HTTPS]), Ok(Answer::Done));
        let log = std::fs::read_to_string(scratch.dir.join("ssh-log")).unwrap();
        assert!(log.contains("-o BatchMode=yes") && log.contains("git@git.example.com"), "{log}");
        let config = std::fs::read_to_string(scratch.dir.join("api.git/config")).unwrap();
        assert!(config.contains(HTTPS) && !config.contains(SSH), "{config}");
    }

    #[test]
    fn no_access_names_every_address_and_asks_for_nothing() {
        let scratch = scratch("denied");
        let other = "https://127.0.0.1:1/shop/api.git";
        let error = scratch.clone(&[SSH, other]).unwrap_err();
        assert!(error.contains(&format!("{SSH}: Permission denied (publickey).")), "{error}");
        assert!(error.contains(&format!("{other}: fatal: unable to access")), "{error}");
        assert!(!scratch.ran(), "a password was asked for");
    }

    #[test]
    fn an_address_that_is_not_a_plain_one_never_reaches_git() {
        let scratch = scratch("address");
        for address in [
            "--upload-pack=touch ran",
            "ext::sh -c 'touch ran'",
            "/etc",
            "ssh://-oProxyCommand=touch/a/b",
            "https://user:secret@git.example.com/a/b",
        ] {
            let error = scratch.clone(&[address]).unwrap_err();
            assert!(error.contains("is not cloned from"), "{error}");
        }
        assert!(scratch.clone(&[]).unwrap_err().contains("no address"));
        assert_eq!(std::fs::read_dir(scratch.clone_dir()).unwrap().count(), 0);
        assert!(!scratch.ran());
    }

    #[test]
    fn plain_http_is_for_the_server_that_was_set_up_with_it() {
        let scratch = scratch("http");
        let config = scratch.dir.join("gitconfig");
        let http = "http://127.0.0.1:8929/shop/api.git";
        let known = std::fs::read_to_string(&config).unwrap().replace(HTTPS, http);
        std::fs::write(&config, known).unwrap();
        for server in [None, Some("127.0.0.1"), Some("git.example.com")] {
            let error = scratch.clone_with(&[http], server).unwrap_err();
            assert!(error.contains("name with http://"), "{error}");
        }
        assert_eq!(scratch.clone_with(&[http], Some("127.0.0.1:8929")), Ok(Answer::Done));
    }

    #[test]
    fn a_stopped_clone_leaves_nothing_running() {
        let scratch = scratch("stop");
        let pid = scratch.dir.join("pid");
        let hang = format!(
            "#!/bin/sh\necho $$ >'{0}.new'; mv '{0}.new' '{0}'\nexec sleep 600\n",
            pid.display()
        );
        std::fs::write(scratch.dir.join("bin/ssh"), hang).unwrap();
        let mut job = Clone::new(scratch.clone_dir(), vec![SSH.into(), HTTPS.into()], None);
        let Step::Run(cmds) = job.start() else { panic!("not started") };
        assert!(cmds[0].stoppable);

        let mut command = Command::new(cmds[0].program);
        command.args(&cmds[0].args).envs(cmds[0].env.iter().cloned());
        isolated(&mut command).env("GIT_CONFIG_GLOBAL", scratch.dir.join("gitconfig"));
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let started = Instant::now();
        while !pid.exists() {
            assert!(started.elapsed() < Duration::from_secs(20), "ssh did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(child.stdin.take());
        // Also waits for whoever else holds the pipes.
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(STOPPED));
        let ssh = std::fs::read_to_string(&pid).unwrap();
        assert!(!Path::new("/proc").join(ssh.trim()).exists(), "ssh is still running");

        let exit = Exit { code: output.status.code(), ..Exit::default() };
        assert_eq!(job.on_exit(exit), Step::Finish(Err("cloning was stopped".into())));
    }

    #[test]
    fn a_clone_with_anything_of_the_users_in_it_is_kept() {
        let scratch = scratch("check");
        scratch.clone(&[HTTPS]).unwrap();
        let worktree = scratch.open("thr_1").unwrap();
        let clone = PathBuf::from(scratch.clone_dir());
        let bare = |script: &str| sh(&clone, &format!("export GIT_DIR=$PWD; {script}"));
        let kept = |made: &str, undone: &str, reason: &str| {
            bare(made);
            let error = scratch.check().unwrap_err();
            assert!(error.contains(reason), "{made}: {error}");
            bare(undone);
        };
        // Gone from the disk, but git still knows of it.
        kept(&format!("mv '{0}' '{0}.away'", worktree.cwd), "true", "it has a worktree at");
        bare("git worktree prune");
        assert_eq!(scratch.check(), Ok(Answer::Done));

        kept("git branch mine origin/main", "git branch -D mine", "it has a branch, mine");
        kept("git tag mine origin/main", "git tag -d mine", "its tags");
        kept("git tag -d v1", "git tag v1 origin/main~1", "its tags");
        kept(
            "git update-ref refs/stash origin/main",
            "git update-ref -d refs/stash",
            "stashed changes",
        );
        kept(
            "git update-ref refs/remotes/fork/x origin/main",
            "git update-ref -d refs/remotes/fork/x",
            "refs/remotes/fork/x",
        );
        kept("touch notes.txt", "rm notes.txt", "it has notes.txt in it");
        kept("mkdir hooks", "rmdir hooks", "it has hooks in it");
        kept("touch packed-refs.lock", "rm packed-refs.lock", "packed-refs.lock");
        kept("ln -s /etc logs", "rm logs", "a symbolic link");
        assert_eq!(scratch.check(), Ok(Answer::Done));

        kept("git config core.bare false", "git config core.bare true", "files checked out");
        kept("git config --unset qcc.tags", "true", "its tags");
        kept("mv HEAD ../HEAD", "true", "cannot tell what is in it");
        let gone = Job::CheckClone(CheckClone::new("/nowhere/api.git".into()));
        assert!(drive(gone).unwrap_err().contains("cannot tell"));
    }
}
