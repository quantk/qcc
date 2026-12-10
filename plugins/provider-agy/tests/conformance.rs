//! Conformance tests for `provider-agy` against real recorded `agy acp` traffic.

use std::path::PathBuf;
use std::sync::Arc;

use qcc_domain::{
    EventPayload, InteractionResolution, ItemShape, ItemStatus, PermissionMode, TurnStatus,
};
use qcc_plugin_testkit::{
    Harness, Outcome, ProviderRequest, ScriptStep, ScriptedProcesses, script_from_recording,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)
}

fn replay(names: &[&str]) -> (Harness, Arc<ScriptedProcesses>) {
    let scripts = names.iter().map(|name| {
        script_from_recording(&std::fs::read_to_string(fixture(&format!("{name}.ndjson"))).unwrap())
    });
    let processes = ScriptedProcesses::new(scripts);
    let harness = Harness::bundled("provider-agy").processes(processes.clone()).build();
    (harness, processes)
}

fn golden(harness: &Harness, name: &str) {
    harness.assert_conformant();
    harness.assert_golden(fixture(&format!("{name}.timeline.jsonl")));
}

#[test]
fn basic_turn() {
    let (mut harness, processes) = replay(&["basic"]);
    harness.set_model(Some("gemini-4-carbon"));
    harness.set_effort(Some("low"));
    harness.start(Some("Reply with exactly: pong")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "basic");
    assert_eq!(harness.agent_messages(), ["pong"]);
    assert_eq!(
        harness.thread().provider_session.as_deref(),
        Some("791a32d5-5f4c-463e-8960-59591c0cd2fc")
    );
    assert_eq!(harness.thread().title.as_deref(), Some("Pong Request And Response"));

    let spawns = processes.spawns();
    assert_eq!((spawns[0].program.as_str(), &spawns[0].args[..]), ("agy", &["acp".to_owned()][..]));
    assert_eq!(spawns[0].cwd.as_deref(), Some("/work"));

    let usage = harness.events().iter().rev().find_map(|event| match &event.payload {
        EventPayload::UsageUpdated { usage } => Some(*usage),
        _ => None,
    });
    let usage = usage.expect("a usage update");
    assert_eq!(
        (usage.total.input_tokens, usage.total.output_tokens, usage.total.cached_input_tokens),
        (11908, 2, Some(0))
    );
    assert_eq!(usage.model_context_window, Some(1_048_576));
    assert_eq!(usage.context_used, Some(11910));
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn tool_read_execute_allow_and_compact() {
    let (mut harness, processes) = replay(&["tool-allow"]);
    harness.set_model(Some("gemini-4-carbon"));
    harness.set_effort(Some("low"));
    harness
        .start(Some("Read made.txt and run the bash command: echo hi. Reply with the outputs."))
        .unwrap();

    harness.wait_until("the permission request", |h| h.pending_interaction().is_some());
    harness.resolve(InteractionResolution::Selected { option_id: "allow".into() }).unwrap();
    harness.wait_turns(1);

    harness.call(ProviderRequest::Compact { thread: harness.thread_id().clone() }).unwrap();
    harness.wait_turns(2);

    golden(&harness, "tool-allow");
    assert_eq!(
        harness.turn_statuses(),
        [(TurnStatus::Completed, None), (TurnStatus::Completed, None)]
    );

    let completed = harness.completed_items();
    assert!(completed.iter().any(|item| matches!(
        &item.shape,
        ItemShape::FileRead { path, .. } if path == "/work/made.txt"
    ) && item.status == ItemStatus::Completed));
    assert!(completed.iter().any(|item| matches!(
        &item.shape,
        ItemShape::Command { command, exit_code: Some(0), .. } if command == "echo hi"
    ) && item.status == ItemStatus::Completed));
    assert!(
        harness
            .events()
            .iter()
            .any(|event| matches!(&event.payload, EventPayload::ContextCompacted { .. }))
    );
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn write_file_and_permission_denied() {
    let (mut harness, processes) = replay(&["permission-deny"]);
    harness.set_model(Some("gemini-4-carbon"));
    harness.set_effort(Some("low"));
    harness.set_permission_mode(Some(PermissionMode::Ask));
    harness
        .start(Some("Create a file named made.txt with content ok, then reply with: done"))
        .unwrap();
    harness.wait_turns(1);

    harness.input("Run the bash command: echo hi").unwrap();
    harness.wait_until("the permission request", |h| h.pending_interaction().is_some());
    harness.resolve(InteractionResolution::Selected { option_id: "deny".into() }).unwrap();
    harness.wait_turns(2);

    golden(&harness, "permission-deny");
    let completed = harness.completed_items();
    assert!(completed.iter().any(|item| matches!(
        &item.shape,
        ItemShape::FileChange { path, diff: Some(diff) }
            if path == "/work/made.txt" && diff.contains("+ok")
    ) && item.status == ItemStatus::Completed));
    assert!(completed.iter().any(|item| matches!(
        &item.shape,
        ItemShape::Command { command, .. } if command == "echo hi"
    ) && item.status == ItemStatus::Declined));
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn resume_applies_accept_edits_mode() {
    let (mut harness, processes) = replay(&["basic", "resume"]);
    harness.set_model(Some("gemini-4-carbon"));
    harness.set_effort(Some("low"));
    harness.start(Some("Reply with exactly: pong")).unwrap();
    harness.wait_turns(1);
    let session = harness.thread().provider_session.clone().unwrap();

    harness.stop().unwrap();
    assert_eq!(processes.kills(), 1);
    harness.set_permission_mode(Some(PermissionMode::AcceptEdits));
    harness
        .resume(Some(
            "What single word did I ask you to reply with in my previous message? Reply with just that word.",
        ))
        .unwrap();
    harness.wait_turns(2);
    golden(&harness, "resume");
    assert_eq!(harness.agent_messages(), ["pong", "pong"]);
    assert_eq!(harness.thread().provider_session.as_deref(), Some(session.as_str()));

    let sent = processes.stdin_messages();
    assert!(sent.iter().any(|m| {
        m["method"] == "session/resume" && m["params"]["sessionId"] == session.as_str()
    }));
    assert!(sent.iter().any(|m| {
        m["method"] == "session/set_config_option"
            && m["params"]["configId"] == "mode"
            && m["params"]["value"] == "accept-edits"
    }));
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn fork_session() {
    let (mut harness, processes) = replay(&["fork"]);
    harness.set_model(Some("gemini-4-carbon"));
    harness.set_effort(Some("low"));
    harness
        .fork(
            "be301813-34b9-49bc-bf5c-a6d1db62f919",
            "",
            Some("What was the codeword? Reply with just the word."),
        )
        .unwrap();
    harness.wait_turns(1);
    golden(&harness, "fork");
    assert_eq!(harness.agent_messages(), ["mango"]);
    assert_eq!(
        harness.thread().provider_session.as_deref(),
        Some("0d917eda-ce83-4f37-9379-1f59fd48a29a")
    );

    let sent = processes.stdin_messages();
    assert!(sent.iter().any(|m| {
        m["method"] == "session/fork"
            && m["params"]["sessionId"] == "be301813-34b9-49bc-bf5c-a6d1db62f919"
    }));
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn full_permission_mode_passes_dangerously_skip_permissions() {
    let processes = ScriptedProcesses::new([vec![
        ScriptStep::AwaitStdin,
        ScriptStep::line(r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{}}}"#),
        ScriptStep::AwaitMessage("method:session/new".into()),
        ScriptStep::line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#),
        ScriptStep::AwaitMessage("method:session/prompt".into()),
        ScriptStep::line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#),
    ]]);
    let mut harness = Harness::bundled("provider-agy").processes(processes.clone()).build();
    harness.set_permission_mode(Some(PermissionMode::Full));
    harness.start(Some("hello")).unwrap();
    harness.wait_turns(1);
    harness.assert_conformant();

    let spawns = processes.spawns();
    assert_eq!(
        (spawns[0].program.as_str(), &spawns[0].args[..]),
        ("agy", &["acp".to_owned(), "--dangerously-skip-permissions".to_owned()][..])
    );
}

#[test]
fn models_probe_groups_efforts_per_base_model() {
    let output = "\
gemini-4-neon-high\tGemini 4 Neon (High)
gemini-4-neon-xhigh\tGemini 4 Neon (XHigh)
gemini-4-neon-low\tGemini 4 Neon (Low)
gemini-pro-orchestrator\tOrchestrator (Carbon)
";
    let processes = ScriptedProcesses::new([vec![
        ScriptStep::Stdout(output.as_bytes().to_vec()),
        ScriptStep::Exit(Some(0)),
    ]]);
    let mut harness = Harness::bundled("provider-agy").processes(processes.clone()).build();
    let Outcome::Models(models) = harness.call(ProviderRequest::ListModels).unwrap() else {
        panic!("expected models");
    };
    assert_eq!(processes.spawns()[0].args, ["models"]);
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "gemini-4-neon");
    assert_eq!(models[0].name, "Gemini 4 Neon");
    assert_eq!(models[0].efforts, ["low", "high", "xhigh"]);
    assert_eq!(models[1].id, "gemini-pro-orchestrator");
    assert_eq!(models[1].name, "Orchestrator (Carbon)");
    assert!(models[1].efforts.is_empty());
}
