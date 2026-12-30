//! The patch of the new files of a worktree, all from one `git diff`.

use super::{Cmd, DIFF_LIMIT, GIT_TIMEOUT_MS};

/// Up to this many new files each takes a command of its own, which is faster: about 1 ms a
/// file, while [`command`] costs as much as some 11 of them in a repository of 600 files,
/// and more in a larger one, whose index it copies. Hence the margin above 11.
pub(super) const ONE_BY_ONE_UP_TO: usize = 15;

/// The patch of the new files `$3...` of the worktree `$1`, cut after `$2` bytes, as
/// `git diff --no-index -- /dev/null <file>` tells each of them. Git otherwise diffs only
/// what it knows of, so they are added with intent to add to a copy of the index; the copy
/// keeps the index's time, see [`super::CHECKPOINT_SCRIPT`]. Adding writes the empty blob,
/// which goes to a temporary object directory in front of the repository's own. Killing this
/// script would leave git running and the directory behind, so it stops once standard input
/// ends.
const SCRIPT: &str = r#"
set -o pipefail
dir=$1; limit=$2; shift 2
files=()
for file; do
  # A folder has no patch: a nested repository is listed as one, and `--no-index` follows a
  # link to one. A file may also be gone by now.
  [ ! -d "$dir/$file" ] && { [ -L "$dir/$file" ] || [ -f "$dir/$file" ]; } && files+=("$file")
done
[ "${#files[@]}" -gt 0 ] || exit 0
tmp=$(mktemp -d) || exit; trap 'rm -rf "$tmp"' EXIT
paths=$(git -C "$dir" rev-parse --path-format=absolute --git-path index --git-path objects) || exit
index=${paths%$'\n'*}; objects=${paths##*$'\n'}
mkdir -p "$tmp/objects/info" && printf '%s\n' "$objects" >"$tmp/objects/info/alternates" || exit
if [ -f "$index" ]; then cp -p "$index" "$tmp/index" || exit; fi
# What `--no-index` calls the two sides under this setting.
prefixes=()
if [ "$(git -C "$dir" config --type=bool diff.mnemonicPrefix)" = true ] &&
  [ "$(git -C "$dir" config --type=bool diff.noPrefix)" != true ]; then
  prefixes=(--src-prefix=1/ --dst-prefix=2/)
fi
export GIT_INDEX_FILE="$tmp/index" GIT_OBJECT_DIRECTORY="$tmp/objects" GIT_LITERAL_PATHSPECS=1
# A new file has the mode and the name it has on disk, whatever these settings say; with
# `core.ignorecase` git would file it under a tracked folder spelled another way.
on_disk=(-c core.filemode=true -c core.ignorecase=false)
diff_new() {
  git -C "$dir" "${on_disk[@]}" -c core.splitIndex=false -c core.hooksPath=/dev/null \
    add --intent-to-add --sparse -- "${files[@]}" || return
  git -C "$dir" "${on_disk[@]}" -c diff.autoRefreshIndex=false diff --no-color --no-ext-diff \
    --no-renames --diff-filter=A -O/dev/null ${prefixes[@]+"${prefixes[@]}"} -- "${files[@]}" |
    head -c "$limit"
  return "${PIPESTATUS[0]}"
}
exec 3<&0 </dev/null
set -m
diff_new 3<&- &
work=$!
{
  while read -r -n 1 -u 3 _; do :; done
  kill -KILL -- "-$work"
} >/dev/null 2>&1 &
watch=$!
exec 3<&-
wait "$work"; code=$?
kill -KILL -- "-$watch" 2>/dev/null
exit "$code"
"#;

/// Prints what [`SCRIPT`] says of `files`, paths as `git ls-files --others` lists them.
/// It fails as a whole when git cannot read one of them.
pub(super) fn command(tag: u32, worktree: &str, files: &[String]) -> Cmd {
    // One byte past the limit tells that there is more.
    let limit = DIFF_LIMIT + 1;
    let mut args = vec!["-c".to_owned(), SCRIPT.to_owned(), "qcc".to_owned()];
    args.extend([worktree.to_owned(), limit.to_string()]);
    args.extend_from_slice(files);
    Cmd {
        tag,
        program: "bash",
        args,
        cwd: None,
        env: vec![("LC_ALL".to_owned(), "C".to_owned())],
        limit,
        timeout_ms: GIT_TIMEOUT_MS,
        lock: None,
        workload: false,
        stoppable: true,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use qcc_plugin_sdk::types::ChangeScope;

    use super::super::fetched::tests::{drive_with, execute, execute_with, isolated, sh};
    use super::super::{Answer, Diff, Exit, Job, Record, diff};
    use super::*;

    /// `count` new files that sort after those the tests name in Latin letters.
    fn files_script(count: usize) -> String {
        format!("for i in $(seq -w {count}); do echo $i >zz-$i; done")
    }

    /// A worktree with one commit, as the plugin makes them: its index is not in `.git`.
    struct Repo {
        dir: PathBuf,
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const SETUP: &str = r#"
set -euo pipefail
git init --quiet --initial-branch main app; cd app
mkdir was_dir; echo one >was_dir/one; echo file >was_file
printf 'kept\n' >tracked.txt; echo gone >gone.txt
git add -A; git commit --quiet -m one
git worktree add --quiet -b work ../wt
"#;

    /// Everything a new file may be, and tracked changes beside them.
    const FILES: &str = r#"
set -euo pipefail
echo more >>tracked.txt; rm gone.txt
rm -r was_dir; echo now a file >was_dir
rm was_file; mkdir was_file; echo inside >was_file/in
printf 'hello\n' >a.txt; : >empty; printf 'a\0b' >bin; printf 'no end' >noeol
printf '#!/bin/sh\n' >run.sh; chmod +x run.sh
ln -s a.txt link; ln -s nowhere dangling; ln -s was_file folder_link
printf 'n\n' >'sp ace'; printf 'q\n' >'qu"ote'; printf 'n\n' >$'new\nline'; printf 't\n' >$'ta\tb'
printf 'b\n' >'back\slash'; printf 'u\n' >'юникод имя'
printf 'g\n' >':(glob)x'; printf 'e\n' >':!x'; printf 'd\n' >-x; printf 's\n' >'*'
printf 'a\r\nb\r\n' >crlf.txt; printf 'a\r\nb\n' >mixed.txt; printf 'func f() {\n}\n' >code.go
mkdir a; echo 1 >a/b; echo 2 >a-b; echo 3 >a0
echo '*.log' >.gitignore; echo ignored >x.log
git init --quiet nested; echo z >nested/z; git -C nested add z; git -C nested commit --quiet -m z
git init --quiet nested-empty
"#;

    impl Repo {
        /// With the new files of `script` and enough beside them to go in one command.
        fn new(name: &str, script: &str) -> Self {
            let repo = Self::only(name, script);
            repo.sh(&files_script(ONE_BY_ONE_UP_TO + 1));
            repo
        }

        fn only(name: &str, script: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("qcc-new-files-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("tmp")).unwrap();
            let repo = Self { dir: dir.canonicalize().unwrap() };
            sh(&repo.dir, SETUP);
            repo.sh(script);
            repo
        }

        fn worktree(&self) -> PathBuf {
            self.dir.join("wt")
        }

        /// Where the script is to make its temporary directory.
        fn tmp(&self) -> PathBuf {
            self.dir.join("tmp")
        }

        fn sh(&self, script: &str) -> String {
            sh(&self.worktree(), script)
        }

        fn record(&self) -> Record {
            let dir = self.worktree().to_str().unwrap().to_owned();
            Record {
                toplevel: dir.clone(),
                worktree: dir.clone(),
                cwd: dir,
                branch: "work".into(),
                base: "HEAD".into(),
                placed: false,
                named: false,
                reused: false,
                fetched: None,
                similarity: None,
                before: Vec::new(),
            }
        }

        fn job(&self) -> Job {
            Job::Diff(Diff::new(self.record(), Vec::new(), ChangeScope::All))
        }

        fn run(&self, cmd: &Cmd) -> Exit {
            execute_with(cmd, &[("TMPDIR", &self.tmp())])
        }

        fn left_behind(&self) -> Vec<PathBuf> {
            std::fs::read_dir(self.tmp()).unwrap().map(|entry| entry.unwrap().path()).collect()
        }

        /// The diff, and how the commands of the new files ended: the one for all of them,
        /// then how many ran for one file each.
        fn diff(&self) -> (String, bool, Vec<Option<i32>>, usize) {
            self.diff_with(|cmd| self.run(cmd))
        }

        fn diff_with(&self, run: impl Fn(&Cmd) -> Exit) -> (String, bool, Vec<Option<i32>>, usize) {
            let together = RefCell::new(Vec::new());
            let alone = RefCell::new(0);
            let answer = drive_with(self.job(), |cmd| {
                let exit = run(cmd);
                match cmd.tag {
                    diff::NEW_FILES => together.borrow_mut().push(exit.code),
                    diff::NEW_FILE => *alone.borrow_mut() += 1,
                    _ => {}
                }
                exit
            });
            let Ok(Answer::Diff { diff, truncated }) = answer else { panic!("{answer:?}") };
            (diff, truncated, together.into_inner(), alone.into_inner())
        }

        /// The diff as one command for each new file tells it.
        fn one_by_one(&self) -> (String, bool) {
            let refused = |cmd: &Cmd| {
                if cmd.tag == diff::NEW_FILES {
                    return Exit { code: Some(1), ..Exit::default() };
                }
                execute(cmd)
            };
            let (diff, truncated, _, alone) = self.diff_with(refused);
            assert!(alone > 0 || truncated, "nothing was compared with");
            (diff, truncated)
        }

        /// One command for all the new files says what one for each would.
        fn agrees(&self, context: &str) -> (String, bool) {
            let (diff, truncated, together, alone) = self.diff();
            assert_eq!((together.len(), alone), (1, 0), "{context}");
            assert_eq!((diff.clone(), truncated), self.one_by_one(), "{context}");
            assert_eq!(self.left_behind(), Vec::<PathBuf>::new(), "{context}");
            (diff, truncated)
        }
    }

    #[test]
    fn all_new_files_at_once_read_as_each_against_nothing() {
        let repo = Repo::new("alike", FILES);
        let (diff, truncated) = repo.agrees("as it is");
        assert!(!truncated);
        for told in [
            "+++ b/a.txt",
            "diff --git a/empty b/empty\nnew file",
            "Binary files /dev/null and b/bin differ",
            "new file mode 100755",
            "new file mode 120000",
            "+++ \"b/new\\nline\"",
            "+++ b/:(glob)x",
            "+++ b/-x",
            "+++ b/was_dir",
            "+++ b/was_file/in",
            "-gone",
        ] {
            assert!(diff.contains(told), "{told:?} is not in {diff}");
        }
        assert!(!diff.contains("nested") && !diff.contains("x.log"), "{diff}");
    }

    #[test]
    fn the_settings_of_the_user_show_in_both_ways_alike() {
        let settings = [
            "git config diff.mnemonicPrefix true",
            "git config diff.mnemonicPrefix true; git config diff.noprefix true",
            "git config diff.srcPrefix old/; git config diff.dstPrefix new/",
            "git config core.filemode false",
            "git config core.symlinks false",
            "git config core.quotePath false; git config core.abbrev 12",
            "git config core.autocrlf true; git config core.safecrlf true",
            "git config core.autocrlf input",
            "printf '*.txt text eol=crlf\\n*.go -diff\\n' >.gitattributes",
            "git config filter.up.clean 'tr a-z A-Z'; echo '*.txt filter=up' >.gitattributes",
            "git config diff.up.textconv 'tr a-z A-Z <'; echo '*.txt diff=up' >.gitattributes",
            "printf '*.go\\n*.txt\\n' >../order; git config diff.orderFile \"$PWD/../order\"",
            "git config core.splitIndex true; git update-index --split-index",
            "git config core.bigFileThreshold 3",
            "rm \"$(git rev-parse --git-path index)\"",
            "git sparse-checkout set --cone kept",
            "mkdir Cased cased; echo 1 >Cased/x; git add Cased; echo 2 >cased/y
             git config core.ignorecase true",
        ];
        for (number, setting) in settings.iter().enumerate() {
            let repo = Repo::new(&format!("setting-{number}"), FILES);
            repo.sh(setting);
            repo.agrees(setting);
        }
    }

    #[test]
    fn only_more_than_a_few_new_files_go_in_one_command() {
        let repo = Repo::only("few", &files_script(ONE_BY_ONE_UP_TO));
        let (few, truncated, together, alone) = repo.diff();
        assert_eq!((truncated, together, alone), (false, vec![], ONE_BY_ONE_UP_TO));

        repo.sh("echo more >zzz");
        let (more, truncated) = repo.agrees("one file past those that go one by one");
        assert!(!truncated && more.starts_with(&few) && more.contains("+++ b/zzz"), "{more}");
    }

    #[test]
    fn a_patch_past_the_limit_is_cut_where_it_was() {
        // The second file crosses the limit in the middle of letters of two bytes.
        let repo = Repo::new(
            "large",
            "echo more >>tracked.txt
             for name in a b c d; do yes юникод | head -n 60000 >$name; done",
        );
        let (diff, truncated) = repo.agrees("several files");
        assert!(truncated);
        assert!(diff.len() <= DIFF_LIMIT && diff.len() > DIFF_LIMIT - 4, "{}", diff.len());

        let repo = Repo::new("huge", "yes | head -n 2000000 >a; echo b >b");
        let (diff, truncated) = repo.agrees("one huge file");
        assert!(truncated && diff.len() == DIFF_LIMIT);
    }

    #[test]
    fn the_repository_is_left_as_it_was() {
        let repo = Repo::new("untouched", FILES);
        repo.sh("git config core.splitIndex true; git update-index --split-index");
        repo.sh("printf '#!/bin/sh\\ntouch hook-ran\\n' >../app/.git/hooks/post-index-change
                 chmod +x ../app/.git/hooks/post-index-change");
        // Somebody else's: the user's index is not to be locked.
        repo.sh("touch \"$(git rev-parse --git-path index.lock)\"");
        // Git marks a shared index as used whenever it reads it, so its time may move.
        let state = || {
            let script = "find app wt ! -name 'sharedindex.*' -printf '%p %y %m %s %T@\\n' | sort
                          find app -name 'sharedindex.*' -exec sha256sum {} + | sort";
            sh(&repo.dir, script)
        };
        let files = repo.sh("git ls-files -z --others --exclude-standard");
        let files: Vec<_> = files.split_terminator('\0').map(str::to_owned).collect();
        let before = state();

        let exit = repo.run(&command(diff::NEW_FILES, &repo.record().worktree, &files));

        assert_eq!(exit.code, Some(0), "{}", exit.stderr);
        assert!(!exit.stdout.is_empty());
        assert_eq!(state(), before);
        assert_eq!(repo.left_behind(), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_file_git_cannot_read_fails_alone() {
        let repo = Repo::new("unreadable", "echo a >a; echo b >b.no; echo c >c");
        repo.sh("git config filter.no.clean false; git config filter.no.required true
                 echo '*.no filter=no' >.gitattributes");
        let (diff, truncated, together, alone) = repo.diff();
        // a, b.no, c and .gitattributes, and those every repository of these tests gets.
        assert_eq!((together, alone), (vec![Some(128)], 4 + ONE_BY_ONE_UP_TO + 1));
        assert_eq!((diff.clone(), truncated), repo.one_by_one());
        assert!(diff.contains("+++ b/a") && diff.contains("+++ b/c") && !diff.contains("b.no b/"));
        assert_eq!(repo.left_behind(), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_file_gone_since_it_was_listed_is_left_out() {
        let repo = Repo::new("gone", "echo a >a; echo b >b; echo c >c");
        let (diff, truncated, together, alone) = repo.diff_with(|cmd| {
            if cmd.tag == diff::NEW_FILES {
                std::fs::remove_file(repo.worktree().join("b")).unwrap();
            }
            repo.run(cmd)
        });
        assert_eq!((truncated, together, alone), (false, vec![Some(0)], 0));
        assert!(diff.contains("+++ b/a") && diff.contains("+++ b/c") && !diff.contains("a/b b/b"));
    }

    #[test]
    fn closing_its_input_stops_git_and_removes_what_it_made() {
        let repo = Repo::new("stopped", "echo a >a; echo b >b");
        repo.sh("git config filter.slow.clean 'echo $$ >../pid; exec sleep 60'
                 echo '* filter=slow' >.git-attributes; git config core.attributesFile \"$PWD/.git-attributes\"");
        let cmd = command(diff::NEW_FILES, &repo.record().worktree, &["a".into(), "b".into()]);
        let mut process = Command::new(cmd.program);
        isolated(&mut process).args(&cmd.args).env("TMPDIR", repo.tmp());
        let mut child = process.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let within = |what: &str, done: &mut dyn FnMut() -> bool| {
            let start = Instant::now();
            while !done() {
                assert!(start.elapsed() < Duration::from_secs(20), "{what}");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let pid = repo.dir.join("pid");
        let read = || std::fs::read_to_string(&pid).unwrap_or_default();
        within("the filter did not start", &mut || read().ends_with('\n'));
        assert_eq!(repo.left_behind().len(), 1);

        drop(child.stdin.take());

        within("the script did not end", &mut || child.try_wait().unwrap().is_some());
        assert_eq!(repo.left_behind(), Vec::<PathBuf>::new());
        // Gone, or not reaped yet by whoever took it over.
        let stat = Path::new("/proc").join(read().trim()).join("stat");
        within("git's filter still runs", &mut || {
            std::fs::read_to_string(&stat).map_or(true, |stat| stat.contains(") Z "))
        });
    }
}
