//! The brief timeline ([`BriefTimeline`]): a thread's backlog without what a window does not
//! show until a step is unfolded.
//!
//! Nothing here knows what outputs tell. A window reads some things off them for what it does
//! show (how the tests went, which threads were started), and says itself which lines those are.

use std::collections::{HashMap, HashSet};
use std::mem::{Discriminant, discriminant};

use grep_matcher::Matcher as _;
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use qcc_domain::{CutOutput, EventPayload, Item, ItemId, ItemShape, ThreadEvent};
use qcc_protocol::methods::BriefTimeline;
use serde_json::Value;

/// An output up to this long stays whole: it costs less than asking for it.
const WHOLE_BYTES: usize = 2000;
/// How much of a cut output stays on the side a window shows first, and on the other.
const SHOWN_BYTES: usize = 1000;
const OTHER_BYTES: usize = 200;
/// How much stays of the start of the last line, by which a window tells what a step came to.
const LAST_LINE_BYTES: usize = 1600;

const MAX_PATTERNS: usize = 100;
const MAX_REGEX_BYTES: usize = 4 * 1024 * 1024;

/// The lines of a cut output that stay.
pub(crate) struct Keep(Option<RegexMatcher>);

impl Keep {
    pub(crate) fn new(brief: &BriefTimeline) -> Result<Self, String> {
        if brief.keep.is_empty() {
            return Ok(Self(None));
        }
        if brief.keep.len() > MAX_PATTERNS {
            return Err(format!("keep: at most {MAX_PATTERNS} patterns"));
        }
        let matcher = RegexMatcherBuilder::new()
            .size_limit(MAX_REGEX_BYTES)
            .build_many(&brief.keep)
            .map_err(|error| format!("keep: {error}"))?;
        Ok(Self(Some(matcher)))
    }

    fn takes(&self, line: &str) -> bool {
        let Some(matcher) = &self.0 else { return false };
        let matches = |text: &str| matcher.is_match(text.as_bytes()).unwrap_or(true);
        if matches(line) {
            return true;
        }
        line.contains(['\x1b', '\r']) && without_colors(line).split('\r').any(matches)
    }
}

/// `line` without the escape sequences that end in a letter (`\x1b[1;32m`, `\x1b[K`).
fn without_colors(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find("\x1b[") {
        plain.push_str(&rest[..at]);
        let sequence = &rest[at + 2..];
        let end = sequence.find(|c: char| !(c.is_ascii_digit() || matches!(c, ';' | '?')));
        rest = match end {
            Some(end) if sequence.as_bytes()[end].is_ascii_alphabetic() => &sequence[end + 1..],
            _ => {
                plain.push_str("\x1b[");
                sequence
            }
        };
    }
    plain.push_str(rest);
    plain
}

pub(crate) fn brief(events: Vec<ThreadEvent>, keep: &Keep) -> Vec<ThreadEvent> {
    let mut finished: HashSet<ItemId> = HashSet::new();
    let mut latest: HashMap<Discriminant<EventPayload>, u64> = HashMap::new();
    for event in &events {
        if let EventPayload::ItemCompleted { item, .. } = &event.payload {
            finished.insert(item.id.clone());
        } else if replaces_earlier(&event.payload) {
            latest.insert(discriminant(&event.payload), event.seq);
        }
    }
    events
        .into_iter()
        .filter_map(|mut event| {
            match &mut event.payload {
                EventPayload::ItemTextDelta { item_id, .. } if finished.contains(item_id) => {
                    return None;
                }
                EventPayload::ItemStarted { item, .. } if finished.contains(&item.id) => {
                    empty(&mut item.shape);
                }
                EventPayload::ItemCompleted { item, .. } => cut(item, event.seq, keep),
                payload
                    if latest.get(&discriminant(payload)).is_some_and(|last| *last > event.seq) =>
                {
                    return None;
                }
                _ => {}
            }
            Some(event)
        })
        .collect()
}

fn replaces_earlier(payload: &EventPayload) -> bool {
    matches!(
        payload,
        EventPayload::ContextUsageUpdated { .. }
            | EventPayload::McpServersChanged { .. }
            | EventPayload::WaitsChanged { .. }
    )
}

/// Take out what the item's `item/completed` says again.
fn empty(shape: &mut ItemShape) {
    match shape {
        ItemShape::AgentMessage { text }
        | ItemShape::Reasoning { text }
        | ItemShape::Plan { text } => text.clear(),
        ItemShape::Todos { todos } => todos.clear(),
        ItemShape::Command { command, output, .. } => {
            command.clear();
            *output = None;
        }
        ItemShape::FileChange { diff, .. } => *diff = None,
        ItemShape::Tool { input, output, subagent, .. } => {
            *input = Value::Null;
            *output = None;
            *subagent = None;
        }
        ItemShape::Extension { payload, .. } => *payload = Value::Null,
        ItemShape::FileRead { .. } | ItemShape::Search { .. } => {}
    }
}

fn cut(item: &mut Item, seq: u64, keep: &Keep) {
    // What ran is shown from the end of what it printed, what was asked for from the start.
    let from_end = item.task.is_some() || matches!(item.shape, ItemShape::Command { .. });
    let output = match &mut item.shape {
        ItemShape::Command { output: Some(output), .. } => output,
        // A sub-agent's report is not folded away: it stays whole.
        ItemShape::Tool { output: Some(output), subagent: None, .. } => output,
        _ => return,
    };
    if output.len() <= WHOLE_BYTES {
        return;
    }
    let (start, end) =
        if from_end { (OTHER_BYTES, SHOWN_BYTES) } else { (SHOWN_BYTES, OTHER_BYTES) };
    let excerpt = excerpt(output, start, end, keep);
    // Not worth asking for the rest later.
    if excerpt.len() > output.len() / 4 * 3 {
        return;
    }
    let (bytes, lines) = (output.len() as u64, output.lines().count() as u64);
    item.cut = Some(CutOutput { seq, bytes, lines });
    *output = excerpt;
}

/// The last place at or before `at` where `text` can be cut.
fn boundary_before(text: &str, at: usize) -> usize {
    (0..=at.min(text.len())).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0)
}

/// The first place at or after `at` where `text` can be cut.
fn boundary_after(text: &str, at: usize) -> usize {
    (at..text.len()).find(|at| text.is_char_boundary(*at)).unwrap_or(text.len())
}

/// The first `start` and the last `end` bytes of `output`, the lines `keep` takes whole, and `…`
/// for the rest. A line is cut only where the first or the last bytes end inside it.
fn excerpt(output: &str, start: usize, end: usize, keep: &Keep) -> String {
    let head = boundary_before(output, start);
    let tail = boundary_after(output, output.len() - end);
    let last_line = output.trim_end().rfind('\n').map_or(0, |at| at + 1);
    let mut kept = String::with_capacity(start + end);
    // Lines were left out that no `…` stands for yet.
    let mut untold = false;
    // The last line kept ends in `…`, which stands for the lines left out after it too.
    let mut told = false;
    let mut from = 0;
    for line in output.split_inclusive('\n') {
        let to = from + line.len();
        // What stays of the line: its first bytes and its last.
        let first = if from == last_line {
            head.max(boundary_before(output, from + LAST_LINE_BYTES)).min(to)
        } else {
            head.clamp(from, to)
        };
        let last = tail.clamp(first, to);
        if first == last || keep.takes(line.trim_end_matches('\n')) {
            if untold {
                kept.push_str("…\n");
            }
            kept.push_str(line);
            (untold, told) = (false, false);
        } else if first > from || last < to {
            if untold && first > from {
                kept.push_str("…\n");
            }
            kept.push_str(&output[from..first]);
            kept.push('…');
            kept.push_str(if last < to { &output[last..to] } else { "\n" });
            (untold, told) = (false, last == to);
        } else {
            untold = !told;
        }
        from = to;
    }
    kept
}

#[cfg(test)]
mod tests {
    use qcc_domain::{ItemStatus, ItemTask, SubAgent, ThreadId, TurnId};

    use super::*;

    fn keep(patterns: &[&str]) -> Keep {
        let keep = patterns.iter().map(|pattern| (*pattern).to_owned()).collect();
        Keep::new(&BriefTimeline { keep }).unwrap()
    }

    fn command(output: &str) -> ItemShape {
        let output = Some(output.to_owned());
        ItemShape::Command { command: "make".into(), cwd: None, output, exit_code: Some(0) }
    }

    fn tool(output: &str) -> ItemShape {
        ItemShape::Tool {
            name: "Fetch".into(),
            input: serde_json::json!({ "url": "https://example.com" }),
            output: Some(output.to_owned()),
            mcp_server: None,
            skill: None,
            subagent: None,
        }
    }

    fn item(id: &str, status: ItemStatus, shape: ItemShape) -> Item {
        Item { id: ItemId::new(id), status, parent: None, task: None, cut: None, shape }
    }

    fn started(id: &str, shape: ItemShape) -> EventPayload {
        EventPayload::ItemStarted {
            turn_id: TurnId::new("u"),
            item: item(id, ItemStatus::Pending, shape),
        }
    }

    fn completed(id: &str, shape: ItemShape) -> EventPayload {
        let item = item(id, ItemStatus::Completed, shape);
        EventPayload::ItemCompleted { turn_id: TurnId::new("u"), item }
    }

    fn delta(id: &str, text: &str) -> EventPayload {
        EventPayload::ItemTextDelta { item_id: ItemId::new(id), text: text.into() }
    }

    fn message(text: &str) -> ItemShape {
        ItemShape::AgentMessage { text: text.into() }
    }

    fn events(payloads: Vec<EventPayload>) -> Vec<ThreadEvent> {
        payloads
            .into_iter()
            .zip(1..)
            .map(|(payload, seq)| ThreadEvent {
                thread_id: ThreadId::new("t"),
                seq,
                ts: seq * 10,
                payload,
            })
            .collect()
    }

    /// The item of a lone `item/completed` as the brief timeline has it.
    fn seen(shape: ItemShape, keep: &Keep) -> Item {
        let mut events = brief(events(vec![completed("i", shape)]), keep);
        let EventPayload::ItemCompleted { item, .. } = events.remove(0).payload else {
            panic!("the completed item is there")
        };
        item
    }

    fn output(item: &Item) -> &str {
        match &item.shape {
            ItemShape::Command { output, .. } | ItemShape::Tool { output, .. } => {
                output.as_deref().unwrap()
            }
            _ => panic!("no output"),
        }
    }

    fn numbered(count: usize) -> String {
        (1..=count).map(|n| format!("line {n}\n")).collect()
    }

    #[test]
    fn a_long_output_keeps_its_ends_and_the_lines_asked_for() {
        let whole = numbered(2000);
        let item = seen(command(&whole), &keep(&["^line 700$", "^line 1[23]00$"]));
        let cut = item.cut.clone().unwrap();
        assert_eq!((cut.seq, cut.bytes, cut.lines), (1, whole.len() as u64, 2000));
        let output = output(&item);
        assert!(output.len() < SHOWN_BYTES + OTHER_BYTES + 100, "{}", output.len());
        assert!(output.starts_with("line 1\nline 2\n"));
        assert!(output.ends_with("line 1999\nline 2000\n"));
        assert!(output.contains("…\nline 700\n…\nline 1200\n…\nline 1300\n…"), "{output}");
        for line in output.lines().filter(|line| !line.contains('…')) {
            assert!(whole.contains(&format!("{line}\n")), "{line:?} is a line of the output");
        }
    }

    #[test]
    fn a_tool_is_shown_from_its_start_and_a_command_from_its_end() {
        let whole = numbered(2000);
        let ends = |item: &Item| {
            let (start, _) = output(item).split_once('…').unwrap();
            let (_, end) = output(item).rsplit_once('…').unwrap();
            (start.len(), end.trim_start_matches('\n').len())
        };
        let (start, end) = ends(&seen(command(&whole), &keep(&[])));
        assert_eq!((start, end), (OTHER_BYTES, SHOWN_BYTES));
        let (start, end) = ends(&seen(tool(&whole), &keep(&[])));
        assert_eq!((start, end), (SHOWN_BYTES, OTHER_BYTES));

        let mut task = item("i", ItemStatus::Completed, tool(&whole));
        task.task = Some(ItemTask { id: "m1".into(), background: true, can_stop: false });
        let done = EventPayload::ItemCompleted { turn_id: TurnId::new("u"), item: task };
        let events = brief(events(vec![done]), &keep(&[]));
        let EventPayload::ItemCompleted { item, .. } = &events[0].payload else { panic!() };
        assert_eq!(ends(item), (OTHER_BYTES, SHOWN_BYTES));
    }

    #[test]
    fn short_outputs_and_the_report_of_a_sub_agent_stay_whole() {
        let short = "x".repeat(WHOLE_BYTES);
        let item = seen(command(&short), &keep(&[]));
        assert_eq!((output(&item), &item.cut), (short.as_str(), &None));

        let whole = numbered(2000);
        let mut call = tool(&whole);
        if let ItemShape::Tool { subagent, .. } = &mut call {
            *subagent = Some(SubAgent {
                description: "Look".into(),
                kind: None,
                prompt: None,
                wait: None,
                tokens: None,
                tool_uses: None,
                duration_ms: None,
            });
        }
        let item = seen(call, &keep(&[]));
        assert_eq!((output(&item), &item.cut), (whole.as_str(), &None));

        let item = seen(command(&whole), &keep(&["line"]));
        assert_eq!(item.cut, None, "every line was asked for");
        assert_eq!(output(&item), whole);
    }

    #[test]
    fn a_line_is_never_cut_inside_a_character() {
        for shift in 0..4 {
            for character in ["ж", "…", "🦀"] {
                let whole = format!("{}{}", "x".repeat(shift), character.repeat(5000));
                let item = seen(command(&whole), &keep(&[]));
                let output = output(&item);
                assert_eq!(item.cut.as_ref().unwrap().bytes, whole.len() as u64);
                let start: String = whole.chars().take(100).collect();
                assert!(output.starts_with(&start));
                assert!(output.ends_with(&character.repeat(SHOWN_BYTES / 4 - 1)));
                assert!(output.contains('…'));
            }
        }
    }

    #[test]
    fn the_last_line_keeps_its_start_however_long_it_is() {
        let whole = format!("{}{{\"first\":1,{}}}\n\n", numbered(500), "\"a\":2,".repeat(2000));
        let item = seen(command(&whole), &keep(&[]));
        let output = output(&item);
        let last = output.trim_end().lines().last().unwrap();
        let line = whole.trim_end().lines().last().unwrap();
        assert_eq!(last[..LAST_LINE_BYTES], line[..LAST_LINE_BYTES]);
        assert!(last.ends_with('}') && last.contains('…'));
        assert!(output.contains("…\n{\"first\""), "{output}");
    }

    #[test]
    fn a_line_asked_for_is_found_under_colors_and_redrawn_text_and_stays_as_printed() {
        let padding = numbered(500);
        let colored = "\x1b[1;32mtest result: ok.\x1b[0m 3 passed";
        let redrawn = "10%\r100%\rtest result: ok. 4 passed\r";
        let whole = format!("{padding}{colored}\n{padding}{redrawn}\n{padding}");
        let item = seen(command(&whole), &keep(&["^test result: ok"]));
        let output = output(&item);
        assert!(output.contains(&format!("…\n{colored}\n…\n{redrawn}\n…")), "{output:?}");
        assert!(item.cut.is_some());
        // A lone escape, one without an end: nothing to strip.
        assert_eq!(without_colors("\x1b[a\x1b[1\x1b"), "\x1b[1\x1b");
    }

    #[test]
    fn a_pattern_that_cannot_be_read_is_refused() {
        let error = |keep: Vec<String>| Keep::new(&BriefTimeline { keep }).err().unwrap();
        assert!(error(vec!["(?<!x)y".into()]).starts_with("keep: "));
        assert!(error(vec!["x".into(); MAX_PATTERNS + 1]).contains("at most"));
        assert!(error(vec![r"\w{500}{500}".into()]).starts_with("keep: "));
    }

    #[test]
    fn what_a_later_event_replaces_is_left_out() {
        let edit =
            |diff: &str| ItemShape::FileChange { path: "/a".into(), diff: Some(diff.to_owned()) };
        let mcp = || EventPayload::McpServersChanged { servers: Vec::new() };
        let journal = events(vec![
            started("done", message("")),
            delta("done", "Hel"),
            mcp(),
            started("edit", edit("+one")),
            delta("done", "lo"),
            completed("done", message("Hello")),
            started("open", message("")),
            delta("open", "Still "),
            mcp(),
            completed("edit", edit("+one")),
            delta("open", "at it"),
        ]);
        let brief = brief(journal.clone(), &keep(&[]));
        let seqs: Vec<u64> = brief.iter().map(|event| event.seq).collect();
        assert_eq!(seqs, [1, 4, 6, 7, 8, 9, 10, 11], "an open item keeps all of its deltas");
        for event in &brief {
            let original = &journal[event.seq as usize - 1];
            assert_eq!(event.ts, original.ts);
            if event.seq != 4 {
                assert_eq!(event, original);
            }
        }
        let EventPayload::ItemStarted { item, .. } = &brief[1].payload else { panic!() };
        assert_eq!(item.shape, ItemShape::FileChange { path: "/a".into(), diff: None });
    }

    /// The window's own test folds this journal and what is made of it here, and holds everything
    /// it shows to the same. `QCC_UPDATE_GOLDEN=1` writes the file.
    #[test]
    fn the_journal_of_the_windows_test_becomes_the_timeline_it_expects() {
        #[derive(serde::Deserialize)]
        struct Journal {
            keep: Vec<String>,
            /// Where a fork was made.
            fork: u64,
            events: Vec<ThreadEvent>,
        }
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/desktop/src/state/fixtures");
        let journal = std::fs::read_to_string(fixtures.join("brief-journal.json")).unwrap();
        let Journal { keep, fork, events } = serde_json::from_str(&journal).unwrap();
        let keep = Keep::new(&BriefTimeline { keep }).unwrap();
        let at_fork = events.iter().filter(|event| event.seq <= fork).cloned().collect();
        for (name, events) in [("brief-timeline.json", events), ("brief-fork.json", at_fork)] {
            let made = serde_json::to_string_pretty(&brief(events, &keep)).unwrap() + "\n";
            let golden = fixtures.join(name);
            if std::env::var_os("QCC_UPDATE_GOLDEN").is_some() {
                std::fs::write(&golden, &made).unwrap();
            }
            assert_eq!(std::fs::read_to_string(&golden).unwrap(), made);
        }
    }
}
