//! Conformance tests for `provider-dsh` against traffic recorded from a real `dsh acp` whose
//! model is a stub (`scripts/fixtures/record-dsh.py`).

use std::path::PathBuf;
use std::sync::Arc;

use qcc_domain::{
    InteractionResolution, ItemShape, ItemStatus, PermissionMode, SkillRef, TurnStatus,
};
use qcc_plugin_testkit::{
    Harness, Outcome, ProviderRequest, ScriptedProcesses, script_from_recording,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)
}

fn replay(names: &[&str]) -> (Harness, Arc<ScriptedProcesses>) {
    let scripts = names.iter().map(|name| {
        script_from_recording(&std::fs::read_to_string(fixture(&format!("{name}.ndjson"))).unwrap())
    });
    let processes = ScriptedProcesses::new(scripts);
    let harness = Harness::bundled("provider-dsh").processes(processes.clone()).build();
    (harness, processes)
}

fn golden(harness: &Harness, name: &str) {
    harness.assert_conformant();
    harness.assert_golden(fixture(&format!("{name}.timeline.jsonl")));
}

/// The value of `name` in the environment of the process `index`.
fn env(processes: &ScriptedProcesses, index: usize, name: &str) -> String {
    let spawns = processes.spawns();
    let found = spawns[index].env.iter().rev().find(|(set, _)| set == name);
    found.map(|(_, value)| value.clone()).unwrap_or_else(|| panic!("{name} is not set"))
}

#[test]
fn basic_turn_with_a_model_and_an_effort() {
    let (mut harness, processes) = replay(&["basic"]);
    harness.set_model(Some("deepseek-official/deepseek-v4-flash"));
    harness.set_effort(Some("low"));
    harness.start(Some("Reply with exactly: pong")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "basic");
    assert_eq!(harness.agent_messages(), ["pong"]);
    assert_eq!(harness.turn_statuses(), [(TurnStatus::Completed, None)]);

    let spawns = processes.spawns();
    assert_eq!(spawns[0].program, "dsh");
    assert_eq!(spawns[0].args, ["--profile", "acp", "--patch", "/own/session.patch.yml"]);
    assert_eq!(env(&processes, 0, "QCC_DSH_MODE"), "");
    assert_eq!(env(&processes, 0, "QCC_DSH_SCRATCH"), "");

    let written = harness.written();
    assert_eq!(written[0].0, "overlay.mjs");
    assert!(written[1].1.contains("name: 'file:///own/overlay.mjs'"));
    assert!(!written[1].1.contains("session-persistence"));
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn a_tool_asks_for_permission_and_is_shown_as_what_it_does() {
    let (mut harness, processes) = replay(&["tool-permission"]);
    harness.set_permission_mode(Some(PermissionMode::Ask));
    harness.start(Some("Run the tools.")).unwrap();

    for answer in ["allow-once", "allow-once", "reject-once"] {
        harness.wait_until("a permission request", |h| h.pending_interaction().is_some());
        harness.resolve(InteractionResolution::Selected { option_id: answer.into() }).unwrap();
    }
    harness.wait_turns(1);
    golden(&harness, "tool-permission");
    assert_eq!(env(&processes, 0, "QCC_DSH_MODE"), "ask");

    let completed = harness.completed_items();
    let has = |found: &dyn Fn(&ItemShape, ItemStatus) -> bool| {
        completed.iter().any(|item| found(&item.shape, item.status))
    };
    assert!(has(&|shape, status| status == ItemStatus::Completed
        && matches!(shape, ItemShape::Command { command, exit_code: Some(2), output, .. }
            if command == "ls missing" && output.as_deref().is_some_and(|o| !o.contains("exit code")))));
    assert!(has(&|shape, status| status == ItemStatus::Completed
        && matches!(shape, ItemShape::FileChange { path, .. } if path == "/work/made.txt")));
    assert!(has(&|shape, status| status == ItemStatus::Completed
        && matches!(shape, ItemShape::FileRead { path, .. } if path == "/work/made.txt")));
    assert!(has(&|shape, status| status == ItemStatus::Declined
        && matches!(shape, ItemShape::Command { command, .. } if command == "echo hi")));
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn skills_go_to_the_tool_of_dsh_and_not_into_the_prompt() {
    let (mut harness, processes) = replay(&["skills"]);
    harness.set_skills(&[SkillRef {
        name: "qcc-demo".into(),
        description: "The qcc-demo skill.".into(),
        path: "/skills/qcc-demo/SKILL.md".into(),
    }]);
    harness.set_context(&["What a plugin adds."]);
    harness.start(Some("Use the skills.")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "skills");

    assert!(env(&processes, 0, "QCC_DSH_SKILLS").contains("/skills/qcc-demo/SKILL.md"));
    let sent = processes.stdin();
    assert!(sent.contains(r#"What a plugin adds.\n\n"#), "{sent}");
    assert!(!sent.contains("qcc offers these skills"), "{sent}");
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn a_resumed_session_takes_the_mode_it_is_started_with() {
    let (mut harness, processes) = replay(&["started", "resume"]);
    harness.set_permission_mode(Some(PermissionMode::Full));
    harness.start(Some("Reply with exactly: pong")).unwrap();
    harness.wait_turns(1);
    harness.stop().unwrap();
    // Without a mode now: the knobs the earlier one left in the session's log go back to the
    // user's settings.
    harness.set_permission_mode(None);
    harness.resume(Some("What did you reply?")).unwrap();
    harness.wait_turns(2);
    harness.assert_conformant();
    assert_eq!(harness.agent_messages(), ["pong", "pong"]);
    assert_eq!(env(&processes, 0, "QCC_DSH_MODE"), "full");
    assert_eq!(env(&processes, 1, "QCC_DSH_MODE"), "default");
    assert!(processes.stdin().contains("session/resume"));
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn without_a_key_the_error_says_how_to_sign_in() {
    let (mut harness, processes) = replay(&["no-key"]);
    harness.start(Some("Hello")).unwrap();
    harness.wait_turns(1);
    golden(&harness, "no-key");
    let statuses = harness.turn_statuses();
    let (status, error) = &statuses[0];
    let error = error.as_deref().unwrap();
    assert_eq!(*status, TurnStatus::Failed);
    for said in ["no API key for provider route", "dsh web", "account", "DEEPSEEK_API_KEY"] {
        assert!(error.contains(said), "{error:?} does not say {said:?}");
    }
    assert_eq!(processes.unused_scripts(), 0);
}

#[test]
fn models_are_listed_from_a_session_that_leaves_no_history() {
    let (mut harness, processes) = replay(&["models"]);
    let Outcome::Models(models) = harness.call(ProviderRequest::ListModels).unwrap() else {
        panic!("expected models");
    };
    // The three of the API key route; the profile's default is listed while it is current.
    let listed: Vec<(&str, &str)> =
        models.iter().map(|model| (model.id.as_str(), model.name.as_str())).collect();
    assert_eq!(
        listed,
        [
            ("deepseek-official/deepseek-v4-flash", "deepseek-v4-flash (DeepSeek API)"),
            ("deepseek-official/deepseek-flash", "DeepSeek-V4.1-Flash (DeepSeek API)"),
            ("deepseek-official/deepseek-v4-pro", "DeepSeek-V4-Pro (DeepSeek API)"),
        ]
    );
    for model in &models {
        assert_eq!(model.efforts, ["off", "low", "high", "max"]);
        assert_eq!(model.default_effort.as_deref(), Some("high"));
    }
    assert!(models[0].is_default && !models[1].is_default);

    let spawns = processes.spawns();
    assert_eq!(spawns[0].args, ["--profile", "acp", "--patch", "/own/listing.patch.yml"]);
    assert_eq!(spawns[0].cwd.as_deref(), Some("/own"));
    assert_eq!(env(&processes, 0, "QCC_DSH_SCRATCH"), "/own/listing");
    assert!(harness.written()[1].1.contains("session-persistence-jsonl"));
}
