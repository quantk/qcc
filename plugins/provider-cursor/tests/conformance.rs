//! Conformance tests for `provider-cursor` against recorded `agent acp` traffic.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use qcc_domain::{
    EventPayload, InteractionResolution, ItemShape, ItemStatus, McpServer, McpTransport,
    PermissionMode, TodoStatus,
};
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

const MODEL: &str = "composer-2.5";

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
        Some("c62b0a0f-8fe3-4814-aba7-bd40047378c9")
    );
    assert!(!harness.events().iter().any(|event| matches!(
        &event.payload,
        EventPayload::ProviderWarning { message } if message.contains("mode")
    )));

    let spawns = processes.spawns();
    assert_eq!(
        (spawns[0].program.as_str(), &spawns[0].args[..]),
        ("agent", &["acp".to_owned(), "--trust".to_owned()][..])
    );
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn resume_uses_session_resume() {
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
        m["method"] == "session/resume" && m["params"]["sessionId"] == session.as_str()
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

#[test]
fn tools_mcp_permission_and_plan() {
    let (mut harness, processes) = replay(&["tools_mcp_plan"]);
    harness.set_model(Some(MODEL));
    harness.set_permission_mode(Some(PermissionMode::Ask));
    harness.set_mcp_servers([
        McpServer {
            name: "test-stdio".into(),
            transport: McpTransport::Stdio {
                command: "python3".into(),
                args: vec!["/work/stdio_mcp.py".into()],
                env: BTreeMap::new(),
            },
        },
        McpServer {
            name: "test-http".into(),
            transport: McpTransport::Http {
                url: "http://127.0.0.1:43210/mcp".into(),
                headers: BTreeMap::new(),
            },
        },
    ]);
    harness
        .start(Some(
            "Reply in English. Do these four steps in order:\n1. Create a todo list with two items: 'Check MCP' and 'Run shell'.\n2. Call the stdio_ping MCP tool and the http_ping MCP tool.\n3. Run the shell command `echo hello_from_shell`.\n4. Mark both todo items completed and reply concisely with the three outputs.",
        ))
        .unwrap();

    for _ in 0..2 {
        harness.wait_until("permission request", |h| h.pending_interaction().is_some());
        harness
            .resolve(InteractionResolution::Selected { option_id: "allow-once".into() })
            .unwrap();
    }
    harness.wait_turns(1);
    golden(&harness, "tools_mcp_plan");

    assert!(harness.events().iter().any(|event| matches!(
        &event.payload,
        EventPayload::ProviderWarning { message } if message.contains("--trust")
    )));
    assert!(!harness.events().iter().any(|event| matches!(
        &event.payload,
        EventPayload::ProviderWarning { message } if message.contains("mode")
    )));

    let sent = processes.stdin_messages();
    let new_session =
        sent.iter().find(|m| m["method"] == "session/new").expect("session/new request");
    let mcp = new_session["params"]["mcpServers"].as_array().expect("mcpServers array");
    assert_eq!(mcp.len(), 2);
    assert_eq!(mcp[0]["name"], "test-stdio");
    assert_eq!(mcp[1]["name"], "test-http");
    assert_eq!(mcp[1]["type"], "http");

    let completed = harness.completed_items();
    assert!(completed.iter().any(|item| matches!(
        &item.shape,
        ItemShape::Tool { name, .. } if name == "test-stdio__stdio_ping"
    ) && item.status == ItemStatus::Completed));
    assert!(completed.iter().any(|item| matches!(
        &item.shape,
        ItemShape::Tool { name, .. } if name == "test-http__http_ping"
    ) && item.status == ItemStatus::Completed));
    assert!(completed.iter().any(|item| matches!(
        &item.shape,
        ItemShape::Command { command, .. } if command.contains("echo hello_from_shell")
    ) && item.status == ItemStatus::Completed));

    let todos = &harness.thread().todos;
    assert_eq!(todos.len(), 2);
    assert_eq!(todos[0].text, "Check MCP");
    assert_eq!(todos[0].status, TodoStatus::Completed);
    assert_eq!(todos[1].text, "Run shell");
    assert_eq!(todos[1].status, TodoStatus::Completed);
    assert_eq!(processes.unused_scripts(), 0);
}
