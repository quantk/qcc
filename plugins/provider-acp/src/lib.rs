//! Agent Client Protocol provider for opencode (`opencode acp`).

pub mod opencode;

use qcc_acp::{
    Acp, Agent, Catalog, Dialect, Folders, FoldersCommand, Location, Place, SessionUsage,
};
use qcc_plugin_sdk::prelude::*;

/// As opencode's docs (opencode.ai/docs/skills, /docs/commands) say it finds them, what wins
/// first. opencode also looks in parent folders; qcc reads only the working directory. Home
/// folders must be named in `home-files` in `plugin.toml`.
const OPENCODE_CATALOG: Catalog = Catalog {
    skills: &[
        Location { place: Place::Project, path: ".opencode/skills" },
        Location { place: Place::Project, path: ".opencode/skill" },
        Location { place: Place::Home, path: ".config/opencode/skills" },
        Location { place: Place::Home, path: ".config/opencode/skill" },
        Location { place: Place::Project, path: ".agents/skills" },
        Location { place: Place::Home, path: ".agents/skills" },
        Location { place: Place::Project, path: ".claude/skills" },
        Location { place: Place::Home, path: ".claude/skills" },
    ],
    commands: &[
        Location { place: Place::Project, path: ".opencode/commands" },
        Location { place: Place::Project, path: ".opencode/command" },
        Location { place: Place::Home, path: ".config/opencode/commands" },
        Location { place: Place::Home, path: ".config/opencode/command" },
    ],
    configs: &[
        Location { place: Place::Project, path: "opencode.json" },
        Location { place: Place::Project, path: "opencode.jsonc" },
        Location { place: Place::Home, path: ".config/opencode/opencode.json" },
        Location { place: Place::Home, path: ".config/opencode/opencode.jsonc" },
    ],
    // What `available_commands_update` lists besides the files (opencode 1.19 and 2.0; 1.19 runs
    // `compact` too without listing it).
    builtin: &[
        ("init", "guided AGENTS.md setup", None),
        (
            "review",
            "review changes [commit|branch|pr], defaults to uncommitted",
            Some("[commit|branch|pr]"),
        ),
        ("compact", "Compact the session", None),
    ],
};

const AGENTS: &[Agent] = &[Agent {
    id: "opencode",
    name: "opencode",
    program: "opencode",
    args: &["acp"],
    extra_args: None,
    version_args: Some(&["--version"]),
    models: Some(opencode::models_listing),
    // Ask and Full only: Auto needs a reviewer opencode does not have, and read-only and
    // accept-edits are not worth their rules.
    permission_modes: &[PermissionMode::Ask, PermissionMode::Full],
    permission_env: Some(opencode::apply_rules),
    start_warning: None,
    session_mode: None,
    server_password_env: Some("OPENCODE_SERVER_PASSWORD"),
    // 2.0 counts the whole turn.
    session_usage: Some(SessionUsage {
        before: 2,
        args: &["export"],
        parse: opencode::exported_usage,
    }),
    fork: true,
    compact_command: Some("/compact"),
    untitled_prefix: Some("New session - "),
    icon: Some(include_str!("../icons/opencode.svg")),
    catalog: Some(&OPENCODE_CATALOG),
    install: "curl -fsSL https://opencode.ai/v2/install | bash",
    url: Some("https://opencode.ai/docs/"),
    folders: Some(&Folders {
        files: Some(opencode::stored_folders),
        command: Some(FoldersCommand {
            // `--standalone` runs a private server that ends with the command.
            args: &["api", "--standalone", "GET", "/api/project"],
            env: &[("OPENCODE_DISABLE_AUTOUPDATE", "1")],
            parse: opencode::listed_folders,
        }),
    }),
    live_output: true,
    dialect: Dialect::PLAIN,
}];

struct OpencodePlugin(Acp);

impl Default for OpencodePlugin {
    fn default() -> Self {
        Self(Acp::new(AGENTS))
    }
}

impl Plugin for OpencodePlugin {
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

qcc_plugin_sdk::export_plugin!(OpencodePlugin);
