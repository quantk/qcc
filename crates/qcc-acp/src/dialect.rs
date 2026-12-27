//! What an agent does its own way where the protocol leaves room or falls short. An agent that
//! needs none of it is described with [`Dialect::PLAIN`].

use qcc_plugin_sdk::types::{PermissionMode, SkillRef};
use serde_json::Value;

/// What a process is about to be started for.
#[derive(Debug, Clone, Copy)]
pub struct Launch<'a> {
    pub mode: Option<PermissionMode>,
    /// An earlier session is continued.
    pub resume: bool,
    /// The process only lists the models and is closed after.
    pub listing: bool,
    /// Folders of the thread's project besides its working directory.
    pub extra_dirs: &'a [String],
    /// The session's skills that the agent loads itself ([`Dialect::loads_skill`]).
    pub skills: &'a [SkillRef],
}

/// What [`Dialect::launch`] adds to the start of a process.
#[derive(Debug, Default)]
pub struct Launched {
    /// Appended to the agent's arguments.
    pub args: Vec<String>,
    /// Set over the variables of the same name.
    pub env: Vec<(String, String)>,
    /// The working directory of a listing's session.
    pub listing_cwd: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Dialect {
    /// Prepares what the process is started with, such as a settings file.
    pub launch: fn(&Launch<'_>) -> Result<Launched, String>,
    /// The agent tells its models only in a session: one is started to list them, so `launch`
    /// has to keep it out of the agent's history.
    pub models_from_session: bool,
    /// The model id qcc shows and stores for a value of the session's `model` option.
    pub model_id: fn(&str) -> String,
    /// Rewrites a `tool_call`, a `tool_call_update` or the `toolCall` of a permission request into
    /// the terms the bridge reads; the second argument is the session's working directory.
    pub tool_call: fn(&mut Value, &str),
    /// What the user can do about an error the agent answered with.
    pub explain: fn(&str) -> Option<&'static str>,
    /// Adjusts an entry of `mcpServers` to what the agent takes.
    pub mcp_server: fn(&mut Value),
    /// Whether the agent refused a session because it could not reach the MCP server of this
    /// name. The session is then started without it.
    pub mcp_failure: fn(&str, &str) -> bool,
    /// Every message and thought chunk is a whole one, not a piece of one being streamed.
    pub whole_messages: bool,
    /// Whether the agent offers this skill of qcc's with a tool of its own. Such a skill goes to
    /// `launch` and is left out of the list in the session context.
    pub loads_skill: fn(&SkillRef) -> bool,
}

impl Dialect {
    pub const PLAIN: Self = Self {
        launch: |_| Ok(Launched::default()),
        models_from_session: false,
        model_id: str::to_owned,
        tool_call: |_, _| {},
        explain: |_| None,
        mcp_server: |_| {},
        mcp_failure: |_, _| false,
        whole_messages: false,
        loads_skill: |_| false,
    };
}

impl Default for Dialect {
    fn default() -> Self {
        Self::PLAIN
    }
}
