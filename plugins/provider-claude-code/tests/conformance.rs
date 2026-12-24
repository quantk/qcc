//! The bridge replayed against traffic recorded from Claude Code 2.1.325 (task tools:
//! 2.1.332; background work: 2.1.332, `waits-*`) through the real wasm host and assembler.

use std::path::PathBuf;
use std::sync::Arc;

use qcc_domain::{
    EventPayload, InteractionResolution, ItemShape, ItemStatus, PermissionMode, SubAgent,
    TurnStatus, WaitKind,
};
use qcc_plugin_testkit::{
    Grant, Harness, Permissions, ScriptStep, ScriptedProcesses, script_from_recording,
};
use serde_json::Value;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)
}

fn recording(name: &str) -> String {
    std::fs::read_to_string(fixture(&format!("{name}.ndjson"))).unwrap()
}

fn replay(names: &[&str]) -> (Harness, Arc<ScriptedProcesses>) {
    let recordings: Vec<String> = names.iter().map(|name| recording(name)).collect();
    let processes = ScriptedProcesses::from_recordings(recordings.iter().map(String::as_str));
    let harness = Harness::bundled("provider-claude-code").processes(processes.clone()).build();
    (harness, processes)
}

fn golden(harness: &Harness, name: &str) {
    harness.assert_conformant();
    harness.assert_golden(fixture(&format!("{name}.timeline.jsonl")));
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
        Some("9fbcae9c-fb05-4333-b6a0-9c4a46977ea7")
    );

    let spawn = &processes.spawns()[0];
    assert_eq!(spawn.program, "claude");
    assert_eq!(spawn.cwd.as_deref(), Some("/work"));
    for flag in ["-p", "stream-json", "--permission-prompt-tool", "--include-partial-messages"] {
        assert!(spawn.args.iter().any(|arg| arg == flag), "missing {flag}: {:?}", spawn.args);
    }
    assert!(!spawn.args.iter().any(|arg| arg == "--resume"));
    assert!(spawn.env.iter().any(|(name, value)| name == "QCC_THREAD_ID" && value == "thread-1"));
    assert!(!spawn.env.iter().any(|(name, _)| name == "CLAUDE_CODE_ENABLE_TODO_TOOLS"));
    assert!(!spawn.env.iter().any(|(name, _)| name == "CLAUDE_CODE_DISABLE_AUTO_MEMORY"));
    let sent = processes.stdin_messages();
    assert_eq!(sent[0]["message"]["content"], "Reply with exactly: pong");
}

#[test]
fn a_plugin_s_context_goes_with_the_skills_and_native_memory_can_be_off() {
    let (mut harness, processes) = replay(&["basic"]);
    harness.set_context(&["Memory (qcc): the index"]);
    harness.set_native_memory(false);
    harness.start(Some("Reply with exactly: pong")).unwrap();
    harness.wait_turns(1);
    let spawn = &processes.spawns()[0];
    let prompt = spawn.args.iter().position(|arg| arg == "--append-system-prompt");
    let prompt = &spawn.args[prompt.expect("a system prompt") + 1];
    assert!(prompt.ends_with("Memory (qcc): the index"), "{prompt}");
    assert!(
        spawn
            .env
            .iter()
            .any(|(name, value)| name == "CLAUDE_CODE_DISABLE_AUTO_MEMORY" && value == "1"),
        "{:?}",
        spawn.env
    );
}

#[test]
fn the_last_line_counts_without_a_newline() {
    let mut script = script_from_recording(&recording("basic"));
    let Some(ScriptStep::Stdout(last)) = script.last_mut() else { panic!("ends in output") };
    assert_eq!(last.pop(), Some(b'\n'));
    script.push(ScriptStep::Exit(Some(0)));
    let processes = ScriptedProcesses::new([script]);
    let mut harness = Harness::bundled("provider-claude-code").processes(processes).build();
    harness.start(Some("Reply with exactly: pong")).unwrap();
    harness.wait_turns(1);
    harness.assert_conformant();
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Completed, None)]);
}

#[test]
fn tool_call_that_needs_no_permission() {
    let (mut harness, _) = replay(&["tool"]);
    harness.start(Some("Run the shell command `cat note.txt`")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "tool");

    let items = harness.completed_items();
    let command = items
        .iter()
        .find_map(|item| match &item.shape {
            ItemShape::Command { command, output, .. } => Some((command, output, item.status)),
            _ => None,
        })
        .expect("a command item");
    assert_eq!(command.0, "cat note.txt");
    assert_eq!(command.1.as_deref(), Some("hello fixture"));
    assert_eq!(command.2, ItemStatus::Completed);
    assert_eq!(harness.agent_messages(), ["The command printed:\n\n```\nhello fixture\n```"]);
}

#[test]
fn permission_allowed() {
    let (mut harness, processes) = replay(&["permission-allow"]);
    harness.start(Some("Create a file named made.txt")).unwrap();
    harness.wait_until("the permission prompt", |h| h.pending_interaction().is_some());
    assert_eq!(harness.turn_statuses(), [], "the turn waits for the answer");
    let requested = harness
        .events()
        .iter()
        .find_map(|event| match &event.payload {
            EventPayload::InteractionRequested { item_id, request, .. } => {
                Some((item_id.clone(), serde_json::to_value(request).unwrap()))
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(requested.1["title"], "Allow Write?");
    assert_eq!(requested.1["detail"], "/work/made.txt");

    harness.resolve(InteractionResolution::Selected { option_id: "allow".into() }).unwrap();
    harness.wait_turns(1);
    golden(&harness, "permission-allow");

    let change = harness
        .completed_items()
        .into_iter()
        .find(|item| matches!(item.shape, ItemShape::FileChange { .. }))
        .unwrap();
    assert_eq!(requested.0, Some(change.id));
    assert_eq!(change.status, ItemStatus::Completed);
    assert_eq!(harness.agent_messages(), ["done"]);

    let response = processes
        .stdin_messages()
        .into_iter()
        .find(|message| message["type"] == "control_response")
        .unwrap();
    assert_eq!(response["response"]["response"]["behavior"], "allow");
    assert_eq!(response["response"]["response"]["updatedInput"]["content"], "ok");
}

#[test]
fn permission_denied() {
    let (mut harness, processes) = replay(&["permission-deny"]);
    harness.start(Some("Create a file named made.txt")).unwrap();
    harness.wait_until("the permission prompt", |h| h.pending_interaction().is_some());
    harness.resolve(InteractionResolution::Selected { option_id: "deny".into() }).unwrap();
    harness.wait_turns(1);
    golden(&harness, "permission-deny");

    let change = harness
        .completed_items()
        .into_iter()
        .find(|item| matches!(item.shape, ItemShape::FileChange { .. }))
        .unwrap();
    assert_eq!(change.status, ItemStatus::Declined);
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Completed, None)]);
    let response: Value = processes
        .stdin_messages()
        .into_iter()
        .find(|message| message["type"] == "control_response")
        .unwrap();
    assert_eq!(response["response"]["response"]["behavior"], "deny");
}

#[test]
fn interrupt_then_continue_then_resume() {
    let (mut harness, processes) = replay(&["interrupt", "resume"]);
    harness.start(Some("Write the numbers from 1 to 400")).unwrap();
    harness.wait_until("streamed text", |h| {
        h.count(|payload| matches!(payload, EventPayload::ItemTextDelta { .. })) > 0
    });

    harness.interrupt().unwrap();
    // The bridge settles the turn itself; the agent's late output is not replayed.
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

    let resumed = &processes.spawns()[1];
    let flag = resumed.args.iter().position(|arg| arg == "--resume").expect("--resume");
    assert_eq!(resumed.args[flag + 1], session);
    assert_eq!(harness.thread().provider_session, Some(session));
    assert_eq!(harness.agent_messages().last().unwrap(), "still here");
    assert_eq!(harness.count(|p| matches!(p, EventPayload::SessionIdentified { .. })), 1);
}

#[test]
fn a_dying_agent_fails_the_turn_with_its_last_words() {
    use qcc_plugin_testkit::ScriptStep;
    let processes = ScriptedProcesses::new([vec![
        ScriptStep::AwaitStdin,
        ScriptStep::Stderr(b"warming up\nNo conversation found with session ID: gone\n".to_vec()),
        ScriptStep::Exit(Some(1)),
    ]]);
    let mut harness = Harness::bundled("provider-claude-code").processes(processes).build();
    harness.start(Some("hello")).unwrap();
    harness.wait_turns(1);
    harness.assert_conformant();
    let reason = "claude exited with code 1: No conversation found with session ID: gone";
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Failed, Some(reason.into()))]);
    assert_eq!(harness.count(|p| matches!(p, EventPayload::SessionEnded { .. })), 1);
    assert!(harness.input("anyone?").is_err());
}

#[test]
fn a_missing_executable_fails_the_start() {
    let processes = ScriptedProcesses::new([]);
    let mut harness = Harness::bundled("provider-claude-code").processes(processes).build();
    assert!(harness.start(Some("hello")).is_err());
    harness.assert_conformant();
}

#[test]
fn a_message_sent_mid_turn_is_steered_into_it() {
    let (mut harness, processes) = replay(&["steer"]);
    harness.start(Some("First run `cat note.txt`, then run `cat other.txt`, then count")).unwrap();
    harness.steer("Also end your answer with the word BANANA.").unwrap();
    harness.wait_turns(1);
    golden(&harness, "steer");

    let sent = processes.stdin_messages();
    assert_eq!(sent.iter().filter(|message| message["type"] == "user").count(), 2);
    assert_eq!(harness.count(|p| matches!(p, EventPayload::TurnStarted { .. })), 1);
    assert!(harness.agent_messages().last().unwrap().ends_with("BANANA"));
    let steered =
        harness.count(|p| matches!(p, EventPayload::InputSubmitted { steered: true, .. }));
    assert_eq!(steered, 1);
}

#[test]
fn accept_edits_mode_applies_an_edit_without_asking_and_reports_the_patch() {
    let (mut harness, processes) = replay(&["edit"]);
    harness.set_permission_mode(Some(PermissionMode::AcceptEdits));
    harness.start(Some("In list.txt replace the line beta")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "edit");

    let args = &processes.spawns()[0].args;
    let flag = args.iter().position(|arg| arg == "--permission-mode").expect("--permission-mode");
    assert_eq!(args[flag + 1], "acceptEdits");
    assert_eq!(harness.count(|p| matches!(p, EventPayload::InteractionRequested { .. })), 0);

    let (path, diff) = harness
        .completed_items()
        .into_iter()
        .find_map(|item| match item.shape {
            ItemShape::FileChange { path, diff } => Some((path, diff)),
            _ => None,
        })
        .expect("a file change");
    assert_eq!(path, "/work/list.txt");
    assert_eq!(diff.as_deref(), Some("@@ -1,3 +1,4 @@\n alpha\n-beta\n+BETA\n+delta\n gamma"));
}

#[test]
fn each_permission_mode_maps_to_a_claude_flag() {
    let flag_for = |mode| {
        let processes = ScriptedProcesses::new([vec![]]);
        let mut harness =
            Harness::bundled("provider-claude-code").processes(processes.clone()).build();
        harness.set_permission_mode(mode);
        harness.start(None).unwrap();
        let args = processes.spawns()[0].args.clone();
        args.iter().position(|arg| arg == "--permission-mode").map(|at| args[at + 1].clone())
    };
    assert_eq!(flag_for(Some(PermissionMode::Ask)).as_deref(), Some("manual"));
    assert_eq!(flag_for(Some(PermissionMode::AcceptEdits)).as_deref(), Some("acceptEdits"));
    assert_eq!(flag_for(Some(PermissionMode::Auto)).as_deref(), Some("auto"));
    assert_eq!(flag_for(Some(PermissionMode::Full)).as_deref(), Some("bypassPermissions"));
    assert_eq!(flag_for(None), None);
}

fn limit_rows(limits: &qcc_domain::RateLimits) -> Vec<(&str, Option<&str>, u32)> {
    limits.windows.iter().map(|w| (w.id.as_str(), w.scope.as_deref(), w.used_percent)).collect()
}

#[test]
fn usage_limits() {
    let (mut harness, processes) = replay(&["limits"]);
    harness.start(Some("Reply with the single word: ok")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "limits");

    let reports = harness.rate_limits();
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert!(reports[0].complete);
    assert_eq!(reports[0].plan.as_deref(), Some("max"));
    assert_eq!(
        limit_rows(&reports[0]),
        [("five_hour", None, 42), ("seven_day", None, 44), ("seven_day:fable", Some("Fable"), 26)]
    );
    assert!(!reports[1].complete);
    assert_eq!(limit_rows(&reports[1]), [("five_hour", None, 42), ("seven_day", None, 43)]);
    assert_eq!(reports[1].windows[0].resets_at, Some(1_795_036_800_000));
    let asked = processes.stdin_messages();
    assert!(asked.iter().any(|m| m["request"]["subtype"] == "get_usage"));
}

#[test]
fn usage_limits_are_read_without_a_session() {
    let answer = recording("limits")
        .lines()
        .map(|entry| {
            serde_json::from_str::<Value>(entry).unwrap()["line"].as_str().unwrap().to_owned()
        })
        .find(|line| line.contains("rate_limits_available"))
        .unwrap()
        .replace("qcc-usage-1", "qcc-limits");
    let processes = ScriptedProcesses::new([vec![
        ScriptStep::AwaitMessage("type:control_request:get_usage".into()),
        ScriptStep::line(&answer),
    ]]);
    let mut harness = Harness::bundled("provider-claude-code").processes(processes.clone()).build();
    let outcome = harness.call(qcc_plugin_testkit::ProviderRequest::ReadRateLimits).unwrap();
    let qcc_plugin_testkit::Outcome::RateLimits(limits) = outcome else {
        panic!("not limits: {outcome:?}");
    };
    assert!(limits.complete);
    assert_eq!(limit_rows(&limits)[0], ("five_hour", None, 42));
    assert_eq!(processes.spawns()[0].program, "claude");
}

#[test]
fn the_task_list_is_followed_through_the_task_tools_and_across_a_resume() {
    use qcc_domain::{Todo, TodoStatus};

    let (mut harness, processes) = replay(&["tasks", "tasks-resume"]);
    harness.settings(&[("todo-tools", "true")]).unwrap();
    let allow = |harness: &mut Harness| {
        harness.wait_until("the permission prompt", |h| h.pending_interaction().is_some());
        harness.resolve(InteractionResolution::Selected { option_id: "allow".into() }).unwrap();
    };
    harness.start(Some("Create two tasks and do the first")).unwrap();
    allow(&mut harness);
    harness.wait_turns(1);
    let spawn = &processes.spawns()[0];
    assert!(
        spawn
            .env
            .iter()
            .any(|(name, value)| name == "CLAUDE_CODE_ENABLE_TODO_TOOLS" && value == "1"),
        "{:?}",
        spawn.env
    );
    let todo = |text: &str, status| Todo { text: text.into(), status, active_form: None };
    assert_eq!(
        harness.thread().todos,
        [todo("Write a.txt", TodoStatus::Completed), todo("Write b.txt", TodoStatus::Pending)]
    );

    harness.stop().unwrap();
    harness.resume(Some("Continue")).unwrap();
    allow(&mut harness);
    harness.wait_turns(2);
    golden(&harness, "tasks");
    assert_eq!(
        harness.thread().todos,
        [todo("Write a.txt", TodoStatus::Completed), todo("Write b.txt", TodoStatus::Completed)]
    );
    // A list that only repeats what was known is not a new item.
    let lists = harness.count(|payload| {
        matches!(payload, EventPayload::ItemCompleted { item, .. }
            if matches!(item.shape, ItemShape::Todos { .. }))
    });
    assert_eq!(lists, 6, "two created and two updates, then two updates after the resume");
}

/// Every list of waits the thread went through, in order: kind, label, when.
fn waits_seen(harness: &Harness) -> Vec<Vec<(WaitKind, String, Option<u64>)>> {
    harness
        .events()
        .iter()
        .filter_map(|event| match &event.payload {
            EventPayload::WaitsChanged { waits } => {
                Some(waits.iter().map(|wait| (wait.kind, wait.label.clone(), wait.at)).collect())
            }
            _ => None,
        })
        .collect()
}

/// A turn of the agent's own, started by something it waited on.
fn turns_of_its_own(harness: &Harness) -> usize {
    let started = harness.count(|p| matches!(p, EventPayload::TurnStarted { .. }));
    let submitted = harness.count(|p| matches!(p, EventPayload::InputSubmitted { .. }));
    started - submitted
}

#[test]
fn a_command_left_running_is_waited_on_until_it_ends() {
    let (mut harness, _) = replay(&["waits-background"]);
    harness.start(Some("Run sleep 15 in the background")).unwrap();
    harness.wait_turns(2);
    golden(&harness, "waits-background");
    let label = "Run sleep 15 then echo finished in background".to_owned();
    assert_eq!(waits_seen(&harness), [vec![(WaitKind::Command, label, None)], vec![]]);
    // Once it ended the agent took it up on its own.
    assert_eq!(turns_of_its_own(&harness), 1);
    assert!(harness.thread().waits.is_empty());
}

/// The file `waits-background`'s command prints to, in a temporary folder of its own.
#[cfg(unix)]
fn with_output_file(text: &str) -> tempfile::TempDir {
    use std::os::unix::fs::MetadataExt;

    let temp = tempfile::tempdir().unwrap();
    let uid = temp.path().metadata().unwrap().uid();
    let session = "4dca7928-b4ca-45c5-ba6c-0df4e4a1e90c";
    let tasks = temp.path().join(format!("claude-{uid}/-work/{session}/tasks"));
    std::fs::create_dir_all(&tasks).unwrap();
    std::fs::write(tasks.join("bwl6mh2v4.output"), text).unwrap();
    temp
}

#[cfg(unix)]
fn command_with_its_file(grant: Grant) -> (Harness, ItemShape) {
    let temp = with_output_file("finished\n\n[exited with code 0]\n");
    let processes = ScriptedProcesses::from_recordings([recording("waits-background").as_str()]);
    let mut harness = Harness::bundled("provider-claude-code")
        .processes(processes)
        .temp_dir(temp.path())
        .grant(grant)
        .build();
    harness.start(Some("Run sleep 15 in the background")).unwrap();
    harness.wait_turns(2);
    harness.wait_until("the command to close", |harness| {
        harness.completed_items().iter().any(|item| item.in_background())
    });
    let command = harness.completed_items().into_iter().find(|item| item.in_background()).unwrap();
    (harness, command.shape)
}

#[cfg(unix)]
#[test]
fn what_a_command_prints_is_read_from_its_file() {
    let (harness, shape) = command_with_its_file(Grant::AllRequested);
    harness.assert_conformant();
    let ItemShape::Command { output, exit_code, .. } = shape else { panic!("a command") };
    assert_eq!((output.as_deref(), exit_code), (Some("finished\n"), Some(0)));
}

#[cfg(unix)]
#[test]
fn without_the_permission_the_file_is_not_read() {
    let granted = Permissions {
        deltas: true,
        timers: true,
        kv: true,
        process: vec!["claude".into()],
        ..Permissions::default()
    };
    let (_, shape) = command_with_its_file(Grant::Only(granted));
    let ItemShape::Command { output, .. } = shape else { panic!("a command") };
    assert!(output.unwrap().starts_with("Command running in background"));
}

#[test]
fn a_monitor_is_waited_on_until_it_ends_or_gives_up() {
    let (mut harness, _) = replay(&["waits-monitor"]);
    harness.start(Some("Watch for ready.txt")).unwrap();
    harness.wait_turns(2);
    golden(&harness, "waits-monitor");
    let label = "ready.txt appearing in /work (polls every 2s)".to_owned();
    assert_eq!(
        waits_seen(&harness),
        [
            // Listed before the agent says which tool started it.
            vec![(WaitKind::Command, label.clone(), None)],
            vec![(WaitKind::Monitor, label.clone(), None)],
            // Five minutes from when it started (the harness's clock stands at 0).
            vec![(WaitKind::Monitor, label, Some(300_000))],
            vec![],
        ]
    );
    assert_eq!(turns_of_its_own(&harness), 1);
}

#[test]
fn a_stopped_command_is_no_longer_waited_on() {
    let (mut harness, _) = replay(&["waits-stop"]);
    harness.start(Some("Start sleep 300 and stop it")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "waits-stop");
    let label = "Sleep 300 seconds in background".to_owned();
    assert_eq!(waits_seen(&harness), [vec![(WaitKind::Command, label, None)], vec![]]);
}

#[test]
fn a_sub_agent_in_the_background_is_waited_on() {
    let (mut harness, _) = replay(&["waits-agent"]);
    harness.start(Some("Start a sub-agent in the background")).unwrap();
    harness.wait_turns(2);
    golden(&harness, "waits-agent");
    let label = "Run sleep 10 and reply".to_owned();
    assert_eq!(waits_seen(&harness), [vec![(WaitKind::Agent, label, None)], vec![]]);
    assert_eq!(turns_of_its_own(&harness), 1);
}

#[test]
fn a_wakeup_is_waited_on_until_it_fires() {
    let (mut harness, _) = replay(&["waits-wakeup"]);
    harness.start(Some("Wake up in a minute")).unwrap();
    harness.wait_turns(2);
    golden(&harness, "waits-wakeup");
    assert_eq!(
        waits_seen(&harness),
        [vec![(WaitKind::Timer, "test".to_owned(), Some(1_796_318_940_000))], vec![]]
    );
    assert_eq!(turns_of_its_own(&harness), 1);
}

#[test]
fn a_scheduled_prompt_is_waited_on_until_it_is_deleted() {
    let (mut harness, _) = replay(&["waits-cron"]);
    harness.start(Some("Say tick every minute")).unwrap();
    harness.wait_turns(2);
    harness.input("Now delete that cron job").unwrap();
    harness.wait_turns(3);
    golden(&harness, "waits-cron");
    let seen = waits_seen(&harness);
    assert_eq!(
        seen,
        [
            vec![(WaitKind::Schedule, "say tick".to_owned(), Some(1_796_318_891_486))],
            // It fired; when it fires next the agent does not say.
            vec![(WaitKind::Schedule, "say tick".to_owned(), None)],
            vec![],
        ]
    );
    let first = &harness
        .events()
        .iter()
        .find_map(|event| match &event.payload {
            EventPayload::WaitsChanged { waits } => Some(waits[0].clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(first.every.as_deref(), Some("Every minute"));
    assert_eq!(turns_of_its_own(&harness), 1);
}

/// Each completed item as `(kind, parent's tool name)`: what ran under which sub-agent.
fn steps(harness: &Harness) -> Vec<(String, Option<String>)> {
    let items = harness.completed_items();
    let name_of = |id: &qcc_domain::ItemId| {
        items.iter().find(|item| &item.id == id).map(|item| match &item.shape {
            ItemShape::Tool { name, .. } => name.clone(),
            other => format!("{other:?}"),
        })
    };
    items
        .iter()
        .map(|item| {
            let kind = match &item.shape {
                ItemShape::Tool { name, .. } => name.clone(),
                ItemShape::FileRead { path, .. } => format!("read {path}"),
                ItemShape::Command { command, .. } => format!("run {command}"),
                ItemShape::AgentMessage { text } => format!("say {text}"),
                ItemShape::Reasoning { .. } => "think".to_owned(),
                other => format!("{other:?}"),
            };
            (kind, item.parent.as_ref().and_then(name_of))
        })
        .collect()
}

fn subagent_of(harness: &Harness) -> SubAgent {
    harness
        .completed_items()
        .into_iter()
        .find_map(|item| match item.shape {
            ItemShape::Tool { subagent, .. } => subagent,
            _ => None,
        })
        .expect("a call that runs a sub-agent")
}

#[test]
fn a_sub_agent_steps_under_its_call() {
    let (mut harness, _) = replay(&["subagent"]);
    harness.start(Some("Use the Agent tool")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "subagent");
    let agent = Some("Agent".to_owned());
    let steps = steps(&harness);
    assert_eq!(
        steps
            .iter()
            .filter(|(_, parent)| parent == &agent)
            .map(|(kind, _)| kind.as_str())
            .collect::<Vec<_>>(),
        ["read /work/README.md", "read /work/main.rs"]
    );
    assert!(steps.iter().all(|(_, parent)| parent.is_none() || parent == &agent));
    let subagent = subagent_of(&harness);
    assert_eq!(subagent.kind.as_deref(), Some("Explore"));
    assert_eq!(subagent.wait, None);
}

#[test]
fn a_sub_agent_in_the_background_steps_under_its_call_after_the_turn() {
    let (mut harness, _) = replay(&["waits-agent"]);
    harness.start(Some("Start a sub-agent in the background")).unwrap();
    harness.wait_turns(2);
    let agent = Some("Agent".to_owned());
    let under: Vec<String> = steps(&harness)
        .into_iter()
        .filter(|(_, parent)| parent == &agent)
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(under, ["run sleep 10", "say DONE"]);
    assert_eq!(subagent_of(&harness).wait.as_deref(), Some("a8f0502018cd88fa8"));
}

/// The agent's call, settled: what the sub-agent reported back, and the sub-agent.
fn agent_call(harness: &Harness) -> (Option<String>, SubAgent) {
    harness
        .completed_items()
        .into_iter()
        .find_map(|item| match item.shape {
            ItemShape::Tool { output, subagent: Some(subagent), .. } => Some((output, subagent)),
            _ => None,
        })
        .expect("a call that runs a sub-agent")
}

/// In `auto` mode a sub-agent reports through its `SubagentHandback` tool, and its
/// call's result only points there: the report is the call's, and the hand-back is
/// no step of its own.
#[test]
fn a_report_handed_back_is_the_call_s_result() {
    let (mut harness, _) = replay(&["handback"]);
    harness.start(Some("Use the Agent tool")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "handback");
    let (report, subagent) = agent_call(&harness);
    assert_eq!(
        report.as_deref(),
        Some(
            "The README at /work/README.md is short. Its title is \"# Demo\", and its only \
             content line is: \"The answer is 42.\""
        )
    );
    assert_eq!(
        (subagent.tokens, subagent.tool_uses, subagent.duration_ms),
        (Some(20666), Some(1), Some(3148))
    );
    let agent = Some("Agent".to_owned());
    let under: Vec<String> = steps(&harness)
        .into_iter()
        .filter(|(_, parent)| parent == &agent)
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(under, ["read /work/README.md"]);
}

/// One in the background hands back after its turn ended: the report is its last word
/// under its call.
#[test]
fn a_report_handed_back_from_the_background_is_its_last_word() {
    let (mut harness, _) = replay(&["handback-background"]);
    harness.start(Some("Start a sub-agent in the background")).unwrap();
    harness.wait_turns(2);
    golden(&harness, "handback-background");
    let agent = Some("Agent".to_owned());
    let under: Vec<String> = steps(&harness)
        .into_iter()
        .filter(|(_, parent)| parent == &agent)
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(under.len(), 3, "{under:?}");
    let mut commands = under[..2].to_vec();
    commands.sort();
    assert_eq!(commands, ["run cat /work/README.md", "run sleep 5"]);
    assert!(under[2].starts_with("say The README at /work/README.md states"), "{under:?}");
    // The call's own result only tells the model how to wait for it.
    assert_eq!(agent_call(&harness).0, None);
}

/// The user stops the command the turn waits for: Claude sees it killed and goes on.
#[test]
fn a_command_is_stopped_within_its_turn() {
    let (mut harness, _) = replay(&["stop-command"]);
    harness.start(Some("Count to 30")).unwrap();
    harness.wait_until("the command to have a task", |h| h.running_task().is_some());
    let task = harness.running_task().unwrap();
    assert!(task.can_stop && !task.background);
    harness.stop_task(&task.id).unwrap();
    harness.wait_turns(1);
    golden(&harness, "stop-command");
    let stopped = &harness.thread().stopped;
    assert_eq!((stopped.len(), &stopped[0].id), (1, &task.id));
    assert_eq!(stopped[0].label, "for i in $(seq 1 30); do echo LINE$i; sleep 1; done");
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Completed, None)]);
}

/// A sub-agent in the background is stopped with whatever it runs. Claude takes that up in a
/// turn of its own, as it does when one ends by itself.
#[test]
fn a_sub_agent_in_the_background_is_stopped() {
    let (mut harness, _) = replay(&["stop-subagent"]);
    harness.start(Some("Count slowly in a sub-agent")).unwrap();
    harness.wait_until("the sub-agent's command to run", |h| h.running_task().is_some());
    // Its steps are not stopped one by one.
    assert!(!harness.running_task().unwrap().can_stop);
    let wait = harness.thread().waits[0].clone();
    assert_eq!((wait.kind, wait.can_stop, wait.passive), (WaitKind::Agent, true, false));
    harness.stop_task(&wait.id).unwrap();
    harness.wait_turns(2);
    golden(&harness, "stop-subagent");
    assert!(harness.thread().waits.is_empty() && harness.thread().stopping.is_empty());
    let stopped = &harness.thread().stopped;
    assert_eq!((stopped.len(), stopped[0].label.as_str()), (1, "Count slowly"));
    assert!(stopped[0].background && stopped[0].item_id.is_none());
    assert_eq!(turns_of_its_own(&harness), 1);
}
