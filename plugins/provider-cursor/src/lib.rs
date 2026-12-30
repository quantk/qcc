//! Agent Client Protocol provider for the local Cursor Agent CLI (`agent acp`).

use qcc_acp::{Acp, Agent, Catalog, Dialect, Location, Place};
use qcc_plugin_sdk::prelude::*;

/// Skill folders qcc reads for Cursor without a session. Home folders must be listed
/// in `home-files`.
const CURSOR_CATALOG: Catalog = Catalog {
    skills: &[
        Location { place: Place::Project, path: ".cursor/skills" },
        Location { place: Place::Project, path: ".agents/skills" },
        Location { place: Place::Project, path: ".claude/skills" },
        Location { place: Place::Project, path: ".grok/skills" },
        Location { place: Place::Home, path: ".cursor/skills" },
        Location { place: Place::Home, path: ".agents/skills" },
        Location { place: Place::Home, path: ".claude/skills" },
        Location { place: Place::Home, path: ".grok/skills" },
    ],
    commands: &[],
    configs: &[],
    builtin: &[],
};

/// `--trust` is required: an ACP session in a directory Cursor has not been asked
/// about interactively is refused. `--force` is Full: nothing is asked.
fn extra_args(mode: Option<PermissionMode>) -> &'static [&'static str] {
    if mode == Some(PermissionMode::Full) { &["--trust", "--force"] } else { &["--trust"] }
}

const AGENTS: &[Agent] = &[Agent {
    id: "cursor",
    name: "Cursor",
    program: "agent",
    args: &["acp"],
    extra_args: Some(extra_args),
    version_args: None,
    // `agent models` prints ids the ACP session rejects; the session lists its own.
    models: None,
    permission_modes: &[PermissionMode::Ask, PermissionMode::Full],
    permission_env: None,
    start_warning: Some(
        "Cursor runs with --trust: project rules, skills, hooks and MCP servers in this folder are trusted automatically.",
    ),
    // Both unified `agent` (grok 2.0.25+, which starts in its default Agent mode and does not
    // expose a `mode` configOption) and classic Cursor Agent already default to Agent mode.
    session_mode: None,
    server_password_env: None,
    session_usage: None,
    // Handshake lists `list`, `resume` and `close`, but no `fork`.
    fork: false,
    compact_command: None,
    untitled_prefix: None,
    icon: Some(include_str!("../icon.svg")),
    catalog: Some(&CURSOR_CATALOG),
    install: "curl https://cursor.com/install -fsS | bash",
    url: Some("https://cursor.com/docs/cli/installation"),
    // Cursor keeps its chats under hashes and slugs of their folders, which do not say
    // for sure which folder that was.
    folders: None,
    live_output: false,
    dialect: Dialect::PLAIN,
}];

struct CursorPlugin(Acp);

impl Default for CursorPlugin {
    fn default() -> Self {
        Self(Acp::new(AGENTS))
    }
}

impl Plugin for CursorPlugin {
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

qcc_plugin_sdk::export_plugin!(CursorPlugin);
