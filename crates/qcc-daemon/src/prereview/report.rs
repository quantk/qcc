//! Reads the report of a pre-review out of what the agent said. The agent is asked for one
//! block of JSON, and models keep to that loosely: a comma too many, a line break inside a
//! string, `high` written as `critical`. All that is taken as it was meant. Only an answer
//! without the block, or one cut off in the middle of it, is no report.

use qcc_domain::Severity;
use serde_json::{Map, Value};

/// The word after the fence of the block.
pub(crate) const FENCE: &str = "qcc-review";

pub(super) const TEXT_MAX_CHARS: usize = 12_000;
const TITLE_MAX_CHARS: usize = 300;
pub(super) const LIST_MAX: usize = 300;

/// A report as the agent wrote it: where its findings are is not looked up yet.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Written {
    pub summary: String,
    /// A path, and how the change is felt there.
    pub touches: Vec<(String, String)>,
    pub findings: Vec<WrittenFinding>,
    pub fine: Vec<String>,
    pub unchecked: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WrittenFinding {
    pub title: String,
    pub text: String,
    pub severity: Severity,
    pub kind: String,
    pub seen: bool,
    pub file: Option<String>,
    /// First and last, from 1.
    pub lines: Option<(u32, u32)>,
    /// The lines are of the file as it was before the change.
    pub before: bool,
    /// Where it is, in the agent's own words.
    pub said: Option<String>,
    /// The finding of an earlier pre-review it says this is.
    pub same_as: Option<String>,
    /// The discussion on the code host it says this belongs to.
    pub discussion: Option<String>,
}

/// Why there is no report, and in which of the messages: the one with the latest try at
/// it, or the latest one.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unread {
    pub problem: String,
    pub message: usize,
}

/// The report in `messages`, the latest first.
pub(crate) fn read(messages: &[String]) -> Result<Written, Unread> {
    read_block(messages, FENCE, &["summary", "unchecked"], written)
}

/// What `parse` makes of the block named `fence`. One under another name counts if it has a
/// field of `ours`.
pub(super) fn read_block<T>(
    messages: &[String],
    fence: &str,
    ours: &[&str],
    parse: impl Fn(&Value) -> Result<T, String>,
) -> Result<T, Unread> {
    let mut unread = None;
    for (index, message) in messages.iter().enumerate() {
        match in_message(message, fence, ours, &parse) {
            Ok(Some(report)) => return Ok(report),
            Ok(None) => {}
            Err(problem) => {
                unread.get_or_insert(Unread { problem, message: index });
            }
        }
    }
    let problem = || "it has no report in the form qcc reads".into();
    Err(unread.unwrap_or_else(|| Unread { problem: problem(), message: 0 }))
}

fn in_message<T>(
    message: &str,
    fence: &str,
    ours: &[&str],
    parse: impl Fn(&Value) -> Result<T, String>,
) -> Result<Option<T>, String> {
    let mut problem = None;
    for start in blocks(message, fence).into_iter().rev() {
        match value_at(&message[start..]).and_then(|value| parse(&value)) {
            Ok(report) => return Ok(Some(report)),
            Err(error) => {
                problem.get_or_insert(error);
            }
        }
    }
    if let Some(problem) = problem {
        return Err(problem);
    }
    // The block under another name, or without a fence at all.
    let mut starts = blocks(message, "json");
    starts.extend(blocks(message, ""));
    starts.extend(message.starts_with('{').then_some(0));
    let found = starts.into_iter().rev().find_map(|start| {
        let value = value_at(&message[start..]).ok()?;
        let ours = ours.iter().any(|name| value.get(name).is_some());
        parse(&value).ok().filter(|_| ours)
    });
    Ok(found)
}

/// Where the contents of the fenced blocks named `name` start.
fn blocks(message: &str, name: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut at = 0;
    for line in message.split_inclusive('\n') {
        at += line.len();
        let line = line.trim();
        let fence = line.trim_start_matches(['`', '~']);
        if line.len() - fence.len() >= 3 && fence.trim().eq_ignore_ascii_case(name) {
            starts.push(at);
        }
    }
    starts
}

/// The first JSON object of `text`. What follows it is left alone, so it does not matter
/// whether the block was closed, nor whether a string in it holds a fence.
fn value_at(text: &str) -> Result<Value, String> {
    let Some(start) = text.find('{') else { return Err("its report is empty".into()) };
    let text = &text[start..];
    let first = |text: &str| serde_json::Deserializer::from_str(text).into_iter::<Value>().next();
    match first(text) {
        Some(Ok(value)) => Ok(value),
        Some(Err(error)) => match first(&mended(text)) {
            Some(Ok(value)) => Ok(value),
            Some(Err(error)) if error.is_eof() => Err("its report is cut off".into()),
            _ => Err(format!("its report is not valid JSON: {error}")),
        },
        None => Err("its report is empty".into()),
    }
}

/// JSON without the slips that leave no doubt about what was meant: line breaks and lone
/// backslashes in strings, and commas after the last entry.
fn mended(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                out.push(c);
            }
            '\\' if quoted => {
                let next = chars.peek().copied();
                let escape = match next {
                    Some('u') => {
                        let digits: Vec<char> = chars.clone().skip(1).take(4).collect();
                        digits.len() == 4 && digits.iter().all(char::is_ascii_hexdigit)
                    }
                    next => next.is_some_and(|next| "\"\\/bfnrt".contains(next)),
                };
                out.push('\\');
                if escape {
                    out.extend(chars.next());
                } else {
                    out.push('\\');
                }
            }
            '\n' if quoted => out.push_str("\\n"),
            '\r' if quoted => {}
            '\t' if quoted => out.push_str("\\t"),
            ',' if !quoted => {
                let next = chars.clone().find(|c| !c.is_whitespace());
                if !matches!(next, Some(']' | '}')) {
                    out.push(c);
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn written(value: &Value) -> Result<Written, String> {
    let report = value.as_object().ok_or("its report is not a JSON object")?;
    // Without the list there is no telling an agent that found nothing from one that
    // answered something else.
    let findings = match field(report, &["findings", "issues"]) {
        Some(Value::Array(findings)) => findings,
        Some(_) => return Err("the findings in its report are not a list".into()),
        None => return Err("its report has no list of findings".into()),
    };
    let touches = list(field(report, &["touches", "affects", "touched"]));
    Ok(Written {
        summary: clipped(texts(field(report, &["summary", "what"])).join("\n\n"), TEXT_MAX_CHARS),
        touches: touches.into_iter().filter_map(touch).take(LIST_MAX).collect(),
        findings: findings.iter().filter_map(finding).take(LIST_MAX).collect(),
        fine: texts(field(report, &["fine", "looks_fine", "ok"])),
        unchecked: texts(field(report, &["unchecked", "not_checked"])),
    })
}

pub(super) fn field<'a>(object: &'a Map<String, Value>, names: &[&str]) -> Option<&'a Value> {
    names.iter().find_map(|name| object.get(*name)).filter(|value| !value.is_null())
}

fn list(value: Option<&Value>) -> Vec<&Value> {
    match value {
        Some(Value::Array(values)) => values.iter().collect(),
        Some(value) => vec![value],
        None => Vec::new(),
    }
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_owned(),
        Value::Null => String::new(),
        Value::Object(object) => {
            let known = object.values().filter_map(Value::as_str).map(str::trim);
            known.filter(|text| !text.is_empty()).collect::<Vec<_>>().join(": ")
        }
        other => other.to_string(),
    }
}

pub(super) fn texts(value: Option<&Value>) -> Vec<String> {
    let texts = list(value).into_iter().map(plain).filter(|text| !text.is_empty());
    texts.take(LIST_MAX).map(|text| clipped(text, TEXT_MAX_CHARS)).collect()
}

pub(super) fn text(object: &Map<String, Value>, names: &[&str]) -> String {
    field(object, names).map(plain).unwrap_or_default()
}

pub(super) fn clipped(text: String, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

fn touch(value: &Value) -> Option<(String, String)> {
    let (path, what) = match value {
        Value::Object(object) => {
            let path = text(object, &["file", "path", "name"]);
            (path, text(object, &["what", "how", "why", "text", "description"]))
        }
        value => match plain(value).split_once(": ") {
            Some((path, what)) => (path.to_owned(), what.trim().to_owned()),
            None => (plain(value), String::new()),
        },
    };
    let path = path.trim_matches('`').to_owned();
    (!path.is_empty() || !what.is_empty()).then(|| (path, clipped(what, TEXT_MAX_CHARS)))
}

pub(super) fn finding(value: &Value) -> Option<WrittenFinding> {
    let Value::Object(object) = value else {
        let text = plain(value);
        let title = first_line(&text);
        return (!title.is_empty()).then(|| WrittenFinding {
            text: if title == text { String::new() } else { clipped(text, TEXT_MAX_CHARS) },
            title,
            severity: Severity::Medium,
            kind: String::new(),
            seen: false,
            file: None,
            lines: None,
            before: false,
            said: None,
            same_as: None,
            discussion: None,
        });
    };
    let mut body = text(object, &["text", "description", "explanation", "details", "body"]);
    let mut title = text(object, &["title", "name", "headline", "summary"]);
    if title.is_empty() && body.is_empty() {
        body = value.to_string();
    }
    if title.is_empty() {
        title = first_line(&body);
        if title == body {
            body = String::new();
        }
    }

    let Named { file, lines, before, said } = named(object);
    Some(WrittenFinding {
        title: clipped(title, TITLE_MAX_CHARS),
        text: clipped(body, TEXT_MAX_CHARS),
        severity: severity(&text(object, &["severity", "importance", "priority", "level"])),
        kind: clipped(text(object, &["kind", "type", "category"]).to_lowercase(), 40),
        seen: field(object, &["seen", "confirmed", "verified"]).is_some_and(yes),
        file,
        lines,
        before,
        said,
        same_as: Some(text(object, &["same_as"])).filter(|id| !id.is_empty()),
        discussion: Some(text(object, &["discussion"])).filter(|id| !id.is_empty()),
    })
}

/// The place an entry names.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Named {
    pub file: Option<String>,
    pub lines: Option<(u32, u32)>,
    pub before: bool,
    pub said: Option<String>,
}

pub(super) fn named(object: &Map<String, Value>) -> Named {
    let named = text(object, &["file", "path"]);
    let named = named.trim_matches('`');
    let (file, in_name) = split_lines(named);
    let place = field(object, &["lines", "line", "range"]);
    let ends = (field(object, &["start_line"]), field(object, &["end_line"]));
    let lines = match (place, ends) {
        (Some(place), _) => numbers(place),
        (None, (Some(start), end)) => {
            hull(numbers(start).into_iter().chain(end.and_then(numbers)).flat_map(|(a, b)| [a, b]))
        }
        (None, (None, _)) => in_name,
    };
    let said = match place.map(plain_lines).filter(|lines| !lines.is_empty()) {
        Some(lines) if file.is_empty() => format!("lines {lines}"),
        Some(lines) => format!("{file}:{lines}"),
        None => named.to_owned(),
    };
    let side = text(object, &["side"]).to_lowercase();
    Named {
        file: (!file.is_empty()).then(|| file.to_owned()),
        lines,
        before: ["old", "before", "left", "removed", "deleted", "base"].contains(&side.as_str()),
        said: (!said.is_empty()).then(|| clipped(said, TITLE_MAX_CHARS)),
    }
}

fn first_line(text: &str) -> String {
    clipped(text.lines().next().unwrap_or("").trim().to_owned(), TITLE_MAX_CHARS)
}

fn yes(value: &Value) -> bool {
    match value {
        Value::Bool(seen) => *seen,
        value => {
            let word = plain(value).to_lowercase();
            ["true", "yes", "seen", "confirmed", "verified", "code"]
                .iter()
                .any(|yes| word.starts_with(yes))
        }
    }
}

fn severity(word: &str) -> Severity {
    let word = word.to_lowercase();
    let is = |words: &[&str]| words.iter().any(|known| word.contains(known));
    if is(&["high", "critical", "blocker", "major", "severe", "serious", "error", "p0", "p1"]) {
        Severity::High
    } else if is(&["low", "minor", "nit", "trivial", "info", "suggestion", "p3", "p4"]) {
        Severity::Low
    } else {
        Severity::Medium
    }
}

fn hull(numbers: impl Iterator<Item = u32>) -> Option<(u32, u32)> {
    numbers.filter(|number| *number > 0).fold(None, |hull, number| match hull {
        None => Some((number, number)),
        Some((from, to)) => Some((number.min(from), number.max(to))),
    })
}

/// The lines meant by `44`, `"44-48"`, `"L44–L48"`, `[44, 48]` or `{"start": 44, "end": 48}`.
fn numbers(value: &Value) -> Option<(u32, u32)> {
    let all = match value {
        Value::Number(number) => number.as_u64().and_then(|n| u32::try_from(n).ok()).into_iter(),
        Value::String(text) => {
            let numbers = text.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok());
            return hull(numbers);
        }
        Value::Array(values) => {
            return hull(values.iter().filter_map(numbers).flat_map(|(from, to)| [from, to]));
        }
        Value::Object(object) => {
            return hull(object.values().filter_map(numbers).flat_map(|(from, to)| [from, to]));
        }
        _ => None.into_iter(),
    };
    hull(all)
}

fn plain_lines(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_owned(),
        value => match numbers(value) {
            Some((from, to)) if from == to => from.to_string(),
            Some((from, to)) => format!("{from}-{to}"),
            None => String::new(),
        },
    }
}

/// `src/a.rs:44-48` taken apart. A path may have a colon of its own.
fn split_lines(name: &str) -> (&str, Option<(u32, u32)>) {
    let Some((path, lines)) = name.rsplit_once([':', '#']) else { return (name, None) };
    let only_lines = lines.starts_with(|c: char| c.is_ascii_digit() || c == 'L')
        && lines.chars().all(|c| c.is_ascii_digit() || "L-–—, ".contains(c));
    match numbers(&Value::from(lines)).filter(|_| only_lines) {
        // `src/a.rs:44:7` names a column too.
        Some(column) => match split_lines(path) {
            (path, Some(line)) => (path, Some(line)),
            (path, None) => (path, Some(column)),
        },
        None => (name, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(message: &str) -> Result<Written, Unread> {
        read(&[message.to_owned()])
    }

    fn only(finding: &str) -> WrittenFinding {
        let message = format!("```qcc-review\n{{\"findings\": [{finding}]}}\n```");
        let mut findings = one(&message).unwrap().findings;
        assert_eq!(findings.len(), 1);
        findings.remove(0)
    }

    const REPORT: &str = r#"{
        "summary": "Takes the lock out.",
        "touches": [{"file": "sync/worker.py", "what": "calls get() too"}],
        "findings": [{
            "title": "Two threads refresh at once", "text": "Both call `get()`.",
            "file": "auth/tokens.py", "lines": "44-48", "side": "new",
            "severity": "high", "kind": "Bug", "seen": true, "same_as": "1-2",
            "discussion": "ab12"
        }],
        "fine": ["Public API is the same."],
        "unchecked": ["The tests were not run."]
    }"#;

    #[test]
    fn a_report_is_read_from_the_end_of_the_answer() {
        let report = one(&format!("I looked at it.\n\n```qcc-review\n{REPORT}\n```\n")).unwrap();
        assert_eq!(report.summary, "Takes the lock out.");
        assert_eq!(report.touches, [("sync/worker.py".to_owned(), "calls get() too".to_owned())]);
        assert_eq!(report.fine, ["Public API is the same."]);
        assert_eq!(report.unchecked, ["The tests were not run."]);
        assert_eq!(
            report.findings,
            [WrittenFinding {
                title: "Two threads refresh at once".into(),
                text: "Both call `get()`.".into(),
                severity: Severity::High,
                kind: "bug".into(),
                seen: true,
                file: Some("auth/tokens.py".into()),
                lines: Some((44, 48)),
                before: false,
                said: Some("auth/tokens.py:44-48".into()),
                same_as: Some("1-2".into()),
                discussion: Some("ab12".into()),
            }]
        );
    }

    #[test]
    fn the_latest_report_that_can_be_read_wins() {
        let first = "```qcc-review\n{\"summary\": \"one\", \"findings\": []}\n```";
        let second = "```qcc-review\n{\"summary\": \"two\", \"findings\": []}\n```";
        assert_eq!(one(&format!("{first}\nBetter:\n{second}")).unwrap().summary, "two");
        let read =
            |messages: &[&str]| read(&messages.iter().map(|m| (*m).to_owned()).collect::<Vec<_>>());
        assert_eq!(read(&["All done.", second, first]).unwrap().summary, "two");
        assert_eq!(read(&["```qcc-review\n{\"findings\": [", first]).unwrap().summary, "one");
    }

    #[test]
    fn slips_that_leave_no_doubt_are_mended() {
        let report =
            one("```qcc-review\n{\"summary\": \"two\nlines, \\d+ and \\u00e9\", \"findings\": [\n\
             {\"title\": \"a, ]\",},\n],\n}\n```")
            .unwrap();
        assert_eq!(report.summary, "two\nlines, \\d+ and é");
        assert_eq!(report.findings[0].title, "a, ]");
    }

    #[test]
    fn a_fence_inside_a_string_or_none_at_the_end_does_not_matter() {
        let report =
            one("```qcc-review\n{\"summary\": \"use ```rust\\nx\\n``` here\", \"findings\": []}");
        assert_eq!(report.unwrap().summary, "use ```rust\nx\n``` here");
    }

    #[test]
    fn a_report_under_another_name_is_known_by_what_is_in_it() {
        assert_eq!(one(&format!("```json\n{REPORT}\n```")).unwrap().findings.len(), 1);
        assert_eq!(one(REPORT).unwrap().findings.len(), 1);
        // JSON the agent quotes, and another tool's report.
        assert!(one("```json\n{\"name\": \"pkg\"}\n```").is_err());
        assert!(one("```json\n{\"findings\": [{\"file\": \"a\"}]}\n```").is_err());
    }

    #[test]
    fn an_answer_without_a_report_is_told_apart_by_its_trouble() {
        let problem = |message: &str| one(message).unwrap_err().problem;
        assert!(problem("## Review\n\n- **High** a.rs:4 races").contains("no report"));
        assert!(problem("```qcc-review\n{\"findings\": [{\"title\": \"a\"").contains("cut off"));
        assert!(problem("```qcc-review\n{\"summary\" \"a\"}\n```").contains("not valid JSON"));
        assert!(
            problem("```qcc-review\n{\"summary\": \"a\"}\n```").contains("no list of findings")
        );
        assert!(problem("```qcc-review\n{\"findings\": \"none\"}\n```").contains("not a list"));
        assert!(problem("```qcc-review\n```").contains("empty"));
        assert!(read(&[]).is_err());
        let broken = "```qcc-review\n{\"findings\": [".to_owned();
        assert_eq!(read(&["Done.".into(), broken]).unwrap_err().message, 1);
    }

    #[test]
    fn lines_are_understood_however_they_are_written() {
        for (place, lines) in [
            (r#""file": "a.rs", "lines": 44"#, Some((44, 44))),
            (r#""file": "a.rs", "lines": "L44–L48""#, Some((44, 48))),
            (r#""file": "a.rs", "lines": [44, 48]"#, Some((44, 48))),
            (r#""file": "a.rs", "line": "44""#, Some((44, 44))),
            (r#""file": "a.rs", "lines": {"start": 44, "end": 48}"#, Some((44, 48))),
            (r#""file": "a.rs", "start_line": 44, "end_line": 48"#, Some((44, 48))),
            (r#""file": "a.rs:44-48""#, Some((44, 48))),
            (r#""file": "a.rs#L44-L48""#, Some((44, 48))),
            (r#""file": "a.rs:44:7""#, Some((44, 44))),
            (r#""file": "a.rs", "lines": null"#, None),
            (r#""file": "a.rs", "lines": "all over""#, None),
            (r#""file": "a.rs", "lines": 0"#, None),
        ] {
            let finding = only(&format!("{{\"title\": \"t\", {place}}}"));
            assert_eq!((finding.file.as_deref(), finding.lines), (Some("a.rs"), lines), "{place}");
        }
        assert_eq!(only(r#"{"title": "t", "file": "c:odd.rs"}"#).file.as_deref(), Some("c:odd.rs"));
        assert!(only(r#"{"title": "t", "file": "a", "lines": 1, "side": "old"}"#).before);
    }

    #[test]
    fn a_finding_missing_parts_or_in_other_words_is_kept() {
        let bare = only(r#"{"title": "Racy"}"#);
        assert_eq!((bare.severity, bare.seen, bare.said), (Severity::Medium, false, None));
        let other = only(
            r#"{"summary": "Racy", "description": "Why.", "priority": "Critical", "type": "Bug",
                "confirmed": "yes"}"#,
        );
        assert_eq!((other.title.as_str(), other.text.as_str()), ("Racy", "Why."));
        assert_eq!((other.severity, other.seen), (Severity::High, true));
        assert_eq!(only(r#""Racy\nBoth write.""#).title, "Racy");
        assert_eq!(only(r#"{"text": "Racy\nBoth write."}"#).title, "Racy");
        assert!(only(r#"{"odd": 1}"#).title.contains("odd"));
        assert_eq!(only(r#"{"title": "t", "severity": "nitpick"}"#).severity, Severity::Low);
    }
}
