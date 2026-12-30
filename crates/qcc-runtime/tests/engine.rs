use qcc_domain::{
    Delta, EventPayload, InteractionRequest, InteractionResolution, ItemKey, ItemShape, ItemStatus,
    ItemTask, McpServerStatus, McpState, Question, QuestionAnswer, TextChannel, Thread,
    ThreadEvent, ThreadStatus, TurnStatus, WaitKind, WaitReport,
};
use qcc_runtime::{
    EngineError, NewThread, SequentialMint, Supervisor, SupervisorError, ThreadEngine, Timeline,
};

fn supervisor() -> Supervisor {
    Supervisor::new(|| Box::new(SequentialMint::default()))
}

fn new_thread(id: &str) -> NewThread {
    NewThread {
        id: id.into(),
        provider: "echo".into(),
        cwd: "/work".into(),
        environment: None,
        model: None,
        effort: None,
        parent: None,
        project: None,
        permission_mode: None,
        skills_enabled: Vec::new(),
        skills_disabled: Vec::new(),
        started_by: None,
        hidden: false,
        automation: None,
        fork: None,
    }
}

fn types(events: &[ThreadEvent]) -> Vec<String> {
    events
        .iter()
        .map(|event| {
            let value = serde_json::to_value(event).unwrap();
            value["type"].as_str().unwrap().to_owned()
        })
        .collect()
}

fn text(text: &str) -> Delta {
    Delta::ItemTextDelta {
        parent: None,
        key: ItemKey::Stream("assistant".into()),
        channel: TextChannel::AgentMessage,
        text: text.into(),
    }
}

/// Replaying the journal must rebuild the projection the engine holds.
fn assert_projection(journal: &[ThreadEvent], thread: &Thread) {
    let EventPayload::ThreadCreated { thread: mut replayed } = journal[0].payload.clone() else {
        panic!("the first event must be thread/created");
    };
    for event in journal {
        replayed.apply(event);
    }
    assert_eq!(replayed.as_ref(), thread);
    for (index, event) in journal.iter().enumerate() {
        assert_eq!(event.seq, index as u64 + 1, "seq has no gaps");
    }
    assert_eq!(Timeline::check(journal.iter().map(|e| &e.payload)), vec![]);
}

#[test]
fn a_turn_drives_status_and_projection() {
    let mut supervisor = supervisor();
    let id = "t1".into();
    let mut journal = supervisor.create(new_thread("t1"), 100).unwrap();
    assert_eq!(types(&journal), ["thread/created"]);
    assert_eq!(
        supervisor.create(new_thread("t1"), 100),
        Err(SupervisorError::ThreadExists("t1".into()))
    );

    let engine = supervisor.engine(&id).unwrap();
    assert!(!engine.session_live());
    journal.extend(engine.submit_input("\n  fix the bug  \nplease".into(), 110));
    journal.extend(engine.session_started(Some("sess-1".into()), false, 120));
    assert!(engine.session_live());

    let events = engine.apply_deltas([Delta::TurnOpen, text("ok")], 130);
    assert_eq!(
        types(&events),
        ["turn/started", "item/started", "item/text/delta", "thread/status"]
    );
    assert_eq!(engine.thread().status, ThreadStatus::Active);
    journal.extend(events);

    let events = engine.apply_deltas(
        [Delta::TurnBoundary {
            status: TurnStatus::Completed,
            error: None,
            claim_if_idle: false,
            point: None,
        }],
        140,
    );
    assert_eq!(types(&events), ["item/completed", "turn/completed", "thread/status"]);
    journal.extend(events);

    let thread = engine.thread().clone();
    assert_eq!(thread.status, ThreadStatus::Idle);
    assert_eq!(thread.title.as_deref(), Some("fix the bug"));
    assert_eq!(thread.provider_session.as_deref(), Some("sess-1"));
    assert_eq!((thread.created_at, thread.updated_at), (100, 140));
    assert_projection(&journal, &thread);
}

#[test]
fn mcp_servers_are_kept_whole_and_forgotten_with_the_session() {
    let mut supervisor = supervisor();
    let mut journal = supervisor.create(new_thread("t1"), 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    journal.extend(engine.session_started(None, false, 2));
    let status = |name: &str, state: McpState| Delta::McpStatus {
        server: McpServerStatus { name: name.into(), state, error: None },
    };

    let events = engine.apply_deltas(
        [
            status("docs", McpState::Starting),
            status("web", McpState::Starting),
            status("docs", McpState::Ready),
            // Said again: nothing changed, nothing recorded.
            status("docs", McpState::Ready),
        ],
        3,
    );
    assert_eq!(types(&events), ["mcp/servers", "mcp/servers", "mcp/servers"]);
    journal.extend(events);
    let states: Vec<_> =
        engine.thread().mcp_servers.iter().map(|s| (s.name.as_str(), s.state)).collect();
    assert_eq!(states, [("docs", McpState::Ready), ("web", McpState::Starting)]);
    // Connecting is not something the thread did.
    assert_eq!(engine.thread().updated_at, 2);

    let events = engine.apply_deltas([Delta::SessionReset, status("web", McpState::Failed)], 4);
    assert_eq!(types(&events), ["mcp/servers", "mcp/servers"]);
    journal.extend(events);
    assert_eq!(engine.thread().mcp_servers.len(), 1);
    let events = engine.apply_deltas([Delta::SessionReset, Delta::SessionReset], 5);
    assert_eq!(types(&events), ["mcp/servers"]);
    journal.extend(events);
    assert!(engine.thread().mcp_servers.is_empty());
    assert_projection(&journal, &engine.thread().clone());
}

#[test]
fn the_agent_names_the_thread_until_it_is_named_in_qcc() {
    let mut supervisor = supervisor();
    let mut journal = supervisor.create(new_thread("t1"), 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    journal.extend(engine.submit_input("fix the bug please".into(), 2));
    journal.extend(engine.session_started(None, false, 3));
    assert_eq!(engine.thread().title.as_deref(), Some("fix the bug please"));
    let titled = |title: &str| Delta::SessionTitle { title: title.into() };

    let events = engine.apply_deltas([titled("  Fixing the parser bug \n")], 4);
    assert_eq!(types(&events), ["session/title"]);
    journal.extend(events);
    assert_eq!(engine.thread().title.as_deref(), Some("Fixing the parser bug"));
    // Naming is not something the thread did.
    assert_eq!(engine.thread().updated_at, 3);
    // The same name again, or none, changes nothing.
    assert!(engine.apply_deltas([titled("Fixing the parser bug"), titled("  ")], 5).is_empty());

    journal.extend(engine.set_title("parser".into(), 6));
    assert!(engine.thread().named);
    assert!(engine.apply_deltas([titled("Something else")], 7).is_empty());
    assert_eq!(engine.thread().title.as_deref(), Some("parser"));
    assert_projection(&journal, &engine.thread().clone());
}

#[test]
fn the_session_says_what_model_it_runs_until_another_is_chosen() {
    let mut supervisor = supervisor();
    let mut journal = supervisor.create(new_thread("t1"), 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    journal.extend(engine.session_started(None, false, 2));
    let running = |model: &str, effort: Option<&str>| Delta::SessionModel {
        model: Some(model.into()),
        effort: effort.map(Into::into),
    };

    let events = engine.apply_deltas([running("big-pickle", None)], 3);
    assert_eq!(types(&events), ["session/model"]);
    journal.extend(events);
    assert!(engine.apply_deltas([running("big-pickle", None)], 4).is_empty());
    journal.extend(engine.apply_deltas([running("big-pickle", Some("high"))], 5));
    let thread = engine.thread();
    assert_eq!(
        (
            thread.model.as_deref(),
            thread.session_model.as_deref(),
            thread.session_effort.as_deref()
        ),
        (None, Some("big-pickle"), Some("high"))
    );

    journal.extend(engine.set_agent("echo".into(), Some("other".into()), None, 6));
    assert_eq!(engine.thread().session_model, None);
    assert_projection(&journal, &engine.thread().clone());
}

#[test]
fn the_session_s_commands_last_as_long_as_it() {
    let mut supervisor = supervisor();
    supervisor.create(new_thread("t1"), 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    let command = |name: &str| qcc_domain::AgentCommand {
        name: name.into(),
        description: String::new(),
        argument_hint: None,
        source: None,
    };
    assert_eq!(engine.session_commands(), None);
    let _ = engine.session_started(None, false, 2);
    let events =
        engine.apply_deltas([Delta::SessionCommands { commands: vec![command("init")] }], 3);
    assert!(events.is_empty(), "commands never reach the timeline");
    assert_eq!(engine.session_commands().map(<[_]>::len), Some(1));
    let _ = engine.apply_deltas([Delta::SessionReset], 4);
    assert_eq!(engine.session_commands(), None);
    let _ = engine.apply_deltas([Delta::SessionCommands { commands: vec![command("review")] }], 5);
    let _ = engine.apply_deltas([Delta::SessionEnded { reason: None }], 6);
    assert_eq!(engine.session_commands(), None);
}

fn wait(id: &str, kind: WaitKind, at: Option<u64>, after_ms: Option<u64>) -> WaitReport {
    WaitReport {
        id: id.into(),
        kind,
        label: format!("wait {id}"),
        at,
        after_ms,
        every: None,
        can_stop: true,
        passive: false,
    }
}

#[test]
fn waits_are_kept_whole_and_go_with_the_session() {
    let mut supervisor = supervisor();
    let mut journal = supervisor.create(new_thread("t1"), 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    journal.extend(engine.session_started(None, false, 2));

    let timer = wait("w", WaitKind::Timer, Some(60_000), None);
    let monitor = wait("m", WaitKind::Monitor, None, Some(300_000));
    let events = engine.apply_deltas(
        [
            Delta::Waits { waits: vec![timer.clone()] },
            Delta::Waits { waits: vec![timer.clone(), monitor.clone()] },
        ],
        1_000,
    );
    assert_eq!(types(&events), ["thread/waits", "thread/waits"]);
    journal.extend(events);
    let at: Vec<_> = engine.thread().waits.iter().map(|w| (w.id.as_str(), w.at)).collect();
    // The monitor gives up five minutes after the agent said it started.
    assert_eq!(at, [("w", Some(60_000)), ("m", Some(301_000))]);
    // Waiting is not something the thread did.
    assert_eq!(engine.thread().updated_at, 2);

    // Said again later: nothing changed, the monitor keeps its time.
    let again = Delta::Waits { waits: vec![timer.clone(), monitor.clone()] };
    assert!(engine.apply_deltas([again], 9_000).is_empty());
    journal.extend(engine.apply_deltas([Delta::Waits { waits: vec![monitor] }], 9_500));
    assert_eq!(engine.thread().waits.len(), 1);

    // The session ends: nothing it waited on will come back.
    journal.extend(engine.session_released(None, 10_000));
    assert!(engine.thread().waits.is_empty());
    assert_projection(&journal, &engine.thread().clone());

    // Nor does anything a session that died waited on.
    journal.extend(engine.session_started(None, true, 11_000));
    journal.extend(engine.apply_deltas([Delta::Waits { waits: vec![timer] }], 11_000));
    assert_eq!(engine.thread().waits.len(), 1);
    journal.extend(engine.session_failed("agent crashed".into(), 12_000));
    assert!(engine.thread().waits.is_empty());
    assert_projection(&journal, &engine.thread().clone());
}

fn turn_over(status: TurnStatus) -> Delta {
    Delta::TurnBoundary { status, error: None, claim_if_idle: false, point: None }
}

fn tool(open: bool, background: bool) -> Vec<Delta> {
    let key = ItemKey::Provider(format!("tool-{background}"));
    let shape =
        ItemShape::Command { command: "make".into(), cwd: None, output: None, exit_code: None };
    if !open {
        let status = ItemStatus::Completed;
        return vec![Delta::ItemClose { key, shape, status, parent: None }];
    }
    let task = ItemTask { id: "9".into(), background, can_stop: true };
    vec![Delta::ItemOpen { key: key.clone(), shape, parent: None }, Delta::ItemTask { key, task }]
}

/// A thread whose agent has a session.
fn with_session(supervisor: &mut Supervisor) -> &mut ThreadEngine {
    supervisor.create(new_thread("t1"), 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    engine.session_started(None, false, 2);
    engine
}

fn build(passive: bool) -> Delta {
    let build = WaitReport { passive, ..wait("b", WaitKind::Command, None, None) };
    Delta::Waits { waits: vec![build] }
}

const NO_WAITS: Delta = Delta::Waits { waits: Vec::new() };

#[test]
fn a_turn_is_due_once_what_the_agent_waited_on_ended() {
    let mut supervisor = supervisor();
    let engine = with_session(&mut supervisor);
    engine.apply_deltas([Delta::TurnOpen, build(false), turn_over(TurnStatus::Completed)], 3);
    assert_eq!(engine.wake_due(), None, "it still waits");
    engine.apply_deltas([NO_WAITS], 4);
    let wake = engine.wake_due().expect("the agent comes back for the build");
    // Its item closes after the wait is over, as Claude Code has it.
    engine.apply_deltas(tool(true, true), 5);
    engine.apply_deltas(tool(false, true), 5);
    assert_eq!(engine.wake_due(), Some(wake));
    engine.apply_deltas([Delta::TurnOpen], 6);
    assert_eq!(engine.wake_due(), None);
    engine.apply_deltas([text("green"), turn_over(TurnStatus::Completed)], 7);
    assert_eq!(engine.wake_due(), None, "it was taken up");

    // The turn does not come: whoever counts the time gives up on it, and only on it.
    engine.apply_deltas([build(false), NO_WAITS], 8);
    let next = engine.wake_due().unwrap();
    engine.wake_missed(wake);
    assert_eq!(engine.wake_due(), Some(next));
    engine.wake_missed(next);
    assert_eq!(engine.wake_due(), None);

    // The agent does not come back for what it left running.
    engine.apply_deltas([build(true), NO_WAITS], 9);
    assert_eq!(engine.wake_due(), None);
}

#[test]
fn a_wait_that_ends_within_a_turn_is_taken_up_there_or_in_the_next_one() {
    let mut supervisor = supervisor();
    let engine = with_session(&mut supervisor);
    let mut turn = |after: Vec<Delta>| {
        engine.apply_deltas([Delta::TurnOpen, build(false)], 3);
        engine.apply_deltas([NO_WAITS], 4);
        assert_eq!(engine.wake_due(), None, "a turn runs");
        engine.apply_deltas(after, 5);
        engine.apply_deltas([text("Waiting."), turn_over(TurnStatus::Completed)], 6);
        engine.wake_due().is_some()
    };
    assert!(turn(Vec::new()), "nothing but words since: the agent may not have heard");
    let make = [tool(true, false), tool(false, false)].concat();
    assert!(!turn(make), "it heard along with the result of its tool");
}

#[test]
fn no_turn_is_due_from_a_session_that_ended_or_after_a_turn_cut_short() {
    let mut supervisor = supervisor();
    let engine = with_session(&mut supervisor);
    engine.apply_deltas([build(false), NO_WAITS], 3);
    assert!(engine.wake_due().is_some());
    engine.session_released(None, 4);
    assert_eq!(engine.wake_due(), None);
    engine.session_started(None, true, 5);
    assert_eq!(engine.wake_due(), None, "another session knows nothing of it");

    engine.apply_deltas([build(false), NO_WAITS], 6);
    engine.session_failed("agent crashed".into(), 7);
    assert_eq!(engine.wake_due(), None);

    engine.session_started(None, true, 8);
    engine.apply_deltas(
        [Delta::TurnOpen, build(false), turn_over(TurnStatus::Interrupted), NO_WAITS],
        9,
    );
    assert_eq!(engine.wake_due(), None);
}

#[test]
fn mcp_servers_kept_off_are_a_sorted_list() {
    let mut supervisor = supervisor();
    let mut journal = supervisor.create(new_thread("t1"), 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    let events = engine.set_mcp_disabled(names(&["web", "docs", "web"]), 2);
    assert_eq!(types(&events), ["thread/mcp-disabled"]);
    journal.extend(events);
    assert_eq!(engine.thread().mcp_disabled, ["docs", "web"]);
    assert!(engine.set_mcp_disabled(names(&["docs", "web"]), 3).is_empty());
    journal.extend(engine.set_mcp_disabled(Vec::new(), 4));
    assert!(engine.thread().mcp_disabled.is_empty());
    assert_projection(&journal, &engine.thread().clone());
}

#[test]
fn failed_session_settles_open_work_and_recovers_on_next_start() {
    let mut supervisor = supervisor();
    let mut journal = supervisor.create(new_thread("t1"), 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    journal.extend(engine.session_started(None, false, 2));
    journal.extend(engine.apply_deltas([Delta::TurnOpen, text("partial")], 3));

    let events = engine.session_failed("agent crashed".into(), 4);
    assert_eq!(
        types(&events),
        ["provider/error", "item/completed", "turn/completed", "thread/status"]
    );
    assert!(matches!(
        &events[2].payload,
        EventPayload::TurnCompleted { status: TurnStatus::Failed, error: Some(e), .. } if e == "agent crashed"
    ));
    assert_eq!(engine.thread().status, ThreadStatus::Failed);
    assert!(!engine.session_live());
    journal.extend(events);

    let events = engine.session_started(None, true, 5);
    assert_eq!(types(&events), ["session/started", "thread/status"]);
    assert_eq!(engine.thread().status, ThreadStatus::Idle);
    journal.extend(events);
    assert_projection(&journal, &engine.thread().clone());
}

#[test]
fn interaction_roundtrip() {
    let mut supervisor = supervisor();
    supervisor.create(new_thread("t1"), 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    engine.session_started(None, false, 2);
    let events = engine.apply_deltas(
        [
            Delta::TurnOpen,
            Delta::InteractionRequest {
                request_id: "p1".into(),
                item: None,
                request: InteractionRequest::Questions {
                    questions: vec![Question {
                        header: None,
                        question: "which?".into(),
                        options: vec![],
                        multi_select: false,
                        allow_text: true,
                    }],
                },
            },
        ],
        3,
    );
    let EventPayload::InteractionRequested { interaction_id, .. } = &events[1].payload else {
        panic!("expected interaction/requested, got {:?}", events[1]);
    };

    let resolution = InteractionResolution::Text { text: "that one".into() };
    let wrong = InteractionResolution::Selected { option_id: "nope".into() };
    assert!(matches!(
        engine.resolve_interaction(interaction_id.clone(), wrong, 4),
        Err(EngineError::InvalidAnswer(_))
    ));
    let resolved =
        engine.resolve_interaction(interaction_id.clone(), resolution.clone(), 4).unwrap();
    assert_eq!(resolved.request_id, "p1");
    // A single question's text is its one answer.
    assert_eq!(
        resolved.resolution,
        InteractionResolution::Answers {
            answers: vec![QuestionAnswer { selected: vec![], text: Some("that one".into()) }]
        }
    );
    assert_eq!(types(&resolved.events), ["interaction/resolved"]);
    assert_eq!(
        engine.resolve_interaction(interaction_id.clone(), resolution, 5),
        Err(EngineError::InteractionNotPending(interaction_id.clone()))
    );
}

#[test]
fn force_settle_is_a_noop_when_the_bridge_settled_itself() {
    let mut supervisor = supervisor();
    supervisor.create(new_thread("t1"), 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    engine.session_started(None, false, 2);
    engine.apply_deltas([Delta::TurnOpen, text("a")], 3);
    assert_eq!(
        types(&engine.force_settle(4)),
        ["item/completed", "turn/completed", "thread/status"]
    );
    assert_eq!(engine.force_settle(5), vec![]);

    assert_eq!(types(&engine.session_released(Some("stopped".into()), 6)), ["session/ended"]);
    assert!(!engine.session_live());
    assert_eq!(engine.session_released(None, 7), vec![]);
}

#[test]
fn restart_settles_what_the_dead_session_left_open() {
    let mut first = supervisor();
    let mut journal = first.create(new_thread("t1"), 1).unwrap();
    let engine = first.engine(&"t1".into()).unwrap();
    journal.extend(engine.session_started(Some("sess".into()), false, 2));
    journal.extend(engine.apply_deltas(
        [
            Delta::TurnOpen,
            text("thinking"),
            Delta::ItemOpen {
                parent: None,
                key: ItemKey::Provider("call".into()),
                shape: ItemShape::Command {
                    command: "sleep 100".into(),
                    cwd: None,
                    output: None,
                    exit_code: None,
                },
            },
            Delta::InteractionRequest {
                request_id: "p".into(),
                item: Some(ItemKey::Provider("call".into())),
                request: InteractionRequest::Approval {
                    title: "Run?".into(),
                    detail: None,
                    options: vec![],
                },
            },
        ],
        3,
    ));
    let persisted = engine.thread().clone();
    assert_eq!(persisted.status, ThreadStatus::Active);

    // The daemon dies here. A new one adopts the thread from the journal.
    let mut second = Supervisor::new(|| Box::new(SequentialMint::starting_after(100)));
    let events = second.recover(persisted, journal.iter().map(|e| &e.payload), 50);
    assert_eq!(
        types(&events),
        ["interaction/resolved", "item/completed", "turn/completed", "thread/status"]
    );
    assert_eq!(events[0].seq, journal.last().unwrap().seq + 1);
    journal.extend(events);

    let engine = second.engine(&"t1".into()).unwrap();
    assert!(!engine.session_live());
    let thread = engine.thread().clone();
    assert_eq!(thread.status, ThreadStatus::Idle);
    assert_eq!(thread.provider_session.as_deref(), Some("sess"));
    assert_projection(&journal, &thread);

    // The thread keeps working: the resumed session opens a new turn.
    journal.extend(engine.session_started(None, true, 60));
    journal.extend(engine.apply_deltas([Delta::TurnOpen], 61));
    assert_projection(&journal, &engine.thread().clone());
}

#[test]
fn unknown_thread() {
    let mut supervisor = supervisor();
    assert!(matches!(
        supervisor.engine(&"nope".into()),
        Err(SupervisorError::UnknownThread(id)) if id.as_str() == "nope"
    ));
}

fn boundary() -> Delta {
    Delta::TurnBoundary {
        status: TurnStatus::Completed,
        error: None,
        claim_if_idle: false,
        point: None,
    }
}

#[test]
fn queued_input_is_delivered_one_turn_at_a_time() {
    let mut supervisor = supervisor();
    let mut journal = supervisor.create(new_thread("t1"), 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    journal.extend(engine.session_started(None, false, 2));

    assert!(!engine.busy());
    journal.extend(engine.submit_input("first".into(), 3));
    // Handed to the provider, turn not open yet: already busy.
    assert!(engine.busy() && !engine.turn_open());
    journal.extend(engine.queue_input("second".into(), 4));
    journal.extend(engine.queue_input("third".into(), 5));
    assert_eq!(engine.deliver_queued(&[], 6), None, "nothing is delivered behind pending input");

    journal.extend(engine.apply_deltas([Delta::TurnOpen], 7));
    journal.extend(engine.steer_input("a nudge".into(), 8));
    assert_eq!(engine.deliver_queued(&[], 9), None, "nothing is delivered into a running turn");
    journal.extend(engine.apply_deltas([boundary()], 10));

    let (text, events) = engine.deliver_queued(&[], 11).expect("the turn is over");
    assert_eq!(text.text, "second");
    assert!(matches!(
        &events[0].payload,
        EventPayload::InputSubmitted { text, steered: false, queue_id: Some(id), .. }
            if text == "second" && id == "q_1"
    ));
    journal.extend(events);
    assert_eq!(engine.deliver_queued(&[], 12), None, "one message per turn");
    assert!(engine.has_queued_input());

    // The provider refuses it: the queue must not be stuck behind a turn that never opens.
    engine.input_rejected();
    let (text, events) = engine.deliver_queued(&[], 13).unwrap();
    assert_eq!(text.text, "third");
    journal.extend(events);
    assert!(!engine.has_queued_input());
    journal.extend(engine.apply_deltas([Delta::TurnOpen, boundary()], 14));
    assert_eq!(engine.deliver_queued(&[], 15), None);

    let wire = serde_json::to_value(&journal).unwrap();
    let inputs: Vec<String> = wire
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["type"].as_str().unwrap().starts_with("input/"))
        .map(|e| {
            format!(
                "{} {}{}",
                e["type"],
                e["text"],
                if e["steered"] == true { " steered" } else { "" }
            )
        })
        .collect();
    assert_eq!(
        inputs,
        [
            "\"input/submitted\" \"first\"",
            "\"input/queued\" \"second\"",
            "\"input/queued\" \"third\"",
            "\"input/submitted\" \"a nudge\" steered",
            "\"input/submitted\" \"second\"",
            "\"input/submitted\" \"third\"",
        ]
    );
    assert_projection(&journal, &engine.thread().clone());
}

#[test]
fn stopping_drops_the_queue_and_a_restart_keeps_it() {
    let mut first = supervisor();
    let mut journal = first.create(new_thread("t1"), 1).unwrap();
    let engine = first.engine(&"t1".into()).unwrap();
    journal.extend(engine.session_started(None, false, 2));
    journal.extend(engine.submit_input("first".into(), 3));
    journal.extend(engine.apply_deltas([Delta::TurnOpen], 4));
    journal.extend(engine.queue_input("later".into(), 5));
    let persisted = engine.thread().clone();

    // The daemon dies mid-turn: the queued message survives in the journal.
    let mut second = Supervisor::new(|| Box::new(SequentialMint::starting_after(100)));
    journal.extend(second.recover(persisted, journal.iter().map(|e| &e.payload), 50));
    let engine = second.engine(&"t1".into()).unwrap();
    assert!(engine.has_queued_input() && !engine.busy());
    let (text, events) = engine.deliver_queued(&[], 51).unwrap();
    assert_eq!(text.text, "later");
    journal.extend(events);

    journal.extend(engine.session_started(None, true, 52));
    journal.extend(engine.apply_deltas([Delta::TurnOpen], 53));
    journal.extend(engine.queue_input("never mind".into(), 54));
    let dropped = engine.drop_queued(55);
    assert_eq!(types(&dropped), ["input/dropped"]);
    journal.extend(dropped);
    assert!(!engine.has_queued_input());
    assert_eq!(engine.drop_queued(56), vec![]);
    assert_projection(&journal, &engine.thread().clone());
}

#[test]
fn permission_mode_is_part_of_the_projection() {
    use qcc_domain::PermissionMode;
    let mut supervisor = supervisor();
    let mut new = new_thread("t1");
    new.permission_mode = Some(PermissionMode::Ask);
    let mut journal = supervisor.create(new, 1).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    assert_eq!(engine.thread().permission_mode, Some(PermissionMode::Ask));

    assert_eq!(engine.set_permission_mode(Some(PermissionMode::Ask), 2), vec![]);
    let events = engine.set_permission_mode(Some(PermissionMode::AcceptEdits), 3);
    assert_eq!(
        serde_json::to_value(&events[0]).unwrap()["permission_mode"],
        "accept-edits",
        "the wire name is kebab-case"
    );
    journal.extend(events);
    journal.extend(engine.set_permission_mode(None, 4));
    assert_eq!(engine.thread().permission_mode, None);
    assert_projection(&journal, &engine.thread().clone());
    assert_eq!("auto".parse::<PermissionMode>(), Ok(PermissionMode::Auto));
    assert!("yolo".parse::<PermissionMode>().is_err());
}

#[test]
fn secret_values_never_reach_the_events_even_cut_between_chunks() {
    let mut supervisor = supervisor();
    let id = "t1".into();
    let mut journal = supervisor.create(new_thread("t1"), 100).unwrap();
    supervisor
        .set_redactor(qcc_domain::Redactor::new([("TOKEN".to_owned(), "glpat-abc123".to_owned())]));
    let engine = supervisor.engine(&id).unwrap();
    journal.extend(engine.submit_input("use glpat-abc123 please".into(), 110));
    journal.extend(engine.session_started(None, false, 120));
    journal.extend(engine.apply_deltas(
        [Delta::TurnOpen, text("the token is glpat-"), text("abc"), text("123, done")],
        130,
    ));
    journal.extend(engine.apply_deltas(
        [
            Delta::ItemTextClose {
                parent: None,
                key: ItemKey::Stream("assistant".into()),
                channel: TextChannel::AgentMessage,
                text: None,
            },
            Delta::TurnBoundary {
                status: TurnStatus::Completed,
                error: None,
                claim_if_idle: false,
                point: None,
            },
        ],
        140,
    ));
    let streamed: String = journal
        .iter()
        .filter_map(|event| match &event.payload {
            EventPayload::ItemTextDelta { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(streamed, "the token is [secret:TOKEN], done");
    let text = serde_json::to_string(&journal).unwrap();
    assert!(!text.contains("glpat-abc123"), "{text}");
    assert!(text.contains("use [secret:TOKEN] please"));
    assert!(text.contains("\"text\":\"the token is [secret:TOKEN], done\""));
    let thread = supervisor.thread(&id).unwrap();
    assert_eq!(thread.title.as_deref(), Some("use [secret:TOKEN] please"));
    assert_projection(&journal, thread);
}

#[test]
fn a_request_of_the_core_waits_like_a_providers_and_a_turn_end_cancels_it() {
    let mut supervisor = supervisor();
    let id = "t1".into();
    let mut journal = supervisor.create(new_thread("t1"), 100).unwrap();
    let engine = supervisor.engine(&id).unwrap();
    journal.extend(engine.submit_input("go".into(), 110));
    journal.extend(engine.session_started(None, false, 120));
    journal.extend(engine.apply_deltas([Delta::TurnOpen], 130));
    let request = InteractionRequest::Secret {
        name: "TOKEN".into(),
        prompt: "the GitLab token".into(),
        scope: qcc_domain::SecretScope::Global,
    };
    let (asked, events) = engine.request_interaction(request.clone(), 140);
    journal.extend(events);
    assert_eq!(engine.thread().pending_interactions.len(), 1);

    // Answered, it is gone.
    let resolved = engine
        .resolve_interaction(
            asked,
            InteractionResolution::Selected { option_id: "stored".into() },
            150,
        )
        .unwrap();
    journal.extend(resolved.events);
    assert!(engine.thread().pending_interactions.is_empty());

    // Not answered before the turn ends, it is cancelled with the turn.
    let (again, events) = engine.request_interaction(request, 160);
    journal.extend(events);
    let events = engine.apply_deltas(
        [Delta::TurnBoundary {
            status: TurnStatus::Completed,
            error: None,
            claim_if_idle: false,
            point: None,
        }],
        170,
    );
    assert!(events.iter().any(|event| matches!(
        &event.payload,
        EventPayload::InteractionResolved { interaction_id, resolution: InteractionResolution::Cancelled }
            if *interaction_id == again
    )));
    journal.extend(events);
    assert_projection(&journal, supervisor.thread(&id).unwrap());
}

#[test]
fn a_task_is_stopped_once_its_item_and_its_wait_are_gone() {
    let command = || ItemShape::Command {
        command: "npm run dev".into(),
        cwd: None,
        output: None,
        exit_code: None,
    };
    let key = || ItemKey::Provider("run".into());
    let close = |status| Delta::ItemClose { key: key(), shape: command(), status, parent: None };
    let run = |engine: &mut ThreadEngine, can_stop: bool, at: u64| {
        let task = ItemTask { id: "7".into(), background: true, can_stop };
        let mut waits = vec![wait("7", WaitKind::Command, None, None)];
        waits[0].can_stop = can_stop;
        engine.apply_deltas(
            [
                Delta::TurnOpen,
                Delta::ItemOpen { key: key(), shape: command(), parent: None },
                Delta::ItemTask { key: key(), task },
                Delta::Waits { waits },
                Delta::TurnBoundary {
                    status: TurnStatus::Completed,
                    error: None,
                    claim_if_idle: false,
                    point: None,
                },
            ],
            at,
        )
    };
    let mut supervisor = supervisor();
    let mut journal = supervisor.create(new_thread("t1"), 0).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    journal.extend(run(engine, true, 1));
    assert_eq!(engine.stop_task("8", 2), Err(EngineError::NoSuchTask("8".into())));

    let asked = engine.stop_task("7", 2).unwrap();
    assert_eq!(types(&asked), ["task/stopping"]);
    let task = engine.thread().stopping[0].clone();
    // The command itself, not what the agent calls it.
    assert_eq!((task.label.as_str(), task.background), ("npm run dev", true));
    assert!(task.item_id.is_some());
    journal.extend(asked);
    assert_eq!(engine.stop_task("7", 3).unwrap(), [], "asked already");
    journal.extend(engine.apply_deltas([Delta::Waits { waits: Vec::new() }], 4));
    assert_eq!(engine.thread().stopping.len(), 1, "its item is still open");
    let over = engine.apply_deltas([close(ItemStatus::Interrupted)], 5);
    assert_eq!(types(&over), ["item/completed", "task/stopped"]);
    journal.extend(over);
    assert_eq!(engine.thread().stopped, [task]);
    // The next message to the agent tells it.
    journal.extend(engine.submit_input("go on".into(), 6));
    assert!(engine.thread().stopped.is_empty());

    // One that ends by itself first was not stopped, and one refused goes on.
    journal.extend(run(engine, true, 7));
    journal.extend(engine.stop_task("7", 8).unwrap());
    let refused = engine.task_stop_failed("7", "no".into(), 9);
    assert_eq!(types(&refused), ["task/stop-failed"]);
    journal.extend(refused);
    assert!(engine.thread().stopping.is_empty());
    journal.extend(engine.stop_task("7", 10).unwrap());
    let ended =
        engine.apply_deltas([close(ItemStatus::Completed), Delta::Waits { waits: Vec::new() }], 11);
    assert_eq!(types(&ended), ["item/completed", "thread/waits", "task/stop-failed"]);
    journal.extend(ended);
    assert!(engine.thread().stopped.is_empty());

    journal.extend(engine.submit_input("again".into(), 12));
    journal.extend(run(engine, false, 13));
    assert_eq!(engine.stop_task("7", 14), Err(EngineError::CannotStop("npm run dev".into())));
    assert_projection(&journal, engine.thread());
}

fn print(text: &str) -> Delta {
    Delta::ItemOutputDelta { key: ItemKey::Provider("run".into()), text: text.into() }
}

#[test]
fn what_a_command_prints_is_told_live_and_not_journaled() {
    let command =
        || ItemShape::Command { command: "serve".into(), cwd: None, output: None, exit_code: None };
    let key = || ItemKey::Provider("run".into());
    let mut supervisor = supervisor();
    let mut journal = supervisor.create(new_thread("t1"), 0).unwrap();
    let engine = supervisor.engine(&"t1".into()).unwrap();
    engine.set_redactor(std::sync::Arc::new(qcc_domain::Redactor::new([(
        "TOKEN".to_owned(),
        "glpat-abc123".to_owned(),
    )])));
    let task = ItemTask { id: "7".into(), background: true, can_stop: true };
    journal.extend(engine.apply_deltas(
        [
            Delta::TurnOpen,
            Delta::ItemOpen { key: key(), shape: command(), parent: None },
            Delta::ItemTask { key: key(), task: task.clone() },
        ],
        1,
    ));
    // Known from the start: no event of its own.
    assert_eq!(types(&journal[1..]), ["turn/started", "item/started", "thread/status"]);
    assert!(matches!(&journal[2].payload, EventPayload::ItemStarted { item, .. }
        if item.task.as_ref() == Some(&task)));

    // A secret cut in two by the chunks is still found.
    for chunk in ["up with glp", "at-abc123\n", "ready\n"] {
        assert_eq!(engine.apply_deltas([print(chunk)], 2), []);
    }
    let live = engine.live_outputs();
    assert_eq!((live.len(), live[0].text.as_str()), (1, "up with [secret:TOKEN]\nready\n"));

    journal.extend(engine.apply_deltas(
        [Delta::TurnBoundary {
            status: TurnStatus::Completed,
            error: None,
            claim_if_idle: false,
            point: None,
        }],
        3,
    ));
    assert_eq!(engine.apply_deltas([print("a request\n")], 4), []);
    assert_eq!(engine.live_outputs()[0].text.lines().last(), Some("a request"));
    let before = engine.thread().clone();

    let closed = Delta::ItemClose {
        key: key(),
        shape: command(),
        status: qcc_domain::ItemStatus::Completed,
        parent: None,
    };
    // Nothing is open to print any more.
    journal.extend(engine.apply_deltas([closed, print("late\n")], 5));
    assert!(engine.live_outputs().is_empty() && !engine.has_output_updates());
    assert_eq!(types(&journal[4..]), ["turn/completed", "thread/status", "item/completed"]);
    // An old command that ends is not what the thread did last.
    assert_eq!(engine.thread().activity, before.activity);
    assert_projection(&journal, engine.thread());
}
