//! Agent Client Protocol provider for local Antigravity CLI (`agy acp`).

mod folders;

use qcc_acp::{
    Acp, Agent, Catalog, Dialect, EffortSuffix, Folders, Format, Location, ModelsListing, Place,
};
use qcc_plugin_sdk::prelude::*;

/// Where `agy` looks for skills on disk without starting a session, and its built-in slash
/// commands. Home folders must be listed in `home-files` in `plugin.toml`.
const AGY_CATALOG: Catalog = Catalog {
    skills: &[
        Location { place: Place::Project, path: ".agents/skills" },
        Location { place: Place::Project, path: ".agent/skills" },
        Location { place: Place::Home, path: ".agents/skills" },
        Location { place: Place::Home, path: ".gemini/config/skills" },
    ],
    commands: &[],
    configs: &[],
    builtin: &[
        ("goal", "Run until the specified goal is completely finished.", None),
        (
            "compact",
            "Compact the conversation now (summarize history to free up the context window).",
            None,
        ),
        ("schedule", "Run an instruction on a recurring schedule or as a one-time timer.", None),
        ("browser", "Invoke a browser agent for web tasks.", None),
        ("plan", "Plan carefully before executing a task.", None),
        ("grill-me", "Interview me to align on a plan.", None),
        ("teamwork", "Invoke a team of agents to autonomously tackle large projects.", None),
        (
            "learn",
            "Reflect on recent successes or corrections to capture reusable skills or rules.",
            None,
        ),
        ("boost", "Invoke the Boost multi-agent orchestrator for complex tasks.", None),
    ],
};

fn extra_args(mode: Option<PermissionMode>) -> &'static [&'static str] {
    if mode == Some(PermissionMode::Full) { &["--dangerously-skip-permissions"] } else { &[] }
}

fn session_mode(mode: PermissionMode) -> Option<&'static str> {
    match mode {
        PermissionMode::Ask => Some("default"),
        PermissionMode::AcceptEdits => Some("accept-edits"),
        PermissionMode::ReadOnly | PermissionMode::Auto | PermissionMode::Full => None,
    }
}

/// Effort-suffixed variants printed by `agy models`, mirroring `agy 1.5.27`. Any new or unknown
/// suffix is left untouched and will show up as a separate model until added here.
const EFFORT_SUFFIXES: &[EffortSuffix] = &[
    EffortSuffix { id: "-none", name: " (None)", effort: "none" },
    EffortSuffix { id: "-low", name: " (Low)", effort: "low" },
    EffortSuffix { id: "-medium", name: " (Medium)", effort: "medium" },
    EffortSuffix { id: "-high", name: " (High)", effort: "high" },
    EffortSuffix { id: "-xhigh", name: " (XHigh)", effort: "xhigh" },
    EffortSuffix { id: "-xhigh", name: " (Extra)", effort: "xhigh" },
    EffortSuffix { id: "-max", name: " (Max)", effort: "max" },
];

fn models_listing(_major: Option<u64>) -> ModelsListing {
    ModelsListing { args: &["models"], format: Format::TabSeparated(EFFORT_SUFFIXES) }
}

const AGENTS: &[Agent] = &[Agent {
    id: "agy",
    name: "Antigravity",
    program: "agy",
    args: &["acp"],
    extra_args: Some(extra_args),
    version_args: None,
    models: Some(models_listing),
    permission_modes: &[PermissionMode::Ask, PermissionMode::AcceptEdits, PermissionMode::Full],
    permission_env: None,
    start_warning: None,
    session_mode: Some(session_mode),
    server_password_env: None,
    session_usage: None,
    fork: true,
    compact_command: Some("/compact"),
    untitled_prefix: None,
    icon: Some(include_str!("../icon.svg")),
    catalog: Some(&AGY_CATALOG),
    install: "curl -fsSL https://antigravity.google/cli/install.sh | bash",
    url: Some("https://antigravity.google/docs/cli-getting-started"),
    folders: Some(&Folders { files: Some(folders::list), command: None }),
    live_output: false,
    dialect: Dialect::PLAIN,
}];

struct AgyPlugin(Acp);

impl Default for AgyPlugin {
    fn default() -> Self {
        Self(Acp::new(AGENTS))
    }
}

impl Plugin for AgyPlugin {
    fn providers(&mut self) -> Vec<&mut dyn Provider> {
        self.0.providers()
    }

    fn on_process(&mut self, event: ProcessEvent) {
        self.0.on_process(event);
    }

    fn on_timer(&mut self, timer: u64) {
        self.0.on_timer(timer);
    }
}

qcc_plugin_sdk::export_plugin!(AgyPlugin);
