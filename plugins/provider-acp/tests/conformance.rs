//! The bridge replayed against traffic recorded from opencode (`opencode acp`) through the real
//! wasm host and assembler: 1.19.4 in `fixtures/*.ndjson`, 2.0.32 in `fixtures/v2-*.ndjson`. Each
//! has a `.timeline.jsonl` golden beside it.

use std::path::PathBuf;
use std::sync::Arc;

use qcc_domain::{
    EventPayload, InteractionResolution, Item, ItemShape, ItemStatus, PermissionMode, TurnStatus,
};
use qcc_plugin_testkit::{
    Harness, Outcome, ProviderRequest, ScriptStep, ScriptedProcesses, script_from_recording,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)
}

/// What opencode 1.x's `export` of a session prints, abridged: it is run after each turn that
/// ended, because 1.x reports only a turn's last request.
const EXPORT: &str = r#"{"info": {"id": "ses"}, "messages": [
    {"info": {"role": "user"}, "parts": []},
    {"info": {"role": "assistant", "tokens": {"input": 16000, "output": 30, "reasoning": 70,
        "cache": {"read": 1800, "write": 0}}}, "parts": []},
    {"info": {"role": "assistant", "tokens": {"input": 145, "output": 3, "reasoning": 0,
        "cache": {"read": 17792, "write": 0}}}, "parts": []}]}"#;

/// What `opencode api --standalone GET /api/model` of opencode 2.x prints, abridged.
const API_MODELS: &str = r#"{"location":{"directory":"/work"},"data":[
    {"id":"glm-5.3-flash","providerID":"zai-coding-plan","capabilities":{"input":["text","image"]},
     "variants":[{"id":"low"},{"id":"high"},{"id":"max"}],"enabled":true,"limit":{"context":1000000}}]}"#;

/// The model the 2.0.32 recordings ran on.
const V2_MODEL: &str = "zai-coding-plan/glm-5.3-flash";

fn printing(text: &str) -> Vec<ScriptStep> {
    vec![ScriptStep::Stdout(text.as_bytes().to_vec()), ScriptStep::Exit(Some(0))]
}

/// Processes in spawn order: a recording's name, `export` for a session export, `version-1` or
/// `version-2` for `opencode --version`, `api-models` or `lines-models` for 2.x's or 1.x's model
/// listing.
fn replay(names: &[&str]) -> (Harness, Arc<ScriptedProcesses>) {
    let scripts = names.iter().map(|name| match *name {
        "export" => printing(EXPORT),
        "version-1" => printing("1.19.4\n"),
        "version-2" => printing("opencode v2.0.32\n"),
        "api-models" => printing(API_MODELS),
        "lines-models" => printing("opencode/big-pickle\n"),
        name => script_from_recording(
            &std::fs::read_to_string(fixture(&format!("{name}.ndjson"))).unwrap(),
        ),
    });
    let processes = ScriptedProcesses::new(scripts);
    let harness = Harness::bundled("provider-acp").processes(processes.clone()).build();
    (harness, processes)
}

fn golden(harness: &Harness, name: &str) {
    harness.assert_conformant();
    harness.assert_golden(fixture(&format!("{name}.timeline.jsonl")));
}

fn file_change(harness: &Harness) -> (String, Option<String>, ItemStatus) {
    harness
        .completed_items()
        .into_iter()
        .find_map(|item| match item.shape {
            ItemShape::FileChange { path, diff } => Some((path, diff, item.status)),
            _ => None,
        })
        .expect("a file change item")
}

#[test]
fn basic_turn() {
    let (mut harness, processes) = replay(&["basic", "export"]);
    harness.start(Some("Reply with exactly: pong")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "basic");
    assert_eq!(harness.agent_messages(), ["pong"]);
    // The agent names the session during the handshake; that is the resume handle.
    assert_eq!(
        harness.thread().provider_session.as_deref(),
        Some("ses_e218e1cb4ffe8VcDFv3Peb287P")
    );

    let spawns = processes.spawns();
    assert_eq!(
        (spawns[0].program.as_str(), &spawns[0].args[..]),
        ("opencode", &["acp".to_owned()][..])
    );
    assert_eq!(spawns[0].cwd.as_deref(), Some("/work"));
    // Its local server gets a password of its own; the agent's default needs no rules.
    let password = spawns[0]
        .env
        .iter()
        .find(|(name, _)| name == "OPENCODE_SERVER_PASSWORD")
        .map(|(_, value)| value);
    assert!(password.is_some_and(|password| password.len() >= 32), "{:?}", spawns[0].env);
    assert!(!spawns[0].env.iter().any(|(name, _)| name == "OPENCODE_CONFIG_CONTENT"));
    // 1.19 counts only the turn's last request: the session's own record says what it spent.
    assert_eq!(spawns[1].args, ["export", "ses_e218e1cb4ffe8VcDFv3Peb287P"]);
    let usage = harness.events().iter().rev().find_map(|event| match &event.payload {
        EventPayload::UsageUpdated { usage } => Some(*usage),
        _ => None,
    });
    let total = usage.unwrap().total;
    assert_eq!(
        (total.input_tokens, total.output_tokens, total.cached_input_tokens),
        (16145, 103, Some(19592))
    );
    let sent: Vec<String> = processes
        .stdin_messages()
        .iter()
        .map(|message| message["method"].as_str().unwrap().to_owned())
        .collect();
    // After the turn it asks for the title the agent gave the session.
    assert_eq!(sent, ["initialize", "session/new", "session/prompt", "session/list"]);
    assert_eq!(processes.stdin_messages()[1]["params"]["cwd"], "/work");
}

#[test]
fn tool_call_that_needs_no_permission() {
    let (mut harness, _) = replay(&["tool", "export"]);
    harness.start(Some("Create a file named made.txt")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "tool");
    let (path, _, status) = file_change(&harness);
    assert_eq!((path.as_str(), status), ("/work/made.txt", ItemStatus::Completed));
    assert_eq!(harness.agent_messages(), ["done"]);
}

#[test]
fn permission_allowed() {
    let (mut harness, processes) = replay(&["permission-allow", "export"]);
    harness.set_permission_mode(Some(PermissionMode::Ask));
    harness.start(Some("Create a file named made.txt")).unwrap();
    // Ask makes opencode ask through its own rules, which come in its environment.
    let env = &processes.spawns()[0].env;
    let config = env.iter().find(|(name, _)| name == "OPENCODE_CONFIG_CONTENT").expect("rules");
    let config: serde_json::Value = serde_json::from_str(&config.1).unwrap();
    assert_eq!(config["permission"]["*"], "ask");
    assert_eq!(config["permission"]["edit"], "ask");
    harness.wait_until("the permission request", |h| h.pending_interaction().is_some());
    assert_eq!(harness.turn_statuses(), [], "the turn waits for the answer");
    let options: Vec<String> = harness
        .events()
        .iter()
        .find_map(|event| match &event.payload {
            EventPayload::InteractionRequested { request, .. } => {
                let request = serde_json::to_value(request).unwrap();
                let options = request["options"].as_array().unwrap().clone();
                Some(options.iter().map(|o| format!("{}:{}", o["id"], o["kind"])).collect())
            }
            _ => None,
        })
        .unwrap();
    // The agent's own options, with their meaning translated.
    assert_eq!(options, ["\"once\":\"allow\"", "\"always\":\"allow\"", "\"reject\":\"deny\""]);

    harness.resolve(InteractionResolution::Selected { option_id: "once".into() }).unwrap();
    harness.wait_turns(1);
    golden(&harness, "permission-allow");
    let (path, diff, status) = file_change(&harness);
    assert_eq!((path.as_str(), status), ("/work/made.txt", ItemStatus::Completed));
    assert!(diff.unwrap().contains("+ok"));

    let sent = processes.stdin_messages();
    let answer = sent.iter().find(|m| m.get("result").is_some()).expect("a response");
    assert_eq!(answer["id"], 0, "the agent's request id is echoed");
    assert_eq!(answer["result"]["outcome"]["optionId"], "once");
    // opencode asked to write the file although we offered no such capability; it is refused
    // rather than left hanging.
    let refusal = sent.iter().find(|m| m.get("error").is_some()).expect("a refusal");
    assert_eq!(refusal["error"]["code"], -32601);
}

#[test]
fn permission_rejected() {
    let (mut harness, _) = replay(&["permission-deny", "export"]);
    harness.start(Some("Create a file named made.txt")).unwrap();
    harness.wait_until("the permission request", |h| h.pending_interaction().is_some());
    harness.resolve(InteractionResolution::Selected { option_id: "reject".into() }).unwrap();
    harness.wait_turns(1);
    golden(&harness, "permission-deny");
    assert_eq!(file_change(&harness).2, ItemStatus::Declined);
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Completed, None)]);
}

#[test]
fn cancel_then_continue_then_resume() {
    let (mut harness, processes) = replay(&["cancel", "export", "resume", "export"]);
    harness.start(Some("Write the numbers from 1 to 400")).unwrap();
    harness.wait_until("streamed text", |h| {
        h.count(|payload| matches!(payload, EventPayload::ItemTextDelta { .. })) > 0
    });

    harness.interrupt().unwrap();
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Interrupted, None)]);

    harness.input("Reply with exactly: still here").unwrap();
    harness.wait_turns(2);
    assert_eq!(harness.turn_statuses()[1], (TurnStatus::Completed, None));
    assert_eq!(harness.agent_messages().last().unwrap(), "still here");
    let session = harness.thread().provider_session.clone().unwrap();

    // Release the session and come back, this time asking for a model.
    harness.stop().unwrap();
    assert_eq!(processes.kills(), 1);
    harness.set_model(Some("opencode/big-pickle"));
    harness.resume(Some("What exact phrase did I ask you to reply with before?")).unwrap();
    harness.wait_turns(3);
    golden(&harness, "cancel-resume");
    assert_eq!(harness.agent_messages().last().unwrap(), "still here");
    assert_eq!(harness.thread().provider_session, Some(session.clone()));

    let sent = processes.stdin_messages();
    let resume = sent.iter().find(|m| m["method"] == "session/resume").expect("session/resume");
    assert_eq!(resume["params"]["sessionId"], session.as_str());
    let model = sent.iter().find(|m| m["method"] == "session/set_config_option").unwrap();
    assert_eq!(model["params"]["value"], "opencode/big-pickle");
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn a_dying_agent_fails_the_turn_with_its_last_words() {
    let processes = ScriptedProcesses::new([vec![
        ScriptStep::AwaitStdin,
        ScriptStep::line(r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{}}}"#),
        ScriptStep::AwaitMessage("method:session/new".into()),
        ScriptStep::line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#),
        ScriptStep::AwaitMessage("method:session/prompt".into()),
        ScriptStep::Stderr(b"error: ACP connection closed\n".to_vec()),
        ScriptStep::Exit(Some(1)),
    ]]);
    let mut harness = Harness::bundled("provider-acp").processes(processes).build();
    harness.start(Some("hello")).unwrap();
    harness.wait_turns(1);
    harness.assert_conformant();
    let reason = "opencode exited with code 1: error: ACP connection closed";
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Failed, Some(reason.into()))]);
    assert!(harness.input("anyone?").is_err());
}

#[test]
fn an_agent_that_needs_login_ends_the_session_with_the_reason() {
    let processes = ScriptedProcesses::new([vec![
        ScriptStep::AwaitStdin,
        ScriptStep::line(r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{}}}"#),
        ScriptStep::AwaitMessage("method:session/new".into()),
        ScriptStep::line(
            r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"Authentication required"}}"#,
        ),
    ]]);
    let mut harness = Harness::bundled("provider-acp").processes(processes.clone()).build();
    harness.start(Some("hello")).unwrap();
    harness.wait_until("the session to end", |h| {
        h.count(|payload| matches!(payload, EventPayload::SessionEnded { .. })) > 0
    });
    harness.assert_conformant();
    assert!(harness.events().iter().any(|event| matches!(
        &event.payload,
        EventPayload::ProviderError { message } if message.contains("Authentication required")
    )));
    // No prompt was sent, so no turn was ever opened.
    assert_eq!(harness.turn_statuses(), []);
    assert_eq!(processes.kills(), 1);
}

fn items(harness: &Harness, shape: impl Fn(&ItemShape) -> bool) -> Vec<Item> {
    harness.completed_items().into_iter().filter(|item| shape(&item.shape)).collect()
}

fn usage_total(harness: &Harness) -> (u64, u64, Option<u64>) {
    let usage = harness.events().iter().rev().find_map(|event| match &event.payload {
        EventPayload::UsageUpdated { usage } => Some(*usage),
        _ => None,
    });
    let total = usage.expect("a usage update").total;
    (total.input_tokens, total.output_tokens, total.cached_input_tokens)
}

#[test]
fn v2_basic_turn_counts_the_whole_turn_itself() {
    let (mut harness, processes) = replay(&["v2-basic"]);
    harness.set_model(Some(V2_MODEL));
    harness.start(Some("Reply with exactly: pong")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "v2-basic");
    assert_eq!(harness.agent_messages(), ["pong"]);
    // 2.0's prompt usage is the whole turn's: no export is run.
    assert_eq!(processes.spawns().len(), 1);
    assert_eq!(processes.unused_scripts(), 0);
    // Thought tokens are output.
    assert_eq!(usage_total(&harness), (7916, 3 + 19, Some(1152)));
}

#[test]
fn v2_shell_command_keeps_its_exit_code_apart_from_its_output() {
    let (mut harness, _) = replay(&["v2-shell"]);
    harness.set_model(Some(V2_MODEL));
    harness.start(Some("Run the shell command: ls nonexistent-dir. Then say done.")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "v2-shell");
    let commands = items(&harness, |shape| matches!(shape, ItemShape::Command { .. }));
    let [command] = &commands[..] else { panic!("one command: {commands:?}") };
    let ItemShape::Command { command, output, exit_code, .. } = &command.shape else {
        unreachable!()
    };
    assert_eq!(command, "ls nonexistent-dir");
    assert_eq!(*exit_code, Some(2));
    let output = output.as_deref().unwrap();
    assert!(output.contains("No such file") && !output.contains("Exited with code"), "{output}");
}

#[test]
fn v2_permission_allowed_shows_the_diff_from_the_content() {
    let (mut harness, processes) = replay(&["v2-permission-allow"]);
    harness.set_model(Some(V2_MODEL));
    harness.set_permission_mode(Some(PermissionMode::Ask));
    harness.start(Some("Create a file named made.txt")).unwrap();
    harness.wait_until("the permission request", |h| h.pending_interaction().is_some());
    harness.resolve(InteractionResolution::Selected { option_id: "once".into() }).unwrap();
    harness.wait_turns(1);
    golden(&harness, "v2-permission-allow");
    let (path, diff, status) = file_change(&harness);
    assert_eq!((path.as_str(), status), ("/work/made.txt", ItemStatus::Completed));
    // 2.0's write carries no diff in its input; the request's content has the texts.
    assert_eq!(diff.as_deref(), Some("+ok"));
    let answer = processes.stdin_messages().into_iter().find(|m| m.get("result").is_some());
    assert_eq!(answer.unwrap()["result"]["outcome"]["optionId"], "once");
}

#[test]
fn v2_permission_rejected_stops_the_turn() {
    let (mut harness, _) = replay(&["v2-permission-deny"]);
    harness.set_model(Some(V2_MODEL));
    harness.set_permission_mode(Some(PermissionMode::Ask));
    harness.start(Some("Create a file named made.txt")).unwrap();
    harness.wait_until("the permission request", |h| h.pending_interaction().is_some());
    harness.resolve(InteractionResolution::Selected { option_id: "reject".into() }).unwrap();
    harness.wait_turns(1);
    golden(&harness, "v2-permission-deny");
    assert_eq!(file_change(&harness).2, ItemStatus::Declined);
    // 2.0 ends the turn on a refusal, as cancelled.
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Interrupted, None)]);
}

/// The sub-agent's call and the items under it.
fn subagent_and_steps(harness: &Harness) -> (Item, Vec<Item>) {
    let calls = items(harness, |shape| matches!(shape, ItemShape::Tool { subagent: Some(_), .. }));
    let [call] = &calls[..] else { panic!("one sub-agent call: {calls:?}") };
    let steps = harness
        .completed_items()
        .into_iter()
        .filter(|item| item.parent.as_ref() == Some(&call.id))
        .collect();
    (call.clone(), steps)
}

#[test]
fn v2_sub_agent_steps_go_under_its_call() {
    let (mut harness, _) = replay(&["v2-subagent"]);
    harness.set_model(Some(V2_MODEL));
    harness.start(Some("Use a general subagent to create sub.txt and run ls")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "v2-subagent");
    let (call, steps) = subagent_and_steps(&harness);
    let ItemShape::Tool { subagent: Some(subagent), output, .. } = &call.shape else {
        unreachable!()
    };
    assert_eq!(subagent.kind.as_deref(), Some("general"));
    assert_eq!(subagent.description, "Create sub.txt and run ls");
    assert_eq!(subagent.tool_uses, Some(2));
    // What it handed back, without opencode's tags.
    let output = output.as_deref().unwrap();
    assert!(output.starts_with("Both tasks") && !output.contains("<subagent"), "{output}");

    let shapes: Vec<&ItemShape> = steps.iter().map(|step| &step.shape).collect();
    assert!(
        shapes.iter().any(
            |shape| matches!(shape, ItemShape::FileChange { path, .. } if path == "/work/sub.txt")
        ),
        "{shapes:?}"
    );
    assert!(
        shapes
            .iter()
            .any(|shape| matches!(shape, ItemShape::Command { command, .. } if command == "ls")),
        "{shapes:?}"
    );
    // Its thinking and its answer are its own items, not the main agent's.
    assert!(shapes.iter().any(|shape| matches!(shape, ItemShape::AgentMessage { .. })));
    assert_eq!(harness.agent_messages().last().unwrap(), "done");
    assert!(harness.completed_items().iter().all(|item| match &item.shape {
        ItemShape::AgentMessage { text } => (text == "done") == item.parent.is_none(),
        _ => true,
    }));
}

#[test]
fn v2_sub_agent_asks_in_ask_mode_once_the_version_is_known() {
    // The model listing reads the version first; the session's rules then let 2.x sub-agents ask.
    let (mut harness, processes) = replay(&["version-2", "api-models", "v2-subagent-ask"]);
    let Outcome::Models(models) = harness.call(ProviderRequest::ListModels).unwrap() else {
        panic!("models")
    };
    assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), [V2_MODEL]);
    assert_eq!(models[0].efforts, ["low", "high", "max"]);
    let spawns = processes.spawns();
    assert_eq!(spawns[0].args, ["--version"]);
    assert_eq!(spawns[1].args, ["api", "--standalone", "GET", "/api/model"]);

    harness.set_model(Some(V2_MODEL));
    harness.set_permission_mode(Some(PermissionMode::Ask));
    harness.start(Some("Use a general subagent to create sub.txt")).unwrap();
    let env = &processes.spawns()[2].env;
    let config = env.iter().find(|(name, _)| name == "OPENCODE_CONFIG_CONTENT").expect("rules");
    let config: serde_json::Value = serde_json::from_str(&config.1).unwrap();
    assert_eq!(config["agent"]["general"]["permission"]["*"], "ask");
    assert_eq!(config["agent"]["general"]["permission"]["edit"], "ask");

    harness.wait_until("the sub-agent's permission request", |h| h.pending_interaction().is_some());
    harness.resolve(InteractionResolution::Selected { option_id: "once".into() }).unwrap();
    harness.wait_turns(1);
    golden(&harness, "v2-subagent-ask");
    let (_, steps) = subagent_and_steps(&harness);
    let asked = harness.events().iter().find_map(|event| match &event.payload {
        EventPayload::InteractionRequested { item_id, .. } => item_id.clone(),
        _ => None,
    });
    let write = steps
        .iter()
        .find(|step| matches!(&step.shape, ItemShape::FileChange { .. }))
        .expect("the sub-agent's write under its call");
    assert_eq!(asked.as_ref(), Some(&write.id), "the request is about the nested call");
    assert_eq!(write.status, ItemStatus::Completed);
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn v1_lists_models_the_old_way_and_its_sub_agents_only_look_in_ask_mode() {
    let (mut harness, processes) =
        replay(&["version-1", "lines-models", "permission-allow", "export"]);
    let Outcome::Models(models) = harness.call(ProviderRequest::ListModels).unwrap() else {
        panic!("models")
    };
    assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["opencode/big-pickle"]);
    assert_eq!(processes.spawns()[1].args, ["models", "--verbose"]);

    harness.set_permission_mode(Some(PermissionMode::Ask));
    harness.start(Some("Create a file named made.txt")).unwrap();
    let env = &processes.spawns()[2].env;
    let config = env.iter().find(|(name, _)| name == "OPENCODE_CONFIG_CONTENT").expect("rules");
    let config: serde_json::Value = serde_json::from_str(&config.1).unwrap();
    // A request of a 1.x sub-agent would hang the turn.
    assert_eq!(config["agent"]["general"]["permission"]["*"], "deny");
    assert!(config["permission"].get("shell").is_none());
}

#[test]
fn v2_compact_is_reported_once() {
    let (mut harness, processes) = replay(&["v2-compact"]);
    harness.set_model(Some(V2_MODEL));
    harness.start(Some("Remember the word APPLE. Reply with exactly: ok")).unwrap();
    harness.wait_turns(1);
    harness.call(ProviderRequest::Compact { thread: harness.thread_id().clone() }).unwrap();
    harness.wait_turns(2);
    golden(&harness, "v2-compact");
    let compactions: Vec<_> = harness
        .events()
        .iter()
        .filter_map(|event| match &event.payload {
            EventPayload::ContextCompacted { compaction } => Some(*compaction),
            _ => None,
        })
        .collect();
    let [compaction] = &compactions[..] else { panic!("one compaction: {compactions:?}") };
    assert!(!compaction.automatic);
    let mut prompt =
        processes.stdin_messages().into_iter().filter(|m| m["method"] == "session/prompt");
    assert_eq!(prompt.next_back().unwrap()["params"]["prompt"][0]["text"], "/compact");
}

/// After the turn the bridge lists the sessions: opencode names one from its first message and
/// tells the name only there. The model and the commands the session reports become the thread's.
fn session_info(fixture: &str, export: bool, title: &str, effort: Option<&str>, commands: &[&str]) {
    let names: &[&str] = if export { &[fixture, "export"] } else { &[fixture] };
    let (mut harness, processes) = replay(names);
    harness.set_model(Some(V2_MODEL));
    harness
        .start(Some(
            "What does calc.py define? Answer in one short sentence, do not edit anything.",
        ))
        .unwrap();
    harness.wait_until("the title", |h| {
        h.count(|payload| matches!(payload, EventPayload::SessionTitled { .. })) > 0
    });
    golden(&harness, fixture);
    let thread = harness.thread();
    assert_eq!(thread.title.as_deref(), Some(title));
    assert_eq!(
        (thread.session_model.as_deref(), thread.session_effort.as_deref()),
        (Some(V2_MODEL), effort)
    );
    let listed: Vec<&str> = harness
        .session_commands()
        .unwrap_or_default()
        .iter()
        .map(|command| command.name.as_str())
        .collect();
    assert_eq!(listed, commands);
    let sent: Vec<String> = processes
        .stdin_messages()
        .iter()
        .filter_map(|message| message["method"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(sent.last().map(String::as_str), Some("session/list"));
}

#[test]
fn the_session_names_the_thread_and_says_its_model_and_commands() {
    // 1.19 sends its commands with the first prompt, the user's and the agent's skills among them.
    session_info(
        "session-info",
        true,
        "calc.py contents question",
        Some("low"),
        &["customize-opencode", "hello", "init", "review"],
    );
    // 2.0 sends them as soon as the session exists; its effort is its own `default`.
    session_info(
        "v2-session-info",
        false,
        "What calc.py defines",
        None,
        &["init", "review", "hello", "compact"],
    );
}

/// opencode sends the whole output again with every update; only what is new is passed on.
#[test]
fn a_running_command_prints_live() {
    let (mut harness, _) = replay(&["live-output", "export"]);
    harness.set_model(Some("zai-coding-plan/glm-5.3-flash"));
    harness.start(Some("Print five lines, one a second")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "live-output");
    let command = items(&harness, |shape| matches!(shape, ItemShape::Command { .. })).remove(0);
    let ItemShape::Command { output, exit_code, .. } = &command.shape else { unreachable!() };
    let printed = "LINE1\nLINE2\nLINE3\nLINE4\nLINE5\n";
    assert_eq!(harness.printed(&command.id), printed);
    assert_eq!((output.as_deref(), *exit_code), (Some(printed), Some(0)));
}
