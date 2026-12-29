//! What an agent says of the threads of a review it compared with the code, and the new
//! problems it found on the way: read as loosely as a report is, put on the lines of the
//! change, and told from what was known.

use std::collections::HashSet;
use std::path::Path;

use qcc_domain::{CheckVerdict, CodePlace, Finding};
use serde_json::{Map, Value};

use super::report::{
    LIST_MAX, Named, TEXT_MAX_CHARS, Unread, WrittenFinding, clipped, field, finding, named,
    read_block, text, texts,
};
use super::{Read, discussed_as, files_of, known_path, place, place_of, placed, same_as};

/// The word after the fence of the block.
pub(crate) const CHECK_FENCE: &str = "qcc-check";
/// A few lines show what the agent went by; a whole function hides it.
const SHOWN_LINES: usize = 12;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct WrittenCheck {
    pub threads: Vec<WrittenVerdict>,
    pub findings: Vec<WrittenFinding>,
    pub unchecked: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WrittenVerdict {
    /// As the agent was told it: `T3`.
    pub id: String,
    /// `None`: it could not tell.
    pub verdict: Option<CheckVerdict>,
    pub why: String,
    pub(super) at: Named,
}

/// The answer in `messages`, the latest first.
pub(crate) fn read_check(messages: &[String]) -> Result<WrittenCheck, Unread> {
    read_block(messages, CHECK_FENCE, &["threads"], |value| {
        let answer = value.as_object().ok_or("its report is not a JSON object")?;
        let threads = match field(answer, &["threads", "checks"]) {
            Some(Value::Array(threads)) => threads.as_slice(),
            Some(_) => return Err("the threads in its report are not a list".into()),
            // It may have been asked about new problems only.
            None if answer.contains_key("findings") => &[],
            None => return Err("its report has no list of threads".into()),
        };
        let findings = match field(answer, &["findings", "issues"]) {
            Some(Value::Array(findings)) => findings.as_slice(),
            Some(_) => return Err("the findings in its report are not a list".into()),
            None => &[],
        };
        Ok(WrittenCheck {
            threads: threads.iter().filter_map(Value::as_object).filter_map(verdict).collect(),
            findings: findings.iter().filter_map(finding).take(LIST_MAX).collect(),
            unchecked: texts(field(answer, &["unchecked", "not_checked"])),
        })
    })
}

fn verdict(object: &Map<String, Value>) -> Option<WrittenVerdict> {
    let id = text(object, &["id", "thread"]).trim_matches(['`', '"']).to_uppercase();
    let word = text(object, &["verdict", "status", "state"]).to_lowercase();
    let word = word.replace(['-', ' '], "_");
    let verdict = match word.as_str() {
        "relevant" | "still_relevant" | "open" | "not_fixed" => Some(CheckVerdict::Relevant),
        "looks_fixed" | "fixed" | "resolved" => Some(CheckVerdict::LooksFixed),
        "not_relevant" | "irrelevant" | "obsolete" | "wrong" => Some(CheckVerdict::NotRelevant),
        _ => None,
    };
    let why = clipped(text(object, &["why", "text", "reason", "explanation"]), TEXT_MAX_CHARS);
    // Without either there is nothing to show.
    let says = verdict.is_some() || !why.is_empty();
    (!id.is_empty() && says).then(|| WrittenVerdict { id, verdict, why, at: named(object) })
}

/// A thread the agent was told of by a name of its own.
#[derive(Debug, Clone)]
pub(crate) struct KnownThread {
    /// What is known of it is kept under this.
    pub key: String,
    pub place: Option<CodePlace>,
    /// `Finding::id`.
    pub finding: Option<String>,
    /// `ReviewDiscussion::id`.
    pub discussion: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct Settled {
    /// By [`KnownThread::key`].
    pub checks: Vec<(String, SettledCheck)>,
    /// Problems nobody knew, or knew and put aside so long ago that no thread is left.
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SettledCheck {
    pub verdict: Option<CheckVerdict>,
    pub text: String,
    pub place: Option<CodePlace>,
}

pub(crate) fn files_to_place(written: &WrittenCheck, root: &Path) -> Vec<String> {
    let checked = written.threads.iter().map(|one| (&one.at.file, one.at.lines));
    let found = written.findings.iter().map(|one| (&one.file, one.lines));
    let named = checked.chain(found).filter(|(_, lines)| lines.is_some());
    files_of(named.filter_map(|(file, _)| file.as_deref()), root)
}

/// `threads`: `T1` the first. Of them `asked` were to be checked; what is said of another is
/// not believed, and neither is a thread nobody told the agent of.
pub(crate) fn settle_check(
    written: WrittenCheck,
    threads: &[KnownThread],
    asked: usize,
    read: &Read<'_>,
) -> Settled {
    let files = place::lines_of_files(read.diff);
    let by_name = |name: &str| {
        let number: usize = name.trim().trim_start_matches(['T', 't', '#']).parse().ok()?;
        threads.get(number.checked_sub(1)?).map(|known| (number - 1, known))
    };
    let mut checks: Vec<(String, SettledCheck)> = Vec::new();
    for WrittenVerdict { id, verdict, why, at } in written.threads {
        let Some((_, thread)) = by_name(&id).filter(|(index, _)| *index < asked) else { continue };
        if checks.iter().any(|(key, _)| *key == thread.key) {
            continue;
        }
        let file = at.file.as_deref().and_then(|name| known_path(name, read.root, read.changed));
        let place = file.zip(at.lines);
        let place = place.and_then(|(file, lines)| place_of(&file, lines, at.before, read, &files));
        let check = SettledCheck { verdict, text: why, place: place.map(shortened) };
        checks.push((thread.key.clone(), check));
    }

    let mut settled = Settled { checks, findings: Vec::new() };
    let (mut taken, mut joined) = (HashSet::new(), HashSet::new());
    for one in &written.findings {
        let mut finding = placed(one, read, &files);
        let discussed = one.discussion.as_deref();
        let discussed =
            discussed.and_then(|id| discussed_as(id, finding.place.as_ref(), read.discussions));
        // A claim that cannot be right is not believed: the problem would be seen nowhere.
        let is_there = |known: &&KnownThread| {
            let elsewhere = finding.place.as_ref().zip(known.place.as_ref());
            // A file that is gone may have been renamed since, which nothing here tells of.
            elsewhere.is_none_or(|(a, b)| a.same_file(b) || !read.root.join(&b.path).exists())
        };
        let named = one.same_as.as_deref().and_then(by_name).map(|(_, known)| known);
        let of_finding = |id: &String| threads.iter().find(|t| t.finding.as_ref() == Some(id));
        let again = same_as(one, &finding, read.earlier, &taken);
        let known = named
            .filter(is_there)
            .or_else(|| {
                threads.iter().find(|t| {
                    t.discussion.is_some() && t.discussion.as_ref() == discussed.map(|d| &d.id)
                })
            })
            .or_else(|| again.as_ref().and_then(of_finding));
        if let Some(known) = known {
            repeat(&mut settled.checks, known, finding);
            continue;
        }
        finding.id =
            again.unwrap_or_else(|| format!("{}-{}", read.run, settled.findings.len() + 1));
        taken.insert(finding.id.clone());
        finding.discussion = discussed
            .map(|discussed| discussed.id.clone())
            .filter(|discussion| joined.insert(discussion.clone()));
        settled.findings.push(finding);
    }
    settled.findings.sort_by_key(|finding| finding.severity);
    settled
}

/// The problem is there, whatever the agent said of its thread.
fn repeat(checks: &mut Vec<(String, SettledCheck)>, known: &KnownThread, finding: Finding) {
    let said = checks.iter().position(|(key, _)| *key == known.key);
    if said.is_some_and(|at| checks[at].1.verdict == Some(CheckVerdict::Relevant)) {
        return;
    }
    let text = [finding.title, finding.text];
    let text = text.into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n\n");
    let place = finding.place.map(shortened);
    let check = SettledCheck { verdict: Some(CheckVerdict::Relevant), text, place };
    match said {
        Some(at) => checks[at].1 = check,
        None => checks.push((known.key.clone(), check)),
    }
}

fn shortened(mut place: CodePlace) -> CodePlace {
    if place.lines.len() > SHOWN_LINES {
        place.after =
            place.lines.split_off(SHOWN_LINES).into_iter().map(|line| line.text).collect();
        place.after.truncate(3);
    }
    place
}

#[cfg(test)]
mod tests {
    use qcc_domain::Severity;

    use super::super::{Changed, Discussed};
    use super::*;

    const DIFF: &str = "\
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,4 @@
 fn get() {
-    lock();
+    check(left);
+    refresh();
 }
";

    fn answer(json: &str) -> WrittenCheck {
        read_check(&[format!("Done.\n\n```{CHECK_FENCE}\n{json}\n```")]).unwrap()
    }

    fn known(key: &str, finding: Option<&str>, path: Option<&str>) -> KnownThread {
        let place = path.map(|path| CodePlace {
            path: path.into(),
            old_path: None,
            lines: Vec::new(),
            before: Vec::new(),
            after: Vec::new(),
            selected: None,
        });
        KnownThread { key: key.into(), place, finding: finding.map(Into::into), discussion: None }
    }

    fn settled(json: &str, threads: &[KnownThread], asked: usize, earlier: &[Finding]) -> Settled {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("other.rs"), "").unwrap();
        let changed = Changed::named(vec!["src/a.rs".into()]);
        let discussions: Vec<Discussed> = Vec::new();
        let read = Read {
            root: dir.path(),
            head: "abc".into(),
            changed: &changed,
            diff: DIFF,
            earlier,
            discussions: &discussions,
            run: "c1".into(),
            now: 7,
        };
        settle_check(answer(json), threads, asked, &read)
    }

    #[test]
    fn a_verdict_goes_to_its_thread_with_the_lines_it_was_reached_by() {
        let threads = [known("finding:1-1", Some("1-1"), None), known("discussion:d", None, None)];
        let settled = settled(
            r#"{"threads": [
                {"id": "T1", "verdict": "looks_fixed", "why": "It checks now.", "file": "src/a.rs", "lines": "2"},
                {"id": "t2", "verdict": "unsure", "why": "Cannot tell."},
                {"id": "T9", "verdict": "relevant", "why": "Of no thread."}
            ]}"#,
            &threads,
            2,
            &[],
        );
        let [(first, fixed), (second, unsure)] = settled.checks.as_slice() else {
            panic!("{settled:?}")
        };
        assert_eq!((first.as_str(), second.as_str()), ("finding:1-1", "discussion:d"));
        assert_eq!(fixed.verdict, Some(CheckVerdict::LooksFixed));
        assert_eq!(fixed.place.as_ref().unwrap().lines[0].text, "    check(left);");
        assert_eq!((unsure.verdict, unsure.text.as_str()), (None, "Cannot tell."));
    }

    #[test]
    fn a_thread_named_only_to_be_known_gets_no_verdict() {
        let threads = [known("finding:1-1", Some("1-1"), None), known("finding:1-2", None, None)];
        let json = r#"{"threads": [{"id": "T2", "verdict": "looks_fixed", "why": "x"}]}"#;
        assert!(settled(json, &threads, 1, &[]).checks.is_empty());
    }

    fn found(id: &str, title: &str) -> Finding {
        Finding {
            id: id.into(),
            title: title.into(),
            text: String::new(),
            severity: Severity::High,
            kind: "bug".into(),
            seen: true,
            place: None,
            outside: false,
            said: None,
            discussion: None,
        }
    }

    #[test]
    fn a_problem_that_is_known_goes_to_its_thread_and_another_becomes_one() {
        let threads = [
            known("finding:1-1", Some("1-1"), Some("src/a.rs")),
            known("question:q", None, Some("other.rs")),
            known("finding:1-3", None, Some("src/before.rs")),
        ];
        let settled = settled(
            r#"{"threads": [{"id": "T1", "verdict": "looks_fixed", "why": "x"}], "findings": [
                {"title": "Still no lock", "file": "src/a.rs", "lines": "3", "same_as": "T1"},
                {"title": "Refreshes twice", "file": "src/a.rs", "lines": "3", "severity": "low", "same_as": "T2"},
                {"title": "Nobody waits", "file": "src/a.rs", "lines": "4", "same_as": "T3"},
                {"title": "No limit to it", "text": "Why.", "file": "src/a.rs", "lines": "2", "severity": "high"}
            ]}"#,
            &threads,
            1,
            &[found("1-1", "No lock")],
        );
        let [(key, check), (moved, _)] = settled.checks.as_slice() else { panic!("{settled:?}") };
        assert_eq!((key.as_str(), check.verdict), ("finding:1-1", Some(CheckVerdict::Relevant)));
        assert_eq!(check.text, "Still no lock");
        assert_eq!(moved, "finding:1-3");
        // One said to be of a thread about another file is a problem of its own.
        let new: Vec<_> =
            settled.findings.iter().map(|f| (f.id.as_str(), f.title.as_str())).collect();
        assert_eq!(new, [("c1-2", "No limit to it"), ("c1-1", "Refreshes twice")]);
    }

    #[test]
    fn a_problem_put_aside_long_ago_comes_back_by_its_old_name() {
        let old = found("1-4", "Nobody limits the retries here");
        let json = r#"{"threads": [], "findings": [{"title": "Nobody limits the retries here"}]}"#;
        let settled = settled(json, &[], 0, &[old]);
        assert_eq!(settled.findings[0].id, "1-4");
    }

    #[test]
    fn an_answer_without_threads_is_none() {
        let read = |message: &str| read_check(&[message.to_owned()]).map_err(|e| e.problem);
        assert!(read("All is well.").is_err());
        assert!(read("```qcc-check\n{\"threads\": 3}\n```").unwrap_err().contains("not a list"));
        assert!(
            read("```qcc-check\n{\"threads\": [{\"id\": \"T1\"").unwrap_err().contains("cut off")
        );
        assert!(read("```json\n{\"threads\": []}\n```").is_ok());
        assert!(read("```qcc-check\n{\"findings\": []}\n```").is_ok());
    }
}
