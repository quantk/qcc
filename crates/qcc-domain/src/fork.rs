//! The turns of a thread as places to fork it from or rewind it to: what each turn
//! ended at, in which provider session, whether a later turn of that session
//! followed, and which checkpoint holds the files as they stood after it.

use crate::event::{EventPayload, RestoredFiles, ThreadEvent};
use crate::ids::{ItemId, ProviderId, TurnId};
use crate::item::ItemShape;
use crate::provider::{ForkSupport, ProviderCapabilities};
use crate::thread::TurnStatus;

/// One ended turn of a thread, as a fork needs to know it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnRecord {
    pub turn_id: TurnId,
    /// The sequence number of its `turn/completed`.
    pub seq: u64,
    pub status: TurnStatus,
    /// The message that started it, if one did.
    pub prompt: Option<String>,
    /// The agent's last message in it.
    pub reply: Option<String>,
    pub reply_item: Option<ItemId>,
    /// Where its session stood after it, in the provider's terms.
    pub point: Option<String>,
    /// The provider session it ran in, as far as the thread knew then.
    pub session: Option<String>,
    pub provider: ProviderId,
    /// No other turn of the same session started after it.
    pub latest: bool,
    /// The files as they stood after it: the checkpoint saved before the next turn.
    pub checkpoint: Option<TurnCheckpoint>,
    /// The sequence number of the rewind that took the thread back to before it,
    /// unless that was undone.
    pub rewound: Option<u64>,
    /// Which conversation of the thread it belongs to: a new one starts when the
    /// conversation is started afresh or the thread moves into another directory.
    pub conversation: u32,
}

/// What a thread's journal says about its turns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    /// The ended turns, oldest first.
    pub turns: Vec<TurnRecord>,
    /// The conversation the thread is in now (see [`TurnRecord::conversation`]).
    pub conversation: u32,
    /// The rewind that can be undone now.
    pub undoable: Option<UndoableRewind>,
}

/// A rewind that nothing has followed yet: no turn started, and the conversation
/// was neither rewound again nor started afresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoableRewind {
    /// The sequence number of its `thread/rewound`.
    pub seq: u64,
    /// The turn it went back to, by its place among the ended turns.
    pub number: u32,
    pub previous_session: Option<String>,
    pub previous_fork_at: Option<String>,
    pub files: Option<RestoredFiles>,
}

/// A checkpoint of a thread's files, and the environment that saved it and can
/// start a directory from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnCheckpoint {
    pub environment: String,
    pub checkpoint: String,
}

/// What the running turn has so far: the message that started it, and the agent's
/// latest message in it.
type Running = (Option<String>, Option<(ItemId, String)>);

pub fn turns(events: &[ThreadEvent]) -> Vec<TurnRecord> {
    history(events).turns
}

pub fn history(events: &[ThreadEvent]) -> History {
    let mut records: Vec<TurnRecord> = Vec::new();
    let mut conversation = 0;
    let mut undoable: Option<UndoableRewind> = None;
    // An undone rewind was the last thing done to the conversation until it was
    // undone, so passing over it leaves every turn as the undo left it.
    let undone = undone_rewinds(events);
    let mut provider = ProviderId::new("");
    let mut session: Option<String> = None;
    let mut waiting: Option<String> = None;
    let mut running: Option<Running> = None;
    // The session each turn started in, to tell which turn was a session's latest.
    let mut started_in: Vec<Option<String>> = Vec::new();
    // For each record, which of `started_in` its turn is.
    let mut starts: Vec<usize> = Vec::new();
    for event in events {
        match &event.payload {
            EventPayload::ThreadCreated { thread } => {
                provider = thread.provider.clone();
                session.clone_from(&thread.provider_session);
            }
            EventPayload::SessionStarted { provider_session: Some(name), .. }
            | EventPayload::SessionIdentified { provider_session: name } => {
                session = Some(name.clone());
            }
            EventPayload::AgentChanged { provider: next, .. } => {
                if *next != provider {
                    provider = next.clone();
                    session = None;
                    undoable = None;
                }
            }
            EventPayload::ConversationReset | EventPayload::EnvironmentAttached { .. } => {
                session = None;
                conversation += 1;
                undoable = None;
            }
            EventPayload::ThreadRewound {
                turn_seq: seq,
                number,
                provider_session,
                previous_session,
                previous_fork_at,
                files,
                ..
            } => {
                session = Some(provider_session.clone());
                if !undone.contains(&event.seq) {
                    mark_rewound(&mut records, *seq, event.seq, |record| &mut record.rewound);
                }
                undoable = Some(UndoableRewind {
                    seq: event.seq,
                    number: *number,
                    previous_session: previous_session.clone(),
                    previous_fork_at: previous_fork_at.clone(),
                    files: files.clone(),
                });
            }
            EventPayload::RewindUndone { provider_session, .. } => {
                session.clone_from(provider_session);
                undoable = None;
            }
            EventPayload::InputSubmitted { text, steered: false, .. } => {
                waiting = Some(text.clone());
            }
            // Saved before the next turn starts: the files the last turn left.
            EventPayload::CheckpointSaved { environment, checkpoint } if running.is_none() => {
                // A rewound turn's files are not what the thread has after the rewind.
                let last = records.last_mut();
                if let Some(last) =
                    last.filter(|last| last.checkpoint.is_none() && last.rewound.is_none())
                {
                    last.checkpoint = Some(TurnCheckpoint {
                        environment: environment.clone(),
                        checkpoint: checkpoint.clone(),
                    });
                }
            }
            EventPayload::TurnStarted { .. } => {
                undoable = None;
                running = Some((waiting.take(), None));
                started_in.push(session.clone());
            }
            EventPayload::ItemCompleted { item, .. } => {
                if let (Some((_, reply)), ItemShape::AgentMessage { text }) =
                    (&mut running, &item.shape)
                {
                    *reply = Some((item.id.clone(), text.clone()));
                }
            }
            EventPayload::TurnCompleted { turn_id, status, point, .. } => {
                let (prompt, reply) = running.take().unwrap_or_default();
                // A turn the journal saw complete without starting counts as started now.
                if started_in.len() == starts.len() {
                    started_in.push(session.clone());
                }
                starts.push(started_in.len() - 1);
                let (reply_item, reply) = reply.unzip();
                records.push(TurnRecord {
                    turn_id: turn_id.clone(),
                    seq: event.seq,
                    status: *status,
                    prompt,
                    reply,
                    reply_item,
                    point: point.clone(),
                    session: session.clone(),
                    provider: provider.clone(),
                    latest: true,
                    checkpoint: None,
                    rewound: None,
                    conversation,
                });
            }
            _ => {}
        }
    }
    // A turn is its session's latest when no turn started in that session after it
    // (the one running now included).
    for (record, start) in records.iter_mut().zip(&starts) {
        record.latest = !started_in[start + 1..].contains(&record.session);
    }
    History { turns: records, conversation, undoable }
}

/// Why a thread cannot be forked from a turn; `None` when it can. `capabilities` are
/// the turn's agent's, with `name` how it is called; absent when no plugin provides
/// it now.
pub fn fork_blocker(
    record: &TurnRecord,
    name: &str,
    capabilities: Option<&ProviderCapabilities>,
) -> Option<String> {
    let Some(capabilities) = capabilities else {
        return Some(format!("No plugin provides {} now", record.provider));
    };
    if capabilities.fork == ForkSupport::None || !capabilities.resume {
        return Some(format!("{name} cannot fork a conversation"));
    }
    if record.point.is_none() || record.session.is_none() {
        return Some(
            "This reply has no point to fork from: it came before qcc could fork, or the agent \
             did not say where its session stood"
                .to_owned(),
        );
    }
    if capabilities.fork == ForkSupport::Latest && !record.latest {
        return Some(format!("{name} forks a conversation only from its latest reply"));
    }
    None
}

/// The sequence numbers of the rewinds that were undone.
pub fn undone_rewinds(events: &[ThreadEvent]) -> Vec<u64> {
    events
        .iter()
        .filter_map(|event| match &event.payload {
            EventPayload::RewindUndone { rewind_seq, .. } => Some(*rewind_seq),
            _ => None,
        })
        .collect()
}

/// Apply the rewind at `rewind` back to the turn that ended at `turn`, to things
/// ordered by sequence number whose mark `mark` gives: what came after that turn is
/// rewound now, and what came before it and was rewound only after it (by a rewind
/// to an earlier turn) is in the conversation again.
pub fn mark_rewound<T>(
    things: &mut [T],
    turn: u64,
    rewind: u64,
    mut mark: impl FnMut(&mut T) -> &mut Option<u64>,
) where
    T: HasSeq,
{
    for thing in things.iter_mut() {
        let seq = thing.seq();
        let mark = mark(thing);
        match *mark {
            Some(by) if seq <= turn && by > turn => *mark = None,
            None if seq > turn && seq < rewind => *mark = Some(rewind),
            _ => {}
        }
    }
}

/// Something in a thread's journal, at a sequence number.
pub trait HasSeq {
    fn seq(&self) -> u64;
}

impl HasSeq for TurnRecord {
    fn seq(&self) -> u64 {
        self.seq
    }
}

/// Why the thread cannot be rewound to `record`; `None` when it can. `now` is the
/// thread's history and `provider` its agent now; the rest as for [`fork_blocker`].
pub fn rewind_blocker(
    now: &History,
    record: &TurnRecord,
    provider: &ProviderId,
    name: &str,
    capabilities: Option<&ProviderCapabilities>,
) -> Option<String> {
    if record.conversation != now.conversation {
        return Some(
            "The conversation was started afresh, or the thread moved into another directory, \
             after this reply: fork from it instead"
                .to_owned(),
        );
    }
    if &record.provider != provider {
        return Some(format!(
            "The thread works with another agent now; this reply is {}'s: fork from it instead",
            record.provider
        ));
    }
    // Rewinding makes the next session from the old one at the turn's point, which
    // is what a fork does.
    let Some(capabilities) = capabilities else {
        return Some(format!("No plugin provides {} now", record.provider));
    };
    if capabilities.fork == ForkSupport::None || !capabilities.resume {
        return Some(format!("{name} cannot go back in a conversation"));
    }
    if record.point.is_none() || record.session.is_none() {
        return Some(
            "This reply has no point to go back to: it came before qcc could fork or rewind, \
             or the agent did not say where its session stood"
                .to_owned(),
        );
    }
    if capabilities.fork == ForkSupport::Latest && !record.latest {
        return Some(format!("{name} can go back only to its latest reply"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::ThreadId;
    use crate::item::{Item, ItemStatus};
    use crate::thread::Thread;

    struct Journal(Vec<ThreadEvent>);

    impl Journal {
        fn push(&mut self, payload: EventPayload) -> &mut Self {
            let seq = self.0.len() as u64 + 1;
            self.0.push(ThreadEvent { thread_id: ThreadId::new("t"), seq, ts: seq, payload });
            self
        }

        fn turn(&mut self, n: u32, prompt: &str, point: Option<&str>) -> &mut Self {
            let turn_id = TurnId::new(format!("u{n}"));
            let item = Item {
                task: None,
                cut: None,
                parent: None,
                id: ItemId::new(format!("i{n}")),
                status: ItemStatus::Completed,
                shape: ItemShape::AgentMessage { text: format!("re {prompt}") },
            };
            self.push(EventPayload::InputSubmitted {
                text: prompt.into(),
                notes: Vec::new(),
                attachments: Vec::new(),
                steered: false,
                queue_id: None,
                origin: None,
            })
            .push(EventPayload::TurnStarted { turn_id: turn_id.clone() })
            .push(EventPayload::ItemCompleted { turn_id: turn_id.clone(), item })
            .push(EventPayload::TurnCompleted {
                turn_id,
                status: TurnStatus::Completed,
                error: None,
                point: point.map(str::to_owned),
            })
        }
    }

    fn journal() -> Journal {
        let thread: Thread = serde_json::from_value(serde_json::json!({
            "id": "t", "provider": "echo", "cwd": "/w", "status": "idle",
            "created_at": 0, "updated_at": 0, "last_seq": 0,
        }))
        .unwrap();
        let mut journal = Journal(Vec::new());
        journal.push(EventPayload::ThreadCreated { thread: Box::new(thread) });
        journal
    }

    fn capabilities(fork: ForkSupport) -> ProviderCapabilities {
        ProviderCapabilities { resume: true, fork, ..ProviderCapabilities::default() }
    }

    #[test]
    fn each_turn_knows_its_prompt_reply_point_and_session() {
        let mut journal = journal();
        journal
            .push(EventPayload::SessionStarted {
                provider_session: Some("s1".into()),
                resumed: false,
            })
            .turn(1, "one", Some("p1"))
            .turn(2, "two", Some("p2"))
            .push(EventPayload::ConversationReset)
            .push(EventPayload::SessionStarted {
                provider_session: Some("s2".into()),
                resumed: false,
            })
            .turn(3, "three", None);
        let turns = turns(&journal.0);
        let summary: Vec<_> = turns
            .iter()
            .map(|t| {
                (
                    t.prompt.as_deref(),
                    t.reply.as_deref(),
                    t.point.as_deref(),
                    t.session.as_deref(),
                    t.latest,
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (Some("one"), Some("re one"), Some("p1"), Some("s1"), false),
                (Some("two"), Some("re two"), Some("p2"), Some("s1"), true),
                (Some("three"), Some("re three"), None, Some("s2"), true),
            ]
        );
        assert_eq!(turns[0].reply_item, Some(ItemId::new("i1")));
        assert_eq!(turns[1].seq, 10);
    }

    #[test]
    fn a_fork_is_refused_with_a_reason() {
        let mut journal = journal();
        journal
            .push(EventPayload::SessionStarted {
                provider_session: Some("s1".into()),
                resumed: false,
            })
            .turn(1, "one", Some("p1"))
            .turn(2, "two", Some("p2"))
            .turn(3, "three", None);
        let turns = turns(&journal.0);
        let any = capabilities(ForkSupport::Any);
        let latest = capabilities(ForkSupport::Latest);
        assert_eq!(fork_blocker(&turns[0], "Echo", Some(&any)), None);
        assert!(fork_blocker(&turns[2], "Echo", Some(&any)).unwrap().contains("no point"));
        assert!(fork_blocker(&turns[0], "Echo", Some(&latest)).unwrap().contains("latest"));
        assert!(
            fork_blocker(&turns[0], "Echo", Some(&capabilities(ForkSupport::None)))
                .unwrap()
                .contains("cannot fork")
        );
        assert!(fork_blocker(&turns[0], "Echo", None).unwrap().contains("No plugin"));
    }

    #[test]
    fn a_turn_takes_the_checkpoint_saved_before_the_next_one() {
        let saved = |checkpoint: &str| EventPayload::CheckpointSaved {
            environment: "git-worktree".into(),
            checkpoint: checkpoint.into(),
        };
        let mut journal = journal();
        // Saved before the first turn: no turn's files.
        journal.push(saved("c0")).turn(1, "one", Some("p1"));
        let input = |text: &str| EventPayload::InputSubmitted {
            text: text.into(),
            notes: Vec::new(),
            attachments: Vec::new(),
            steered: false,
            queue_id: None,
            origin: None,
        };
        journal.push(input("two")).push(saved("c1")).push(saved("c1b"));
        journal.push(EventPayload::TurnStarted { turn_id: TurnId::new("u2") });
        // Inside a running turn: not the files any ended turn left.
        journal.push(saved("c-running"));
        journal.push(EventPayload::TurnCompleted {
            turn_id: TurnId::new("u2"),
            status: TurnStatus::Completed,
            error: None,
            point: Some("p2".into()),
        });
        let checkpoints: Vec<_> = turns(&journal.0)
            .into_iter()
            .map(|turn| turn.checkpoint.map(|checkpoint| checkpoint.checkpoint))
            .collect();
        assert_eq!(checkpoints, [Some("c1".to_owned()), None]);
    }

    #[test]
    fn a_running_turn_makes_the_one_before_it_not_the_latest() {
        let mut journal = journal();
        journal
            .push(EventPayload::SessionStarted {
                provider_session: Some("s1".into()),
                resumed: false,
            })
            .turn(1, "one", Some("p1"))
            .push(EventPayload::TurnStarted { turn_id: TurnId::new("u2") });
        assert!(!turns(&journal.0)[0].latest);
    }

    fn rewound(seq: u64, number: u32, point: &str) -> EventPayload {
        EventPayload::ThreadRewound {
            turn_id: TurnId::new(format!("u{number}")),
            number,
            turn_seq: seq,
            provider_session: "s1".into(),
            point: point.into(),
            previous_session: Some("s1".into()),
            previous_fork_at: None,
            files: None,
        }
    }

    #[test]
    fn a_rewind_marks_the_turns_after_its_turn_until_it_is_undone() {
        let mut journal = journal();
        journal
            .push(EventPayload::SessionStarted {
                provider_session: Some("s1".into()),
                resumed: false,
            })
            .turn(1, "one", Some("p1"))
            .turn(2, "two", Some("p2"))
            .turn(3, "three", Some("p3"));
        let second = turns(&journal.0)[1].seq;
        journal.push(rewound(second, 2, "p2"));
        let rewind = journal.0.len() as u64;
        let now = history(&journal.0);
        let marks: Vec<_> = now.turns.iter().map(|t| t.rewound).collect();
        assert_eq!(marks, [None, None, Some(rewind)]);
        assert_eq!(now.undoable.as_ref().map(|u| (u.seq, u.number)), Some((rewind, 2)));

        journal.push(EventPayload::RewindUndone {
            rewind_seq: rewind,
            provider_session: Some("s1".into()),
            fork_at: None,
            files: None,
        });
        let now = history(&journal.0);
        assert!(now.turns.iter().all(|t| t.rewound.is_none()));
        assert_eq!(now.undoable, None);

        // A turn after a rewind ends the chance to undo it.
        journal.push(rewound(second, 2, "p2")).turn(4, "four", Some("p3"));
        let now = history(&journal.0);
        assert_eq!(now.undoable, None);
        assert!(now.turns[2].rewound.is_some());
        assert_eq!(now.turns[3].rewound, None);
    }

    #[test]
    fn a_rewind_to_a_rewound_turn_brings_back_the_turns_before_it() {
        let mut journal = journal();
        journal
            .push(EventPayload::SessionStarted {
                provider_session: Some("s1".into()),
                resumed: false,
            })
            .turn(1, "one", Some("p1"))
            .turn(2, "two", Some("p2"))
            .turn(3, "three", Some("p3"));
        let seqs: Vec<u64> = turns(&journal.0).iter().map(|t| t.seq).collect();
        journal.push(rewound(seqs[0], 1, "p1"));
        journal.push(rewound(seqs[1], 2, "p2"));
        let marks: Vec<bool> = turns(&journal.0).iter().map(|t| t.rewound.is_some()).collect();
        assert_eq!(marks, [false, false, true]);
    }

    #[test]
    fn a_rewind_is_refused_across_a_new_conversation_or_agent() {
        let mut journal = journal();
        journal
            .push(EventPayload::SessionStarted {
                provider_session: Some("s1".into()),
                resumed: false,
            })
            .turn(1, "one", Some("p1"))
            .turn(2, "two", Some("p2"));
        let any = capabilities(ForkSupport::Any);
        let latest = capabilities(ForkSupport::Latest);
        let echo = ProviderId::new("echo");
        let now = history(&journal.0);
        assert_eq!(rewind_blocker(&now, &now.turns[0], &echo, "Echo", Some(&any)), None);
        assert!(
            rewind_blocker(&now, &now.turns[0], &echo, "Echo", Some(&latest))
                .unwrap()
                .contains("latest")
        );
        assert!(
            rewind_blocker(&now, &now.turns[0], &ProviderId::new("x"), "X", Some(&any))
                .unwrap()
                .contains("another agent")
        );
        journal.push(EventPayload::ConversationReset);
        let now = history(&journal.0);
        assert!(
            rewind_blocker(&now, &now.turns[0], &echo, "Echo", Some(&any))
                .unwrap()
                .contains("afresh")
        );
    }
}
