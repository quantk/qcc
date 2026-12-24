//! The delta grammar: what a provider bridge is allowed to say.
//!
//! A delta is a parsed *semantic* unit — never a raw provider event and never a finished
//! [`crate::ThreadEvent`]. Deltas carry provider-native join keys ([`ItemKey`]); the delta
//! assembler maps them to the ids it mints.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::interaction::InteractionRequest;
use crate::item::{ItemShape, ItemStatus, ItemTask};
use crate::provider::McpServerStatus;
use crate::thread::TurnStatus;
use crate::usage::UsageSnapshot;
use crate::wait::WaitReport;

/// Provider-side identity of an item within a session.
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "camelCase")]
pub enum ItemKey {
    /// The provider names its items (tool-call id, message id).
    Provider(String),
    /// An anonymous stream; the bridge picks the name (`assistant`, `thinking-2`).
    /// The key is released when the stream closes or a non-text item opens.
    Stream(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum TextChannel {
    AgentMessage,
    Reasoning,
    Plan,
}

impl TextChannel {
    pub fn shape(self, text: String) -> ItemShape {
        match self {
            Self::AgentMessage => ItemShape::AgentMessage { text },
            Self::Reasoning => ItemShape::Reasoning { text },
            Self::Plan => ItemShape::Plan { text },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind")]
pub enum Delta {
    /// The provider took a prompt (or started work on its own). Only this delta and a
    /// claiming [`Delta::TurnBoundary`] ever open a turn.
    #[serde(rename = "turn.open")]
    TurnOpen,

    #[serde(rename = "turn.boundary")]
    TurnBoundary {
        status: TurnStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        /// With no turn open, own one only if submitted input is still waiting for a
        /// turn. A provider-terminal fallback signal on an idle thread settles nothing.
        #[serde(default)]
        claim_if_idle: bool,
        /// Where the session stands once the turn is over, in the provider's own
        /// terms: what a fork from this turn starts from (`fork-at`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        point: Option<String>,
    },

    /// `parent`, on this and the other item deltas, is the call whose sub-agent
    /// took the step (see [`crate::Item::parent`]). It counts where the item first
    /// appears; a parent the assembler does not know is dropped.
    #[serde(rename = "item.open")]
    ItemOpen {
        key: ItemKey,
        shape: ItemShape,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<ItemKey>,
    },

    /// Always carries the full terminal shape.
    #[serde(rename = "item.close")]
    ItemClose {
        key: ItemKey,
        shape: ItemShape,
        status: ItemStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<ItemKey>,
    },

    /// Streamed text. Opens the item on first sight of the key.
    #[serde(rename = "item.text-delta")]
    ItemTextDelta {
        key: ItemKey,
        channel: TextChannel,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<ItemKey>,
    },

    /// Settles a text stream with the provider-final `text` or, absent that, with what
    /// was streamed.
    #[serde(rename = "item.text-close")]
    ItemTextClose {
        key: ItemKey,
        channel: TextChannel,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<ItemKey>,
    },

    /// What an open command or tool call printed since the last such delta. It is
    /// shown while the item runs and never journaled: the item's close carries the
    /// output that stays. One for an item that is not open is dropped.
    #[serde(rename = "item.output-delta")]
    ItemOutputDelta { key: ItemKey, text: String },

    /// The task the agent runs an open item as. With `background`, the item stays
    /// open past the turn, and its close may come whenever it ends.
    #[serde(rename = "item.task")]
    ItemTask { key: ItemKey, task: ItemTask },

    #[serde(rename = "usage")]
    Usage { usage: UsageSnapshot },

    /// The provider needs the user: an approval or a question. `request_id` is the
    /// provider-side handle the resolution is sent back with.
    #[serde(rename = "interaction.request")]
    InteractionRequest {
        request_id: String,
        /// The item the request is about, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item: Option<ItemKey>,
        request: InteractionRequest,
    },

    /// The provider's durable handle for this session, for a bridge that learns it
    /// only after `start` returned (the agent answers its handshake later).
    #[serde(rename = "session.identity")]
    SessionIdentity { provider_session: String },

    /// The agent's name for its conversation, new or changed. It names the thread
    /// unless the thread was named in qcc.
    #[serde(rename = "session.title")]
    SessionTitle { title: String },

    /// The model and effort the session actually runs: what the agent took when
    /// the thread left them to it, or switched to on its own. Each report replaces
    /// the one before whole; `None`: the agent does not say.
    #[serde(rename = "session.model")]
    SessionModel {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
    },

    /// The slash commands the session offers now, whole: each report replaces the
    /// one before. The core answers with them for the thread while the session
    /// lives; they never reach the timeline.
    #[serde(rename = "session.commands")]
    SessionCommands { commands: Vec<crate::provider::AgentCommand> },

    /// A fresh provider session was constructed: provider-native ids start over.
    #[serde(rename = "session.reset")]
    SessionReset,

    /// The provider session is gone. Settles whatever is still open.
    #[serde(rename = "session.ended")]
    SessionEnded {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },

    /// How one MCP server of the session is doing now. A fresh session starts with
    /// none known.
    #[serde(rename = "mcp.status")]
    McpStatus { server: McpServerStatus },

    #[serde(rename = "mcp.removed")]
    McpRemoved { name: String },

    /// What the agent waits on in the background now, whole: each report replaces
    /// the one before. A session that ends takes its waits with it.
    #[serde(rename = "waits")]
    Waits { waits: Vec<WaitReport> },

    /// The agent would not stop the task it was asked to (`stop-task`). That it did
    /// needs no word of its own: the item closes and the wait goes.
    #[serde(rename = "task.stop-failed")]
    TaskStopFailed { id: String, message: String },

    #[serde(rename = "context.usage")]
    ContextUsage { context: crate::context::ContextUsage },

    /// The agent compacted its context, asked to or on its own.
    #[serde(rename = "context.compacted")]
    ContextCompacted { compaction: Compaction },

    /// How much of its account's usage limits the agent has spent. Limits belong to
    /// the provider's account, not to the thread: the core keeps them per provider
    /// and they never reach the timeline.
    #[serde(rename = "rate.limits")]
    RateLimits { limits: crate::limits::RateLimits },

    #[serde(rename = "provider.error")]
    ProviderError { message: String },

    #[serde(rename = "provider.warning")]
    ProviderWarning { message: String },

    /// Provider traffic the bridge recognised as unknown. Kept for diagnostics.
    #[serde(rename = "unhandled")]
    Unhandled { payload: Value },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Compaction {
    /// The agent did it on its own, its context being full.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
    /// About how many tokens the context held before and after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_before: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_after: Option<u64>,
}
