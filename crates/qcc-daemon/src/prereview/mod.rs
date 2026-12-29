//! What a pre-review of a change came to: the report the agent wrote ([`report`]), put on
//! the lines of the change ([`place`]) and matched with what earlier ones found.

mod check;
pub(crate) mod code;
mod place;
mod report;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use qcc_domain::{
    ChangeKind, ChangedFile, CodePlace, Finding, PrereviewReport, QuotedLine, Severity, Touched,
};

pub(crate) use check::{
    CHECK_FENCE, KnownThread, Settled, SettledCheck, WrittenCheck, files_to_place, read_check,
    settle_check,
};
pub(crate) use report::{FENCE, Written, read};

use report::WrittenFinding;

/// The change a report is about, and what was found in it before.
pub(crate) struct Read<'a> {
    /// The directory with the change.
    pub root: &'a Path,
    pub head: String,
    pub changed: &'a Changed,
    /// Whole files of the change with a finding in them, as a diff.
    pub diff: &'a str,
    pub earlier: &'a [Finding],
    pub discussions: &'a [Discussed],
    /// What the ids of the findings nobody knew begin with.
    pub run: String,
    pub now: u64,
}

/// A discussion the agent was told of.
#[derive(Debug, Clone)]
pub(crate) struct Discussed {
    pub id: String,
    /// The names of its file.
    pub paths: Vec<String>,
    /// The finding it is one thread with already.
    pub finding: Option<String>,
}

/// The files the change edits, as `thread.changes` names them.
#[derive(Default)]
pub(crate) struct Changed {
    files: HashMap<String, ChangedFile>,
    /// Where a file was that moved, to where it is.
    moved: HashMap<String, String>,
}

impl Changed {
    pub fn of(files: Vec<ChangedFile>) -> Self {
        let moved = files.iter().filter_map(ChangedFile::moved);
        let moved = moved.map(|file| (file.old_path, file.path)).collect();
        Self { files: files.into_iter().map(|file| (file.path.clone(), file)).collect(), moved }
    }

    /// Only their names are known.
    pub fn named(paths: Vec<String>) -> Self {
        let file = |path| ChangedFile {
            path,
            old_path: None,
            kind: ChangeKind::Modified,
            additions: None,
            deletions: None,
        };
        Self::of(paths.into_iter().map(file).collect())
    }

    fn contains(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }
}

/// The files the report has findings in, by every name they may have in the change.
pub(crate) fn files_named(written: &Written, root: &Path) -> Vec<String> {
    let named = written.findings.iter().filter(|finding| finding.lines.is_some());
    files_of(named.filter_map(|finding| finding.file.as_deref()), root)
}

fn files_of<'a>(names: impl Iterator<Item = &'a str>, root: &Path) -> Vec<String> {
    let named = names.filter_map(|name| place::relative(root, name));
    let mut files: Vec<String> =
        named.flat_map(|path| bare(&path).map(str::to_owned).into_iter().chain([path])).collect();
    files.sort();
    files.dedup();
    files
}

/// A name taken from a diff, without the side in front of it.
fn bare(path: &str) -> Option<&str> {
    path.strip_prefix("a/").or(path.strip_prefix("b/"))
}

struct Known {
    path: String,
    /// Named by where the file was before the change.
    before: bool,
}

/// The file an agent means by `name`.
fn known_path(name: &str, root: &Path, changed: &Changed) -> Option<Known> {
    let path = place::relative(root, name)?;
    let known = |path: &str| {
        if changed.contains(path) || place::is_file(root, path) {
            return Some(Known { path: path.to_owned(), before: false });
        }
        let now = changed.moved.get(path)?;
        Some(Known { path: now.clone(), before: true })
    };
    known(&path).or_else(|| known(bare(&path)?))
}

pub(crate) fn settle(written: Written, read: &Read<'_>) -> PrereviewReport {
    let Read { root, changed, .. } = read;
    let files = place::lines_of_files(read.diff);
    let mut taken = HashSet::new();
    let mut joined = HashSet::new();
    let mut next = 0;
    let mut findings = Vec::new();
    for finding in written.findings {
        let mut settled = placed(&finding, read, &files);
        let discussed = finding.discussion.as_deref();
        let discussed =
            discussed.and_then(|id| discussed_as(id, settled.place.as_ref(), read.discussions));
        let of_discussion = discussed.and_then(|discussed| discussed.finding.as_ref());
        let of_discussion = of_discussion
            .filter(|id| !taken.contains(*id) && read.earlier.iter().any(|known| known.id == **id));
        let same = of_discussion.cloned();
        settled.id = match same.or_else(|| same_as(&finding, &settled, read.earlier, &taken)) {
            Some(id) => id,
            None => {
                next += 1;
                format!("{}-{next}", read.run)
            }
        };
        let before = read.earlier.iter().find(|known| known.id == settled.id);
        // Two findings are two threads, so only one of them has the discussion.
        let free = |discussed: &&Discussed| {
            discussed.finding.as_ref().is_none_or(|id| *id == settled.id)
                && !joined.contains(&discussed.id)
        };
        settled.discussion = discussed
            .filter(free)
            .map(|discussed| discussed.id.clone())
            .or_else(|| before?.discussion.clone().filter(|id| !joined.contains(id)));
        joined.extend(settled.discussion.clone());
        taken.insert(settled.id.clone());
        findings.push(settled);
    }
    findings.sort_by_key(|finding: &Finding| finding.severity);
    let touches = written.touches.into_iter().map(|(name, what)| {
        let known = known_path(&name, root, changed);
        Touched {
            changed: known.as_ref().is_some_and(|known| changed.contains(&known.path)),
            found: known.is_some(),
            path: known.map_or(name, |known| known.path),
            what,
        }
    });
    PrereviewReport {
        head: read.head.clone(),
        at: read.now,
        summary: written.summary,
        touches: touches.collect(),
        findings,
        fine: written.fine,
        unchecked: written.unchecked,
    }
}

/// The finding as it is shown, but for its id and its discussion.
fn placed(
    finding: &WrittenFinding,
    read: &Read<'_>,
    files: &HashMap<String, Vec<QuotedLine>>,
) -> Finding {
    let Read { root, changed, .. } = read;
    let known = finding.file.as_deref().and_then(|name| known_path(name, root, changed));
    let outside = known.as_ref().is_some_and(|known| !changed.contains(&known.path));
    let place = known.zip(finding.lines);
    let place =
        place.and_then(|(known, lines)| place_of(&known, lines, finding.before, read, files));
    Finding {
        id: String::new(),
        discussion: None,
        outside: outside && place.is_some(),
        said: if place.is_none() { finding.said.clone() } else { None },
        place,
        title: finding.title.clone(),
        text: finding.text.clone(),
        severity: finding.severity,
        kind: finding.kind.clone(),
        seen: finding.seen,
    }
}

fn place_of(
    Known { path, before }: &Known,
    lines: (u32, u32),
    named_before: bool,
    Read { root, changed, .. }: &Read<'_>,
    files: &HashMap<String, Vec<QuotedLine>>,
) -> Option<CodePlace> {
    let file = changed.files.get(path);
    // The diff has no lines of a file the change leaves alone or only moves.
    let place = if file.is_none_or(ChangedFile::only_moved) {
        place::place(path, &place::lines_of_file(root, path)?, lines, false)
    } else {
        in_diff(path, files.get(path)?, lines, named_before || *before)
    };
    Some(CodePlace { old_path: file.and_then(|file| file.old_path.clone()), ..place? })
}

/// A file the change adds or deletes has only one side, whichever was named.
fn in_diff(path: &str, lines: &[QuotedLine], named: (u32, u32), before: bool) -> Option<CodePlace> {
    let has =
        |before: bool| lines.iter().any(|line| if before { line.old } else { line.new }.is_some());
    place::place(path, lines, named, if has(before) { before } else { !before })
}

/// The earlier finding this one is again. The agent is asked to say so; where it does not,
/// the same code and much the same words tell.
fn same_as(
    written: &WrittenFinding,
    finding: &Finding,
    earlier: &[Finding],
    taken: &HashSet<String>,
) -> Option<String> {
    let free = || earlier.iter().filter(|known| !taken.contains(&known.id));
    let named = free().find(|known| {
        let elsewhere = finding.place.as_ref().zip(known.place.as_ref());
        // A finding put aside by mistake is never seen again, so a claim that cannot be
        // right is not believed.
        written.same_as.as_ref() == Some(&known.id) && elsewhere.is_none_or(|(a, b)| a.same_file(b))
    });
    let alike = || {
        free().find(|known| {
            let words = likeness(&finding.title, &known.title);
            match (&finding.place, &known.place) {
                (Some(now), Some(then)) => {
                    now.same_file(then)
                        && overlap(now, then)
                        && (words >= 0.5 || (words >= 0.25 && finding.kind == known.kind))
                }
                (None, None) => words >= 0.6 && finding.said == known.said,
                _ => false,
            }
        })
    };
    named.or_else(alike).map(|known| known.id.clone())
}

/// The discussion an agent means by `id`, which it may have cut short. One about another
/// file is not believed: a finding in it would not be looked at where it stands.
fn discussed_as<'a>(
    id: &str,
    place: Option<&CodePlace>,
    known: &'a [Discussed],
) -> Option<&'a Discussed> {
    let id = id.trim_end_matches('…');
    let whole = known.iter().find(|known| known.id == id);
    let mut begins = known.iter().filter(|known| id.len() >= 8 && known.id.starts_with(id));
    let found = whole.or_else(|| begins.next().filter(|_| begins.next().is_none()))?;
    let there = |place: &CodePlace| {
        found.paths.is_empty()
            || found.paths.contains(&place.path)
            || place.old_path.as_ref().is_some_and(|old| found.paths.contains(old))
    };
    place.is_none_or(there).then_some(found)
}

fn overlap(a: &CodePlace, b: &CodePlace) -> bool {
    let texts = |place: &CodePlace| -> HashSet<String> {
        let texts = place.lines.iter().map(|line| line.text.trim().to_owned());
        texts.filter(|text| text.len() > 1).collect()
    };
    let (a, b) = (texts(a), texts(b));
    let common = a.intersection(&b).count();
    common > 0 && common * 2 >= a.len().min(b.len())
}

/// How many of the words of the two are in both, from 0 to 1.
fn likeness(a: &str, b: &str) -> f64 {
    let words = |text: &str| -> HashSet<String> {
        let words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
        words.filter(|word| word.chars().count() > 2).map(str::to_lowercase).collect()
    };
    let (a, b) = (words(a), words(b));
    let common = a.intersection(&b).count();
    let all = a.len() + b.len() - common;
    if all == 0 { 0.0 } else { common as f64 / all as f64 }
}

/// What a pre-review came to, in a line for a notification.
pub(crate) fn outcome(report: &PrereviewReport, dismissed: impl Fn(&str) -> bool) -> String {
    let left: Vec<_> = report.findings.iter().filter(|found| !dismissed(&found.id)).collect();
    let serious = left.iter().filter(|finding| finding.severity == Severity::High).count();
    match (left.len(), serious) {
        (0, _) => "the pre-review found nothing to look at".into(),
        (1, 0) => "the pre-review has 1 finding".into(),
        (count, 0) => format!("the pre-review has {count} findings"),
        (1, _) => "the pre-review has 1 finding, a serious one".into(),
        (count, serious) => format!("the pre-review has {count} findings, {serious} serious"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,3 @@
 fn get() {
-    lock();
+    refresh();
 }
";

    struct Change {
        dir: tempfile::TempDir,
        changed: Changed,
        discussions: Vec<Discussed>,
    }

    impl Change {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(dir.path().join("src")).unwrap();
            std::fs::write(dir.path().join("src/a.rs"), "fn get() {\n    refresh();\n}\n").unwrap();
            std::fs::write(dir.path().join("src/user.rs"), "a::get();\n").unwrap();
            let changed = Changed::named(vec!["src/a.rs".into()]);
            Self { dir, changed, discussions: Vec::new() }
        }

        fn settled(&self, findings: &str, run: u32, earlier: &[Finding]) -> Vec<Finding> {
            self.report(&format!("{{\"findings\": [{findings}]}}"), run, earlier).findings
        }

        fn report(&self, json: &str, run: u32, earlier: &[Finding]) -> PrereviewReport {
            let written = read(&[format!("```{FENCE}\n{json}\n```")]).unwrap();
            settle(
                written,
                &Read {
                    root: self.dir.path(),
                    head: "abc".into(),
                    changed: &self.changed,
                    diff: DIFF,
                    earlier,
                    discussions: &self.discussions,
                    run: run.to_string(),
                    now: 7,
                },
            )
        }
    }

    fn finding(title: &str, file: &str, lines: u32, more: &str) -> String {
        format!("{{\"title\": \"{title}\", \"file\": \"{file}\", \"lines\": {lines}{more}}}")
    }

    #[test]
    fn findings_stand_on_the_lines_of_the_change_the_most_serious_first() {
        let change = Change::new();
        let found = change.settled(
            &[
                finding("Unused", "b/src/a.rs", 2, ", \"severity\": \"low\""),
                finding("The lock is gone", "./src/a.rs", 2, ", \"side\": \"old\""),
                finding("Caller races", "src/user.rs", 1, ", \"severity\": \"high\""),
            ]
            .join(","),
            1,
            &[],
        );
        let texts: Vec<_> = found
            .iter()
            .map(|f| (f.id.as_str(), f.place.as_ref().unwrap().lines[0].text.trim(), f.outside))
            .collect();
        assert_eq!(
            texts,
            [("1-3", "a::get();", true), ("1-2", "lock();", false), ("1-1", "refresh();", false)]
        );
    }

    fn moved(old_path: &str, path: &str, lines: u32) -> ChangedFile {
        ChangedFile {
            path: path.into(),
            old_path: Some(old_path.into()),
            kind: ChangeKind::Modified,
            additions: Some(lines),
            deletions: Some(lines),
        }
    }

    #[test]
    fn a_finding_may_name_a_moved_file_by_either_path() {
        let mut change = Change::new();
        change.changed = Changed::of(vec![moved("lib/get.rs", "src/a.rs", 1)]);
        let found = change.settled(
            &[finding("Gone", "a/lib/get.rs", 2, ""), finding("Slow", "src/a.rs", 2, "")].join(","),
            1,
            &[],
        );
        let places: Vec<_> = found
            .iter()
            .map(|found| found.place.as_ref().unwrap())
            .map(|at| (at.path.as_str(), at.old_path.as_deref(), at.lines[0].text.trim()))
            .collect();
        // What is said of the old name is about the file as it was.
        assert_eq!(
            places,
            [
                ("src/a.rs", Some("lib/get.rs"), "lock();"),
                ("src/a.rs", Some("lib/get.rs"), "refresh();"),
            ]
        );
        assert!(found.iter().all(|finding| !finding.outside));
    }

    #[test]
    fn a_finding_in_a_file_that_only_moved_is_on_its_own_lines() {
        let mut change = Change::new();
        change.changed = Changed::of(vec![moved("lib/user.rs", "src/user.rs", 0)]);
        for name in ["lib/user.rs", "src/user.rs"] {
            let found = &change.settled(&finding("Racy", name, 1, ""), 1, &[])[0];
            let place = found.place.as_ref().unwrap();
            assert_eq!(place.path, "src/user.rs", "{name}");
            assert_eq!(place.old_path.as_deref(), Some("lib/user.rs"), "{name}");
            assert_eq!(place.lines[0].text, "a::get();", "{name}");
            assert!(!found.outside, "{name}");
        }
    }

    #[test]
    fn a_finding_is_the_same_after_its_file_moved() {
        let mut change = Change::new();
        change.changed = Changed::named(vec!["lib/get.rs".into()]);
        std::fs::create_dir_all(change.dir.path().join("lib")).unwrap();
        let mut first =
            change.settled(&finding("Threads refresh at once", "src/a.rs", 2, ""), 1, &[]);
        let place = first[0].place.as_mut().unwrap();
        place.path = "lib/get.rs".into();
        change.changed = Changed::of(vec![moved("lib/get.rs", "src/a.rs", 1)]);
        let again =
            change.settled(&finding("Threads refresh at once", "src/a.rs", 2, ""), 2, &first);
        assert_eq!(again[0].id, "1-1");
    }

    #[test]
    fn a_finding_whose_lines_are_not_there_is_kept_with_what_was_said() {
        let change = Change::new();
        let found = change.settled(
            &[finding("a", "src/a.rs", 90, ""), finding("b", "src/nowhere.rs", 1, "")].join(","),
            1,
            &[],
        );
        assert!(found.iter().all(|finding| finding.place.is_none() && !finding.outside));
        assert_eq!(found[0].said.as_deref(), Some("src/a.rs:90"));
        assert_eq!(found[1].said.as_deref(), Some("src/nowhere.rs:1"));
    }

    #[test]
    fn a_finding_joins_the_discussion_that_says_it_already() {
        let mut change = Change::new();
        let discussed = |id: &str, path: &str, finding: Option<&str>| Discussed {
            id: id.into(),
            paths: vec![path.into()],
            finding: finding.map(str::to_owned),
        };
        change.discussions =
            vec![discussed("0123456789ab", "src/a.rs", None), discussed("ffff", "src/b.rs", None)];
        let of = |id: &str| format!(", \"discussion\": \"{id}\"");
        let found = change.settled(
            &[
                finding("a", "src/a.rs", 2, &of("0123456789…")),
                finding("Unrelated words", "src/a.rs", 1, &of("0123456789ab")),
                finding("c", "src/a.rs", 3, &of("ffff")),
                finding("d", "src/user.rs", 1, &of("nowhere")),
            ]
            .join(","),
            1,
            &[],
        );
        let joined: Vec<_> = found.iter().map(|f| f.discussion.as_deref()).collect();
        assert_eq!(joined, [Some("0123456789ab"), None, None, None]);

        // Its own comment began the discussion: it is the finding from before.
        let earlier = [Finding { id: "1-9".into(), title: "x".into(), ..found[1].clone() }];
        change.discussions = vec![discussed("ffff", "src/a.rs", Some("1-9"))];
        let again = change.settled(&finding("Said anew", "src/a.rs", 2, &of("ffff")), 2, &earlier);
        assert_eq!((again[0].id.as_str(), again[0].discussion.as_deref()), ("1-9", Some("ffff")));
    }

    #[test]
    fn the_same_finding_keeps_its_name_in_the_next_run() {
        let change = Change::new();
        let kind = ", \"kind\": \"bug\"";
        let first = change.settled(
            &[
                finding("Two threads refresh at once", "src/a.rs", 2, kind),
                finding("Callers are not tested", "src/user.rs", 1, ""),
            ]
            .join(","),
            1,
            &[],
        );
        let ids = |found: &[Finding]| found.iter().map(|f| f.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&first), ["1-1", "1-2"]);

        let again = |finding: String| ids(&change.settled(&finding, 2, &first))[0].clone();
        assert_eq!(again(finding("Racy", "src/a.rs", 1, ", \"same_as\": \"1-1\"")), "1-1");
        assert_eq!(again(finding("Threads may refresh twice", "src/a.rs", 2, kind)), "1-1");
        assert_eq!(again(finding("Name says little", "src/a.rs", 2, kind)), "2-1");
        // Not the code the earlier one was about.
        assert_eq!(again(finding("Racy", "src/user.rs", 1, ", \"same_as\": \"1-1\"")), "2-1");
        // One finding is only one of the two that claim it.
        let both = [
            finding("Racy", "src/a.rs", 2, ", \"same_as\": \"1-1\""),
            finding("Racy too", "src/a.rs", 2, ", \"same_as\": \"1-1\""),
        ];
        assert_eq!(ids(&change.settled(&both.join(","), 2, &first)), ["1-1", "2-1"]);
    }

    #[test]
    fn what_is_touched_is_told_from_what_is_changed() {
        let change = Change::new();
        let report = change.report(
            r#"{"findings": [], "touches": ["src/user.rs: calls get()", {"file": "src/a.rs"},
                {"file": "the billing service", "what": "gets fewer calls"}]}"#,
            1,
            &[],
        );
        let touched: Vec<_> =
            report.touches.iter().map(|t| (t.path.as_str(), t.changed, t.found)).collect();
        assert_eq!(
            touched,
            [
                ("src/user.rs", false, true),
                ("src/a.rs", true, true),
                ("the billing service", false, false)
            ]
        );
    }

    #[test]
    fn a_notification_counts_what_is_left_to_look_at() {
        let change = Change::new();
        let severe = finding("a", "src/a.rs", 2, ", \"severity\": \"high\"");
        let report =
            change.report(&format!("{{\"findings\": [{severe}, {{\"title\": \"b\"}}]}}"), 1, &[]);
        assert_eq!(outcome(&report, |_| false), "the pre-review has 2 findings, 1 serious");
        assert_eq!(outcome(&report, |id| id == "1-1"), "the pre-review has 1 finding");
        assert_eq!(outcome(&report, |_| true), "the pre-review found nothing to look at");
    }
}
