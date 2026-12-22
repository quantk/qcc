//! Conformance tests for `provider-cursor` against recorded `agent acp` traffic.

use std::path::PathBuf;
use std::sync::Arc;

use qcc_domain::PermissionMode;
use qcc_plugin_testkit::{Harness, ScriptStep, ScriptedProcesses, script_from_recording};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)
}

fn replay(names: &[&str]) -> (Harness, Arc<ScriptedProcesses>) {
    let scripts = names.iter().map(|name| {
        script_from_recording(&std::fs::read_to_string(fixture(&format!("{name}.ndjson"))).unwrap())
    });
    let processes = ScriptedProcesses::new(scripts);
    let harness = Harness::bundled("provider-cursor").processes(processes.clone()).build();
    (harness, processes)
}

fn golden(harness: &Harness, name: &str) {
    harness.assert_conformant();
    harness.assert_golden(fixture(&format!("{name}.timeline.jsonl")));
}

const MODEL: &str = "composer-2.5[fast=true]";

#[test]
fn basic_turn() {
    let (mut harness, processes) = replay(&["basic"]);
    harness.set_model(Some(MODEL));
    harness.set_permission_mode(Some(PermissionMode::Ask));
    harness.start(Some("Reply with exactly: pong")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "basic");
    assert_eq!(harness.agent_messages(), ["pong"]);
    assert_eq!(
        harness.thread().provider_session.as_deref(),
        Some("5d4774f7-4066-473e-8fe1-5625503b21d0")
    );

    let spawns = processes.spawns();
    assert_eq!(
        (spawns[0].program.as_str(), &spawns[0].args[..]),
        ("agent", &["acp".to_owned(), "--trust".to_owned()][..])
    );
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn resume_loads_the_session() {
    let (mut harness, processes) = replay(&["basic", "resume"]);
    harness.set_model(Some(MODEL));
    harness.set_permission_mode(Some(PermissionMode::Ask));
    harness.start(Some("Reply with exactly: pong")).unwrap();
    harness.wait_turns(1);
    let session = harness.thread().provider_session.clone().unwrap();

    harness.stop().unwrap();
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
        m["method"] == "session/load" && m["params"]["sessionId"] == session.as_str()
    }));
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn full_permission_mode_passes_force() {
    let processes = ScriptedProcesses::new([vec![
        ScriptStep::AwaitStdin,
        ScriptStep::line(r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{}}}"#),
        ScriptStep::AwaitMessage("method:session/new".into()),
        ScriptStep::line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#),
        ScriptStep::AwaitMessage("method:session/prompt".into()),
        ScriptStep::line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#),
    ]]);
    let mut harness = Harness::bundled("provider-cursor").processes(processes.clone()).build();
    harness.set_permission_mode(Some(PermissionMode::Full));
    harness.start(Some("hello")).unwrap();
    harness.wait_turns(1);
    harness.assert_conformant();

    let spawns = processes.spawns();
    assert_eq!(
        (spawns[0].program.as_str(), &spawns[0].args[..]),
        ("agent", &["acp".to_owned(), "--trust".to_owned(), "--force".to_owned()][..])
    );
}
