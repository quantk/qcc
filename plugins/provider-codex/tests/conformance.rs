//! The bridge replayed against traffic recorded from codex-cli 0.166.0 through the real wasm host
//! and assembler. Each `fixtures/*.ndjson` has a `.timeline.jsonl` golden next to it.

use std::path::PathBuf;
use std::sync::Arc;

use qcc_domain::{EventPayload, InteractionResolution, ItemShape, ItemStatus, TurnStatus};
use qcc_plugin_testkit::{Harness, ScriptStep, ScriptedProcesses};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)
}

fn replay(names: &[&str]) -> (Harness, Arc<ScriptedProcesses>) {
    let recordings: Vec<String> = names
        .iter()
        .map(|name| std::fs::read_to_string(fixture(&format!("{name}.ndjson"))).unwrap())
        .collect();
    let processes = ScriptedProcesses::from_recordings(recordings.iter().map(String::as_str));
    let harness = Harness::bundled("provider-codex").processes(processes.clone()).build();
    (harness, processes)
}

fn golden(harness: &Harness, name: &str) {
    harness.assert_conformant();
    harness.assert_golden(fixture(&format!("{name}.timeline.jsonl")));
}

fn command(harness: &Harness) -> (String, Option<i32>, ItemStatus) {
    harness
        .completed_items()
        .into_iter()
        .find_map(|item| match item.shape {
            ItemShape::Command { command, exit_code, .. } => {
                Some((command, exit_code, item.status))
            }
            _ => None,
        })
        .expect("a command item")
}

fn sent_methods(processes: &ScriptedProcesses) -> Vec<String> {
    processes
        .stdin_messages()
        .iter()
        .map(|message| message["method"].as_str().unwrap_or("response").to_owned())
        .collect()
}

#[test]
fn basic_turn() {
    let (mut harness, processes) = replay(&["basic"]);
    harness.start(Some("Reply with exactly: pong")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "basic");
    assert_eq!(harness.agent_messages(), ["pong"]);
    assert_eq!(
        harness.thread().provider_session.as_deref(),
        Some("01a1de76-7974-79d2-83bc-e0f6ca5b0025")
    );

    let spawn = &processes.spawns()[0];
    assert_eq!(
        (spawn.program.as_str(), &spawn.args[..]),
        ("codex", &["app-server".to_owned()][..])
    );
    assert_eq!(
        sent_methods(&processes),
        [
            "initialize",
            "initialized",
            "thread/start",
            "account/rateLimits/read",
            "skills/list",
            "turn/start"
        ]
    );
    let thread_start = &processes.stdin_messages()[2]["params"];
    assert_eq!(thread_start["cwd"], "/work");
    // Sandboxing and approvals are the user's Codex configuration, not ours.
    assert!(thread_start.get("sandbox").is_none());
}

#[test]
fn command_approved() {
    let (mut harness, processes) = replay(&["approve"]);
    harness.start(Some("Run the shell command `touch made.txt`")).unwrap();
    harness.wait_until("the approval request", |h| h.pending_interaction().is_some());
    assert_eq!(harness.turn_statuses(), [], "the turn waits for the answer");
    let (item_id, request) = harness
        .events()
        .iter()
        .find_map(|event| match &event.payload {
            EventPayload::InteractionRequested { item_id, request, .. } => {
                Some((item_id.clone(), serde_json::to_value(request).unwrap()))
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(request["title"], "May I run the requested command to create made.txt?");
    assert!(request["detail"].as_str().unwrap().ends_with("'touch made.txt'"));

    harness.resolve(InteractionResolution::Selected { option_id: "accept".into() }).unwrap();
    harness.wait_turns(1);
    golden(&harness, "approve");

    let (command_line, exit_code, status) = command(&harness);
    assert!(command_line.ends_with("'touch made.txt'"));
    assert_eq!((exit_code, status), (Some(0), ItemStatus::Completed));
    let ran = harness
        .completed_items()
        .into_iter()
        .find(|item| matches!(item.shape, ItemShape::Command { .. }))
        .unwrap();
    assert_eq!(item_id, Some(ran.id));
    assert_eq!(harness.agent_messages(), ["I’ll run the command.", "done"]);

    let sent = processes.stdin_messages();
    let answer = sent.iter().find(|m| m.get("result").is_some()).expect("a response");
    assert_eq!((&answer["id"], &answer["result"]["decision"]), (&0.into(), &"accept".into()));
}

#[test]
fn command_declined() {
    let (mut harness, processes) = replay(&["decline"]);
    harness.start(Some("Run the shell command `touch made.txt`")).unwrap();
    harness.wait_until("the approval request", |h| h.pending_interaction().is_some());
    harness.resolve(InteractionResolution::Selected { option_id: "decline".into() }).unwrap();
    harness.wait_turns(1);
    golden(&harness, "decline");
    let (_, exit_code, status) = command(&harness);
    assert_eq!((exit_code, status), (None, ItemStatus::Declined));
    // Declining one command does not end the turn.
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Completed, None)]);
    let sent = processes.stdin_messages();
    let answer = sent.iter().find(|m| m.get("result").is_some()).unwrap();
    assert_eq!(answer["result"]["decision"], "decline");
}

#[test]
fn interrupt_then_continue_then_resume() {
    let (mut harness, processes) = replay(&["interrupt", "resume"]);
    harness.start(Some("Write the numbers from 1 to 400")).unwrap();
    harness.wait_until("streamed text", |h| {
        h.count(|payload| matches!(payload, EventPayload::ItemTextDelta { .. })) > 0
    });

    harness.interrupt().unwrap();
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Interrupted, None)]);
    let streamed = harness.agent_messages().remove(0);
    assert!(streamed.starts_with("1\n2\n3\n"), "{streamed:?}");

    harness.input("Reply with exactly: still here").unwrap();
    harness.wait_turns(2);
    assert_eq!(harness.turn_statuses()[1], (TurnStatus::Completed, None));
    assert_eq!(harness.agent_messages().last().unwrap(), "still here");
    let session = harness.thread().provider_session.clone().unwrap();

    harness.stop().unwrap();
    assert_eq!(processes.kills(), 1);
    harness.resume(Some("What exact phrase did I ask you to reply with last time?")).unwrap();
    harness.wait_turns(3);
    golden(&harness, "interrupt-resume");
    assert_eq!(harness.agent_messages().last().unwrap(), "still here");
    assert_eq!(harness.thread().provider_session, Some(session.clone()));
    // Resuming a known thread announces nothing new.
    assert_eq!(harness.count(|p| matches!(p, EventPayload::SessionIdentified { .. })), 1);

    let sent = processes.stdin_messages();
    let interrupt = sent.iter().find(|m| m["method"] == "turn/interrupt").expect("turn/interrupt");
    assert_eq!(interrupt["params"]["turnId"], "01a1de77-21f4-71e2-b473-e126ee77ae82");
    let resume = sent.iter().find(|m| m["method"] == "thread/resume").expect("thread/resume");
    assert_eq!(resume["params"]["threadId"], session.as_str());
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn a_dying_agent_fails_the_turn_with_its_last_words() {
    let processes = ScriptedProcesses::new([vec![
        ScriptStep::AwaitStdin,
        ScriptStep::line(r#"{"id":1,"result":{}}"#),
        ScriptStep::AwaitMessage("method:thread/start".into()),
        ScriptStep::line(r#"{"id":2,"result":{"thread":{"id":"th"}}}"#),
        ScriptStep::AwaitMessage("method:turn/start".into()),
        ScriptStep::Stderr(b"thread 'main' panicked\nerror: stream disconnected\n".to_vec()),
        ScriptStep::Exit(Some(101)),
    ]]);
    let mut harness = Harness::bundled("provider-codex").processes(processes).build();
    harness.start(Some("hello")).unwrap();
    harness.wait_turns(1);
    harness.assert_conformant();
    let reason = "codex exited with code 101: error: stream disconnected";
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Failed, Some(reason.into()))]);
    assert!(harness.input("anyone?").is_err());
}

#[test]
fn a_message_sent_mid_turn_is_steered_into_it() {
    let (mut harness, processes) = replay(&["steer"]);
    harness.start(Some("First run `cat note.txt`, then run `cat other.txt`, then count")).unwrap();
    harness.wait_until("the turn to start", |h| {
        h.count(|payload| matches!(payload, EventPayload::TurnStarted { .. })) > 0
    });
    harness.steer("Also end your answer with the word BANANA.").unwrap();
    harness.wait_turns(1);
    golden(&harness, "steer");

    assert_eq!(harness.count(|p| matches!(p, EventPayload::TurnStarted { .. })), 1);
    assert!(harness.agent_messages().last().unwrap().ends_with("BANANA"));
    let sent = processes.stdin_messages();
    let steer = sent.iter().find(|m| m["method"] == "turn/steer").expect("turn/steer");
    // Codex only accepts a steer that names the turn it is meant for.
    assert_eq!(steer["params"]["expectedTurnId"], "01a1de9e-fd6e-7770-a949-51ee730040f4");
    assert_eq!(sent.iter().filter(|m| m["method"] == "turn/start").count(), 1);
}

#[test]
fn usage_limits() {
    let (mut harness, processes) = replay(&["limits"]);
    harness.start(Some("Reply with exactly: ok")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "limits");
    assert_eq!(harness.agent_messages(), ["ok"]);

    let reports = harness.rate_limits();
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert!(reports[0].complete);
    assert!(!reports[1].complete);
    for report in reports {
        assert_eq!(report.plan.as_deref(), Some("prolite"));
        let window = &report.windows[0];
        assert_eq!(
            (window.id.as_str(), window.label.as_str(), window.used_percent),
            ("codex:primary", "Weekly", 4)
        );
        assert_eq!(window.window_minutes, Some(10_080));
        assert_eq!(window.resets_at, Some(1_795_158_968_000));
    }
    assert!(sent_methods(&processes).iter().any(|m| m == "account/rateLimits/read"));
}

#[test]
fn usage_limits_are_read_without_a_session() {
    let recording = std::fs::read_to_string(fixture("limits.ndjson")).unwrap();
    let answer = recording
        .lines()
        .map(|entry| {
            let entry: serde_json::Value = serde_json::from_str(entry).unwrap();
            entry["line"].as_str().unwrap().to_owned()
        })
        .find(|line| line.contains("\"id\":\"qcc-rate-limits\",\"result\""))
        .unwrap()
        // The probe numbers its question after the handshake.
        .replace("\"id\":\"qcc-rate-limits\"", "\"id\":2");
    let processes = ScriptedProcesses::new([vec![
        ScriptStep::AwaitMessage("method:account/rateLimits/read".into()),
        ScriptStep::line(&answer),
    ]]);
    let mut harness = Harness::bundled("provider-codex").processes(processes.clone()).build();
    let outcome = harness.call(qcc_plugin_testkit::ProviderRequest::ReadRateLimits).unwrap();
    let qcc_plugin_testkit::Outcome::RateLimits(limits) = outcome else {
        panic!("not limits: {outcome:?}");
    };
    assert!(limits.complete);
    assert_eq!(limits.windows.len(), 1);
    assert_eq!(processes.spawns()[0].args, ["app-server"]);
}

/// The agent sleeping within its turn waits on a timer until it wakes.
#[test]
fn a_sleep_is_a_wait_until_the_agent_wakes() {
    let (mut harness, _) = replay(&["sleep"]);
    harness.start(Some("Sleep for 5 seconds, then say awake")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "sleep");
    let waits: Vec<Vec<(String, Option<u64>)>> = harness
        .events()
        .iter()
        .filter_map(|event| match &event.payload {
            EventPayload::WaitsChanged { waits } => {
                Some(waits.iter().map(|wait| (wait.label.clone(), wait.at)).collect())
            }
            _ => None,
        })
        .collect();
    assert_eq!(waits, [vec![("Sleeping".to_owned(), Some(1_796_319_672_327))], vec![]]);
    assert_eq!(harness.agent_messages(), ["awake"]);
}

/// A sub-agent runs in a thread of its own on the same connection: its steps go
/// under the item that started it, and its turn's end does not end the main turn.
#[test]
fn a_sub_agent_steps_under_the_item_that_started_it() {
    let (mut harness, _) = replay(&["subagent"]);
    harness.start(Some("Spawn one sub-agent")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "subagent");
    let items = harness.completed_items();
    let spawn = items
        .iter()
        .find(|item| matches!(&item.shape, ItemShape::Tool { subagent: Some(_), .. }))
        .expect("the item that started the sub-agent");
    let ItemShape::Tool { subagent: Some(subagent), output, .. } = &spawn.shape else {
        unreachable!()
    };
    assert_eq!(subagent.description, "read readme");
    assert_eq!(output.as_deref(), Some("The answer is 42."));
    let steps: Vec<&str> = items
        .iter()
        .filter(|item| item.parent.as_ref() == Some(&spawn.id))
        .map(|item| match &item.shape {
            ItemShape::FileRead { .. } => "read",
            ItemShape::AgentMessage { .. } => "message",
            _ => "other",
        })
        .collect();
    assert_eq!(steps, ["read", "message"]);
    // The main agent's own answer comes after its sub-agent's turn ended, in its turn.
    assert_eq!(harness.agent_messages().last().map(String::as_str), Some("The answer is 42."));
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Completed, None)]);
}

/// Where in the timeline a command and the turns around it end.
fn ends(harness: &Harness) -> Vec<String> {
    harness
        .events()
        .iter()
        .filter_map(|event| match &event.payload {
            EventPayload::ItemCompleted { item, .. }
                if matches!(item.shape, ItemShape::Command { .. }) =>
            {
                Some(format!("command {:?}", item.status))
            }
            EventPayload::TurnCompleted { status, .. } => Some(format!("turn {status:?}")),
            _ => None,
        })
        .collect()
}

fn count_to_25(harness: &Harness) {
    let item = harness
        .completed_items()
        .into_iter()
        .find(|item| matches!(item.shape, ItemShape::Command { .. }))
        .unwrap();
    assert!(item.in_background());
    let ItemShape::Command { output, exit_code, .. } = &item.shape else { unreachable!() };
    let lines = |from: usize| (from..=25).map(|n| format!("LINE{n}\n")).collect::<String>();
    // Codex does not stream what a command printed before it reported it running.
    assert_eq!(harness.printed(&item.id), lines(2));
    assert_eq!((output.as_deref(), *exit_code), (Some(lines(1).as_str()), Some(0)));
}

/// Codex goes on past a command that takes long: it runs on after the turn, and what it
/// prints and how it ends belong to the same step.
#[test]
fn a_command_outlives_its_turn() {
    let (mut harness, _) = replay(&["background"]);
    harness.start(Some("Count to 25 in the background")).unwrap();
    harness.wait_until("the command to end", |h| ends(h).len() == 2);
    golden(&harness, "background");
    assert_eq!(ends(&harness), ["turn Completed", "command Completed"]);
    count_to_25(&harness);
}

/// An interrupt ends the turn and leaves the command running.
#[test]
fn an_interrupt_leaves_a_background_command_running() {
    let (mut harness, _) = replay(&["background-interrupt"]);
    harness.start(Some("Count to 25 in the background")).unwrap();
    harness.wait_turns(1);
    harness.input("Without tools write a 400 word story.").unwrap();
    harness.wait_until("the second turn's text", |h| {
        h.agent_messages().len() == 2
            && h.count(|p| matches!(p, EventPayload::ItemTextDelta { .. })) > 60
    });
    harness.interrupt().unwrap();
    harness.wait_until("the command to end", |h| ends(h).len() == 3);
    golden(&harness, "background-interrupt");
    assert_eq!(ends(&harness), ["turn Completed", "turn Interrupted", "command Completed"]);
    count_to_25(&harness);
}

/// The user stops the command the turn waits for: Codex is told how it ended, and the turn
/// goes on.
#[test]
fn a_command_is_stopped_within_its_turn() {
    let (mut harness, processes) = replay(&["stop-command"]);
    harness.start(Some("Count to 25")).unwrap();
    harness.wait_until("the command to run", |h| h.running_task().is_some());
    let task = harness.running_task().unwrap();
    assert!(task.can_stop && !task.background);
    harness.stop_task(&task.id).unwrap();
    harness.wait_turns(1);
    golden(&harness, "stop-command");
    assert!(sent_methods(&processes).contains(&"thread/backgroundTerminals/terminate".to_owned()));
    let stopped = &harness.thread().stopped;
    assert_eq!((stopped.len(), &stopped[0].id, stopped[0].background), (1, &task.id, false));
    assert_eq!(command(&harness).2, ItemStatus::Failed);
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Completed, None)]);
}

/// A terminal left running is shown and can be stopped, but the thread is done without it:
/// nothing brings Codex back when it ends.
#[test]
fn a_terminal_left_running_does_not_keep_the_thread_from_being_done() {
    let (mut harness, _) = replay(&["background"]);
    harness.start(Some("Count to 25 in the background")).unwrap();
    harness.wait_until("the command to end", |h| ends(h).len() == 2);
    let waits: Vec<Vec<(bool, bool)>> = harness
        .events()
        .iter()
        .filter_map(|event| match &event.payload {
            EventPayload::WaitsChanged { waits } => {
                Some(waits.iter().map(|wait| (wait.passive, wait.can_stop)).collect())
            }
            _ => None,
        })
        .collect();
    assert_eq!(waits, [vec![(true, true)], vec![]]);
}
