//! What a window is told of the threads when it connects: at once those it cannot draw
//! without, and then the other archived ones, cut down to what it shows of them.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hasher};

use qcc_domain::{ActivityKind, Thread, ThreadId};
use qcc_protocol::methods::ThreadListArchivedResult;

/// Every thread that is not archived, and the archived ancestors of those: a window files
/// a thread under the root of its family and under the review above it.
pub(super) fn on_screen<'a>(threads: impl IntoIterator<Item = &'a Thread>) -> Vec<Thread> {
    let all: HashMap<&ThreadId, &Thread> =
        threads.into_iter().map(|thread| (&thread.id, thread)).collect();
    let live: Vec<&Thread> = all.values().copied().filter(|thread| !thread.archived).collect();
    let mut listed: HashSet<&ThreadId> = live.iter().map(|thread| &thread.id).collect();
    for thread in live {
        let mut parent = thread.parent.as_ref();
        while let Some(found) = parent.and_then(|id| all.get(id)) {
            // Whoever listed it has seen to the ones above it, or will.
            if !listed.insert(&found.id) {
                break;
            }
            parent = found.parent.as_ref();
        }
    }
    listed.into_iter().filter_map(|id| all.get(id)).map(|&thread| thread.clone()).collect()
}

/// The archived threads, cut down; none of them when `have` names them as they are.
pub(super) fn archived<'a>(
    threads: impl IntoIterator<Item = &'a Thread>,
    have: Option<&str>,
) -> ThreadListArchivedResult {
    let threads = super::rpc::oldest_first(
        threads.into_iter().filter(|thread| thread.archived).map(cut_down).collect(),
    );
    let revision = revision(&threads);
    let known = have == Some(revision.as_str());
    ThreadListArchivedResult { revision, threads: (!known).then_some(threads) }
}

/// Without what a window shows only of the thread it has open. Of the activity it shows
/// the agent's own words in the trees of subagents, so those stay. `usage` stays too: a
/// review counts the messages of its archived questions by the turns in it.
fn cut_down(thread: &Thread) -> Thread {
    let mut thread = thread.clone();
    thread.context = None;
    thread.mcp_servers = Vec::new();
    thread.activity =
        thread.activity.filter(|activity| activity.kind == ActivityKind::AgentMessage);
    thread
}

/// Of the listing as it goes out, so that it changes with anything a client would see.
/// Another build of the daemon may name the same listing differently, which only costs
/// sending it again.
fn revision(threads: &[Thread]) -> String {
    let mut hasher = DefaultHasher::new();
    hasher.write(&serde_json::to_vec(threads).expect("threads are plain data"));
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn thread(id: &str, parent: Option<&str>, archived: bool) -> Thread {
        with(id, json!({ "parent": parent, "archived": archived }))
    }

    fn with(id: &str, extra: Value) -> Thread {
        let mut fields = json!({
            "id": id, "provider": "echo", "cwd": "/work", "status": "idle",
            "created_at": 1, "updated_at": 1, "last_seq": 1,
        });
        fields.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(fields).unwrap()
    }

    fn ids(threads: Vec<Thread>) -> Vec<String> {
        let mut ids: Vec<String> =
            threads.into_iter().map(|thread| thread.id.to_string()).collect();
        ids.sort();
        ids
    }

    #[test]
    fn a_window_starts_with_the_live_threads_and_the_archived_ones_above_them() {
        let threads = [
            thread("live", None, false),
            thread("grandparent", None, true),
            thread("parent", Some("grandparent"), true),
            thread("child", Some("parent"), false),
            thread("sibling", Some("parent"), false),
            thread("put-away", None, true),
            // Under a live thread, so nothing needs it to file another.
            thread("leaf", Some("live"), true),
            // Its parent is gone: the walk ends there.
            thread("orphan", Some("deleted"), false),
        ];
        assert_eq!(
            ids(on_screen(&threads)),
            ["child", "grandparent", "live", "orphan", "parent", "sibling"]
        );
    }

    #[test]
    fn a_family_that_goes_in_a_circle_is_listed_once() {
        let threads = [thread("a", Some("b"), true), thread("b", Some("a"), false)];
        assert_eq!(ids(on_screen(&threads)), ["a", "b"]);
    }

    #[test]
    fn archived_threads_come_without_what_only_an_open_one_shows() {
        let heavy = |id: &str, kind: &str| {
            with(
                id,
                json!({
                    "archived": true,
                    "title": "kept",
                    "activity": { "kind": kind, "detail": "Done.", "status": "completed" },
                    "context": { "used": 1, "categories": [] },
                    "mcp_servers": [{ "name": "docs", "state": "ready" }],
                    "usage": {
                        "spent": { "input_tokens": 1, "output_tokens": 1 },
                        "session": { "input_tokens": 1, "output_tokens": 1 },
                        "turns_completed": 1, "turns_failed": 0, "turns_interrupted": 0,
                        "working_ms": 1,
                    },
                }),
            )
        };
        let threads =
            [heavy("said", "agentMessage"), heavy("ran", "command"), thread("x", None, false)];
        let listed = archived(&threads, None).threads.unwrap();
        let listed: Vec<Value> =
            listed.iter().map(|thread| serde_json::to_value(thread).unwrap()).collect();
        assert_eq!(listed.len(), 2, "the live one is not among them");
        for thread in &listed {
            for field in ["context", "mcp_servers"] {
                assert!(thread.get(field).is_none(), "{field} is left out of {thread}");
            }
            assert_eq!(thread["title"], "kept");
            assert_eq!(thread["usage"]["turns_completed"], 1);
        }
        let activity = |id: &str| listed.iter().find(|t| t["id"] == id).unwrap().get("activity");
        assert_eq!(activity("said").unwrap()["detail"], "Done.");
        assert_eq!(activity("ran"), None);
        assert!(threads[0].context.is_some(), "the daemon keeps the whole projection");
    }

    /// Writes what the desktop tests its counts on, so that what is cut down here and what
    /// a view reads of an archived thread cannot part ways.
    #[test]
    fn the_desktop_has_a_sample_of_a_cut_down_question() {
        const SAMPLE: &str = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../apps/desktop/src/state/cutDown.golden.json"
        );
        let whole = with(
            "question",
            json!({
                "archived": true,
                "title": "Why is the limit per page?",
                "last_turn_status": "completed",
                "activity": { "kind": "command", "detail": "rg limit", "status": "completed" },
                "context": { "used": 1, "categories": [] },
                "mcp_servers": [{ "name": "docs", "state": "ready" }],
                "usage": {
                    "spent": { "input_tokens": 1, "output_tokens": 1 },
                    "session": { "input_tokens": 1, "output_tokens": 1 },
                    "turns_completed": 2, "turns_failed": 1, "turns_interrupted": 0,
                    "working_ms": 1,
                },
            }),
        );
        let sample = json!({ "whole": whole, "cutDown": cut_down(&whole) });
        if std::env::var_os("QCC_UPDATE_GOLDEN").is_some() {
            let text = serde_json::to_string_pretty(&sample).unwrap() + "\n";
            std::fs::write(SAMPLE, text).unwrap();
        }
        let kept: Value = serde_json::from_str(&std::fs::read_to_string(SAMPLE).unwrap()).unwrap();
        assert_eq!(kept, sample, "rewrite it with QCC_UPDATE_GOLDEN=1");
    }

    #[test]
    fn a_listing_the_client_has_is_not_sent_again() {
        let mut threads = vec![thread("a", None, true), thread("b", None, true)];
        let first = archived(&threads, None);
        assert_eq!(first.threads.as_ref().map(Vec::len), Some(2));

        // The order the daemon holds them in says nothing.
        threads.reverse();
        let again = archived(&threads, Some(&first.revision));
        assert_eq!((again.threads, &again.revision), (None, &first.revision));

        threads[0].title = Some("renamed".into());
        let changed = archived(&threads, Some(&first.revision));
        assert_ne!(changed.revision, first.revision);
        assert_eq!(changed.threads.map(|threads| threads.len()), Some(2));

        threads.push(thread("c", None, true));
        assert_ne!(archived(&threads, Some(&changed.revision)).revision, changed.revision);
    }
}
