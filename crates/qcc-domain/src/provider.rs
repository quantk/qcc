//! What plugins declare about the extension points they contribute.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::ProviderId;

/// How much an agent may do without asking the user. A thread without a mode runs
/// with the agent's own configuration.
///
/// Variants are ordered from the strictest to the loosest; a spawned thread may never
/// run looser than its parent.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    /// Nothing is asked; whatever would change something is refused.
    ReadOnly,
    /// Everything the agent wants approved is asked of the user.
    Ask,
    /// File edits inside the working directory go through; the rest is asked.
    AcceptEdits,
    /// The provider's own automatic reviewer decides; the user is not asked.
    Auto,
    /// Nothing is asked and nothing is sandboxed.
    Full,
}

impl PermissionMode {
    pub const ALL: [Self; 5] =
        [Self::ReadOnly, Self::Ask, Self::AcceptEdits, Self::Auto, Self::Full];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::Ask => "ask",
            Self::AcceptEdits => "accept-edits",
            Self::Auto => "auto",
            Self::Full => "full",
        }
    }

    /// The loosest of `supported` that allows no more than `self`: how a mode is
    /// carried over to an agent that cannot enforce it exactly.
    pub fn fit(self, supported: &[Self]) -> Option<Self> {
        supported.iter().copied().filter(|mode| *mode <= self).max()
    }
}

impl std::str::FromStr for PermissionMode {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL.into_iter().find(|mode| mode.as_str() == text).ok_or_else(|| {
            format!(
                "unknown permission mode {text:?}; use read-only, ask, accept-edits, auto or full"
            )
        })
    }
}

/// Session-behaviour facts reported by the provider's own code.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderCapabilities {
    /// A session can be resumed from its provider session handle.
    pub resume: bool,
    /// Input sent while a turn is running can be fed into that turn.
    pub steer: bool,
    #[serde(default)]
    pub permission_modes: Vec<PermissionMode>,
    /// qcc's MCP servers can be changed in a running session; without it, a change
    /// waits for the thread's next session.
    #[serde(default)]
    pub mcp_live: bool,
    /// The session's context can be compacted when the user asks.
    #[serde(default)]
    pub compact: bool,
    /// The provider can tell which skills its agent finds by itself.
    #[serde(default)]
    pub list_skills: bool,
    /// The provider can tell which slash commands its agent runs from a message.
    #[serde(default)]
    pub list_commands: bool,
    /// The provider reports what its agent's context window holds, part by part
    /// (`context.usage` deltas). Without it, only how full the window is is known.
    #[serde(default)]
    pub context_usage: bool,
    /// The agent looks at attached images (PNG, JPEG, GIF, WebP) as images. Without
    /// it, it is told where they are saved, like any other attached file.
    #[serde(default)]
    pub images: bool,
    /// The provider reports its account's usage limits (`rate.limits` deltas) and
    /// can be asked for them without a session.
    #[serde(default)]
    pub rate_limits: bool,
    #[serde(default, skip_serializing_if = "ForkSupport::is_none")]
    pub fork: ForkSupport,
    /// What the provider can do about its agent's own memory.
    #[serde(default, skip_serializing_if = "NativeMemory::is_none")]
    pub native_memory: NativeMemory,
    /// The provider reads what its agent keeps in its own memory, for a plugin to
    /// take it over.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_native_memory: bool,
    /// The provider tells which folders the user worked in with its agent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub list_folders: bool,
    /// The provider tells what a command prints while it runs. Without it, a command
    /// that seems silent may only not be told of.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub live_output: bool,
}

/// What a provider can do about the memory its agent keeps by itself between
/// sessions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum NativeMemory {
    /// The agent keeps none.
    #[default]
    None,
    /// The provider turns it off for a session when asked.
    Switchable,
    /// The agent keeps one the provider cannot turn off.
    AlwaysOn,
}

impl NativeMemory {
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }
}

/// From which points a provider can fork a session into a new one holding the
/// conversation up to there, leaving the old session as it was.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ForkSupport {
    #[default]
    None,
    /// Only the whole session, as it is now: from its latest turn.
    Latest,
    /// From the end of any turn that reported a point.
    Any,
}

impl ForkSupport {
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderInfo {
    pub id: ProviderId,
    pub name: String,
    pub capabilities: ProviderCapabilities,
    /// The agent's mark as an SVG document. Clients use only its shape and paint
    /// it in the color of the text around it. Absent: they show the name's initials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The program that must be on this computer for the agent to run. Absent: it
    /// needs none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<AgentProgram>,
}

/// The program of a provider's agent, as the provider describes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AgentProgram {
    /// The name the plugin runs it by.
    pub name: String,
    /// How to install it: a command for the user to run, which qcc never runs.
    pub install: String,
    /// Where installing it is described.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A folder the user worked in with an agent, as its provider tells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AgentFolder {
    /// Absolute.
    pub path: String,
    /// The agent's own name of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// When the agent last worked there, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used: Option<u64>,
    /// How many sessions the agent keeps of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sessions: Option<u32>,
}

impl ProviderInfo {
    /// The largest mark a provider may declare; a larger one is left out.
    pub const MAX_ICON_BYTES: usize = 16 * 1024;
}

/// Whether `icon` can be a provider's mark: a small SVG document. It is only a
/// first check; the client still draws it as an image, never as markup of its own.
pub fn plausible_icon(icon: &str) -> bool {
    let icon = icon.trim();
    icon.len() <= ProviderInfo::MAX_ICON_BYTES
        && icon.starts_with("<svg")
        && icon.ends_with("</svg>")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct EnvironmentInfo {
    pub id: String,
    pub name: String,
    /// It can also tell what changed in a directory it did not make, so threads
    /// without an environment can show their changes through it.
    #[serde(default)]
    pub inspects_directories: bool,
    /// It can be told where to make its directory and what to call its branch.
    #[serde(default)]
    pub custom_placement: bool,
    /// It saves the files of a directory as checkpoints and starts a new
    /// directory from one.
    #[serde(default)]
    pub checkpoints: bool,
    /// It can get commits from a remote and make its directory from them.
    #[serde(default)]
    pub fetches: bool,
    /// It can copy a repository from its server for directories to be made from.
    #[serde(default)]
    pub clones: bool,
}

/// Where a plugin's view appears in the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum UiPlacement {
    /// A screen of its own, next to the overview.
    App,
    /// A tab of the thread view.
    ThreadTab,
    /// A tab of the panel beside the thread view.
    ThreadPanel,
}

/// Which threads a thread tab is offered for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum UiScope {
    AllThreads,
    /// Only threads of a provider the same plugin contributes.
    OwnThreads,
}

/// A view a plugin draws from the fixed set of UI nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UiViewInfo {
    pub id: String,
    pub title: String,
    pub placement: UiPlacement,
    pub scope: UiScope,
    /// A page of the plugin's web bundle shown instead of UI nodes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<String>,
    /// An icon of the app's set by its kebab-case name (`"git-merge"`). An app that
    /// does not know the name, or gets none, draws its default plugin icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ModelInfo {
    /// What the agent is started with.
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The model the agent uses when none is chosen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_default: bool,
    /// The effort levels the model takes, from the least to the most thinking, as
    /// the provider names them. Empty: effort cannot be chosen for it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
    /// The level the model runs at when none is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_effort: Option<String>,
}

/// A skill an agent finds by itself (its own folders, its plugins), as it reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AgentSkill {
    pub name: String,
    pub description: String,
    /// Where the agent has it from, in its own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Its `SKILL.md`, when known: absolute, from the home as `~/…`, or relative to
    /// the working directory asked about (the daemon's, when asked about none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default)]
    pub origin: SkillOrigin,
}

/// Whether a skill is one the user has (installed by them, their project, an agent's
/// plugin, an administrator, their account) or one the agent itself comes with. The
/// provider says, since only it reads the agent's own way of telling.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum SkillOrigin {
    #[default]
    Installed,
    BuiltIn,
}

/// A slash command an agent runs when a message sent through qcc starts with
/// `/name`, as its provider reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AgentCommand {
    /// Without the slash.
    pub name: String,
    pub description: String,
    /// What goes after the name, as the agent describes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    /// Where it is from, in the agent's own words (`built-in`, `user`, `project`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// How the work of an environment goes back to the directory it was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum DeliverMode {
    /// As changes not yet saved there (uncommitted, for git).
    Apply,
    /// Saved in the environment and merged (a commit and a git merge).
    Merge,
}

/// How a file differs from what an environment started from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    /// New and not yet known to version control.
    Untracked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ChangedFile {
    /// Relative to the root of the environment.
    pub path: String,
    /// Where a file that moved was; its kind is `Modified` then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    /// Line counts; absent for binary files and untracked ones. Both are 0 for a file that
    /// only moved, whatever is in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additions: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deletions: Option<u32>,
}

impl ChangedFile {
    /// It is somewhere else and otherwise as it was.
    pub fn only_moved(&self) -> bool {
        self.old_path.is_some() && (self.additions, self.deletions) == (Some(0), Some(0))
    }

    pub fn moved(&self) -> Option<MovedFile> {
        let old_path = self.old_path.clone()?;
        Some(MovedFile { path: self.path.clone(), old_path })
    }
}

/// A changed file that is not where it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct MovedFile {
    pub path: String,
    pub old_path: String,
}

/// What a thread changed in its environment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct EnvironmentChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// What the changes are measured against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    pub files: Vec<ChangedFile>,
    /// The revisions saved since the base (commits, for git), newest first. Their ids
    /// name the ends of a [`ChangeScope::Revisions`] range.
    #[serde(default)]
    pub revisions: Vec<Revision>,
    /// For [`ChangeScope::Since`]: the files where what is new could not be told apart
    /// from what came from elsewhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mixed: Vec<String>,
}

/// A saved state of an environment's work: a commit, for git.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Revision {
    pub id: String,
    /// One line about it (a commit's subject).
    pub title: String,
    /// When it was made, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<u64>,
    /// Who made it, by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

/// Which part of a thread's work its changes tell.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChangeScope {
    /// Everything since the base, saved or not.
    #[default]
    All,
    /// Only what is not saved yet (uncommitted, for git).
    Unsaved,
    /// Between revisions listed in [`EnvironmentChanges::revisions`].
    Revisions {
        /// The changes after this revision; absent: after the base.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        /// Up to this revision, included; absent: up to the directory as it is now.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },
    /// What the work has beyond what it had at this revision, which the directory was at
    /// before, without what came from elsewhere meanwhile (the target branch, for git).
    Since { revision: String },
}

impl ChangeScope {
    pub fn is_all(&self) -> bool {
        *self == Self::All
    }
}

/// A named value a plugin command takes. Every value is text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommandParam {
    pub name: String,
    pub label: String,
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// The CLI's words without a `--name` go here, separated by spaces.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub positional: bool,
}

/// A command a plugin contributes to the CLI and the app's command palette.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommandInfo {
    pub id: String,
    pub title: String,
    pub description: String,
    /// The command acts on a thread, which the caller names.
    pub thread: bool,
    pub params: Vec<CommandParam>,
}

/// Instructions for agents that a plugin offers to agent sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SkillInfo {
    pub name: String,
    /// When the agent should read it.
    pub description: String,
    /// Markdown.
    pub body: String,
    /// Offered only to threads that ask for it, not to every session.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_request: bool,
}

/// What a plugin's setting holds, which also says how a client asks for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum SettingKind {
    Text,
    /// `true` or `false`.
    Flag,
    Choice {
        options: Vec<String>,
    },
    /// The id of an agent provider.
    Provider,
    /// A model of the provider the setting `provider` holds.
    Model {
        provider: String,
    },
    /// An effort level of the model the setting `model` holds, for the provider
    /// the setting `provider` holds.
    Effort {
        provider: String,
        model: String,
    },
    PermissionMode,
    /// The name of a secret the plugin reads; clients set its value in the secret
    /// store, never in the settings.
    Secret,
    /// Rows with these columns. The value is a JSON array of objects keyed by
    /// column id; see [`records`].
    Records {
        columns: Vec<SettingColumn>,
    },
}

/// What a column of a [`SettingKind::Records`] setting holds, as for a setting of
/// that kind. The columns `Model` and `Effort` name are of the same row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum SettingColumnKind {
    Text,
    Secret,
    Provider,
    Model { provider: String },
    Effort { provider: String, model: String },
}

/// A column of a [`SettingKind::Records`] setting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SettingColumn {
    pub id: String,
    pub label: String,
    pub kind: SettingColumnKind,
    /// What a row means when the cell is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

/// A row of a records setting: cells by column id, empty ones left out.
pub type Record = BTreeMap<String, String>;

/// The rows of a records setting. Besides its JSON form the value may be written
/// the short way, for the command line: rows separated by commas, semicolons or
/// new lines, cells by spaces, in the order of the columns, trailing ones left
/// out (`https://gitlab.com, https://gitlab.example.com GITLAB_WORK`).
pub fn records(columns: &[SettingColumn], value: &str) -> Result<Vec<Record>, String> {
    let rows = if value.trim_start().starts_with(['[', '{']) {
        let rows: Vec<BTreeMap<String, String>> = serde_json::from_str(value)
            .map_err(|error| format!("not a list of rows with text cells: {error}"))?;
        for key in rows.iter().flat_map(BTreeMap::keys) {
            if !columns.iter().any(|column| &column.id == key) {
                return Err(format!("no column {key:?}"));
            }
        }
        rows
    } else {
        let mut rows = Vec::new();
        for row in value.split([',', ';', '\n']).map(str::trim).filter(|row| !row.is_empty()) {
            let cells: Vec<&str> = row.split_whitespace().collect();
            if cells.len() > columns.len() {
                return Err(format!(
                    "{row:?} has {} cells, the rows have {}: {}",
                    cells.len(),
                    columns.len(),
                    columns.iter().map(|column| column.id.as_str()).collect::<Vec<_>>().join(", ")
                ));
            }
            let cells = columns
                .iter()
                .zip(cells)
                .map(|(column, cell)| (column.id.clone(), cell.to_owned()));
            rows.push(cells.collect());
        }
        rows
    };
    Ok(rows
        .into_iter()
        .map(|row| row.into_iter().filter(|(_, cell)| !cell.trim().is_empty()).collect())
        .collect())
}

/// A setting of a plugin's own. Every value is text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SettingField {
    /// Letters, digits, `-` and `_`; unique within the plugin.
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub kind: SettingKind,
    /// What the plugin is told while the user has not set it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

impl SettingField {
    /// Why `value` cannot be this setting's, or `None` if it can. `providers` are
    /// the ids of the agent providers there are; `secret_allowed` says whether the
    /// plugin may read a secret of that name.
    pub fn problem(
        &self,
        value: &str,
        providers: &[&str],
        secret_allowed: &dyn Fn(&str) -> bool,
    ) -> Option<String> {
        let id = &self.id;
        let secret_problem = |name: &str| {
            crate::check_secret_name(name).err().map(|problem| format!("{id}: {problem}")).or_else(
                || {
                    (!secret_allowed(name))
                        .then(|| format!("{id}: the plugin may not read the secret {name}"))
                },
            )
        };
        match &self.kind {
            SettingKind::Flag if value != "true" && value != "false" => {
                Some(format!("{id} is true or false, not {value:?}"))
            }
            SettingKind::Choice { options } if !options.iter().any(|option| option == value) => {
                Some(format!("{id} is one of {}, not {value:?}", options.join(", ")))
            }
            SettingKind::Provider if !providers.contains(&value) => {
                Some(format!("{id}: no plugin provides {value:?}"))
            }
            SettingKind::PermissionMode => value.parse::<PermissionMode>().err(),
            SettingKind::Secret => secret_problem(value),
            SettingKind::Records { columns } => match records(columns, value) {
                Err(problem) => Some(format!("{id}: {problem}")),
                Ok(rows) => columns
                    .iter()
                    .filter(|column| column.kind == SettingColumnKind::Secret)
                    .flat_map(|column| rows.iter().filter_map(|row| row.get(&column.id)))
                    .find_map(|name| secret_problem(name)),
            },
            _ => None,
        }
    }

    /// The value as it is kept: records in their JSON form, whichever way they
    /// were written. Other kinds are kept as given.
    pub fn normalized(&self, value: &str) -> String {
        match &self.kind {
            SettingKind::Records { columns } => match records(columns, value) {
                Ok(rows) => serde_json::to_string(&rows).unwrap_or_else(|_| value.to_owned()),
                Err(_) => value.to_owned(),
            },
            _ => value.to_owned(),
        }
    }
}

/// A skill as an agent session gets it: a file it can read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SkillRef {
    pub name: String,
    pub description: String,
    /// Absolute path of the skill's `SKILL.md`.
    pub path: String,
}

/// An MCP server an agent session connects to, on top of those the agent's own
/// configuration names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpServer {
    /// Letters, digits, `_` and `-`: agents use it in tool names and config keys.
    pub name: String,
    pub transport: McpTransport,
}

/// How an agent reaches an MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum McpTransport {
    Stdio {
        command: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        args: Vec<String>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        env: BTreeMap<String, String>,
    },
    /// A server the agent reaches over streamable HTTP.
    Http {
        url: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        headers: BTreeMap<String, String>,
    },
}

/// How an MCP server of a session is doing, as its agent reports it. Covers the
/// servers of the agent's own configuration too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpServerStatus {
    pub name: String,
    pub state: McpState,
    /// Why it failed, in the agent's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum McpState {
    Starting,
    Ready,
    Failed,
    /// The server wants the user to sign in, in the agent itself.
    NeedsAuth,
    /// Turned off for this session.
    Disabled,
}

#[cfg(test)]
mod tests {
    use super::PermissionMode::{AcceptEdits, Ask, Auto, Full};
    use super::{ProviderInfo, plausible_icon};

    #[test]
    fn a_mark_is_a_small_svg_document() {
        let mark = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M0 0h24v24H0z"/></svg>"#;
        assert!(plausible_icon(mark));
        assert!(plausible_icon(&format!("  {mark}\n")));
        assert!(!plausible_icon("<img src=x>"));
        assert!(!plausible_icon("<svg>"));
        assert!(!plausible_icon(""));
        let path = "M0 0".repeat(ProviderInfo::MAX_ICON_BYTES / 4);
        assert!(!plausible_icon(&format!("<svg><path d=\"{path}\"/></svg>")));
    }

    #[test]
    fn modes_are_ordered_from_strictest_to_loosest() {
        assert!(Ask < AcceptEdits && AcceptEdits < Auto && Auto < Full);
    }

    #[test]
    fn a_mode_fits_an_agent_that_cannot_enforce_it_by_tightening() {
        let without_auto = [Ask, AcceptEdits, Full];
        assert_eq!(Auto.fit(&without_auto), Some(AcceptEdits));
        assert_eq!(Full.fit(&without_auto), Some(Full));
        assert_eq!(Ask.fit(&[AcceptEdits, Full]), None);
    }

    fn instances() -> super::SettingField {
        use super::{SettingColumn, SettingColumnKind, SettingField, SettingKind};
        let column = |id: &str, kind, default: Option<&str>| SettingColumn {
            id: id.into(),
            label: id.into(),
            kind,
            default: default.map(Into::into),
        };
        SettingField {
            id: "instances".into(),
            label: "Instances".into(),
            description: None,
            kind: SettingKind::Records {
                columns: vec![
                    column("url", SettingColumnKind::Text, None),
                    column("token", SettingColumnKind::Secret, Some("GITLAB_TOKEN")),
                ],
            },
            default: None,
        }
    }

    #[test]
    fn records_are_read_from_json_or_the_short_form_and_kept_as_json() {
        let field = instances();
        let json =
            r#"[{"url":"https://a.example"},{"token":"GITLAB_B","url":"https://b.example"}]"#;
        assert_eq!(field.normalized("https://a.example, https://b.example GITLAB_B"), json);
        assert_eq!(field.normalized(json), json);
        assert_eq!(
            field.normalized(r#"[{"url":"https://a.example","token":" "}]"#),
            r#"[{"url":"https://a.example"}]"#
        );
        assert_eq!(field.normalized(""), "[]");
        let super::SettingKind::Records { columns } = &field.kind else { unreachable!() };
        let errors = [
            ("https://a GITLAB_A extra", "has 3 cells"),
            (r#"[{"host":"a"}]"#, "no column \"host\""),
            (r#"[{"url":1}]"#, "not a list of rows"),
            (r#"{"url":"a"}"#, "not a list of rows"),
        ];
        for (value, expected) in errors {
            let error = super::records(columns, value).unwrap_err();
            assert!(error.contains(expected), "{value}: {error}");
        }
    }

    #[test]
    fn secret_names_in_settings_must_be_well_formed_and_allowed() {
        let allowed = |name: &str| name.starts_with("GITLAB_");
        let field = instances();
        assert_eq!(field.problem("https://a GITLAB_A, https://b", &[], &allowed), None);
        let problem = field.problem("https://a OTHER", &[], &allowed).unwrap();
        assert!(problem.contains("may not read the secret OTHER"), "{problem}");
        let problem = field.problem("https://a 1GITLAB", &[], &allowed).unwrap();
        assert!(problem.contains("is not a secret name"), "{problem}");

        let token = super::SettingField { kind: super::SettingKind::Secret, ..field };
        assert_eq!(token.problem("GITLAB_TOKEN", &[], &allowed), None);
        assert!(token.problem("TOKEN", &[], &allowed).is_some());
        assert!(token.problem("", &[], &allowed).is_some());
    }
}
