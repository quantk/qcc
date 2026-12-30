use std::collections::BTreeMap;

use qcc_domain::{
    AgentCommand, AgentSkill, Attachment, Automation, AutomationId, AutomationRun, AutomationSpec,
    ChangeScope, ChangedFile, CommandInfo, CommentId, DeliverMode, DiffSide, EnvironmentChanges,
    EnvironmentInfo, IconColor, InteractionId, InteractionResolution, ItemId, LineComment,
    LiveOutput, McpTransport, ModelInfo, MovedFile, PermissionMode, Project, ProjectIcon,
    ProjectId, ProviderId, ProviderInfo, ProviderLimits, ReviewSourceInfo, SecretBackend,
    SecretInfo, SecretScope, SettingField, Thread, ThreadEvent, ThreadId, ThreadState, ToolBucket,
    TurnId, TurnStatus, UiViewInfo, UsageBucket,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Method;
pub use crate::browser::*;
pub use crate::desktop::{DesktopCatalog, DesktopSettings};
pub use crate::reviews::*;
pub use crate::terminal::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Empty {}

// ----- daemon -----------------------------------------------------------------------

method!(
    /// Liveness and identity of the daemon.
    DaemonStatus, "daemon.status", Empty => DaemonStatusResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DaemonStatusResult {
    pub version: String,
    pub protocol: u32,
    pub pid: u32,
    pub data_dir: String,
    pub socket: String,
}

// ----- threads ----------------------------------------------------------------------

method!(
    /// Create a thread and start its provider session. Returns as soon as the thread
    /// exists; progress arrives as events.
    ThreadSpawn, "thread.spawn", ThreadSpawnParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSpawnParams {
    pub provider: ProviderId,
    /// Working directory of the thread, or what its environment is made from.
    pub cwd: String,
    /// Id of a contributed environment that makes the thread a working directory
    /// of its own from `cwd` (`git-worktree`). Absent: the thread works in `cwd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// What the environment starts from (a git ref). Absent: its default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Where the environment makes the thread's directory: an absolute path.
    /// Absent: a place of the environment's own choosing. Only for an environment
    /// that declared `custom_placement`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_dir: Option<String>,
    /// What the environment calls the thread's branch. Absent: a name of its own.
    /// Only for an environment that declared `custom_placement`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// `branch` may exist already, and then the thread continues on it. Without
    /// this an existing branch is refused.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reuse_branch: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Files attached to `prompt`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<NewAttachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// How hard the model thinks: a level the provider lists for the model.
    /// Absent: the parent's (with the same agent), the user's default for the
    /// agent, or else the agent's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ThreadId>,
    /// The project to group it under. Absent: the parent's project, or else the
    /// project one of whose folders holds `cwd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
    /// How much the agent may do unasked. Absent: the agent's own configuration
    /// decides. Must be a mode the provider lists in its capabilities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// Skills offered on request that the thread gets (`skill.list`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills_enabled: Vec<String>,
    /// Skills every session gets that the thread goes without.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills_disabled: Vec<String>,
    /// The thread whose agent starts this one on the user's behalf. The new thread
    /// stands on its own (no `parent`) and is not held to that thread's mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<ThreadId>,
    /// Kept out of clients' lists and overviews (`Thread::hidden`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Whether qcc tells the parent's agent when the thread finishes
    /// (`Thread::report_to_parent`). Absent: as the settings say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_to_parent: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadResult {
    pub thread: Thread,
}

method!(
    /// Send a user message. With no turn running it starts one, starting or resuming
    /// the provider session if none is attached. While a turn runs it is steered into
    /// that turn or queued behind it, as `delivery` asks.
    ThreadSend, "thread.send", ThreadSendParams => ThreadSendResult
);

/// What to do with a message that arrives while a turn is running.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum SendMode {
    /// Deliver it as its own turn once the running one ends.
    #[default]
    Queue,
    /// Feed it into the running turn. Falls back to queueing when the provider
    /// cannot steer.
    Steer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSendParams {
    pub thread_id: ThreadId,
    pub text: String,
    #[serde(default)]
    pub delivery: SendMode,
    /// What the message is about. qcc tells the agent in a short note along with
    /// it; the note is kept in the timeline with the message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<MessageContext>,
    /// Files attached to the message. The text may be empty when there are some.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<NewAttachment>,
    /// The thread whose agent sends the message. When it is the parent of
    /// `thread_id`, the parent is told once the thread finishes the work, as after
    /// it started the thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<ThreadId>,
}

/// A file to attach to a message: one on the daemon's machine (`path`) or its
/// contents (`data`), like a pasted image. qcc keeps a copy of it with the thread,
/// which the agent can read and the timeline shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct NewAttachment {
    /// An absolute path. A file qcc already keeps for the thread (an attachment of
    /// a message taken back from the queue) is not copied again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The file's contents, base64-encoded. Exactly one of `path` and `data`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    /// The file name to show. Absent: that of `path`, or one made up for `data`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Media type. Absent: told from the contents and the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
}

/// Something a user's message is about, which the agent is told along with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum MessageContext {
    /// The user is looking at this thread.
    Thread { thread_id: ThreadId },
    /// Comments left on the thread's changes: the agent is told them in full.
    Comments { comment_ids: Vec<CommentId> },
}

/// What became of a sent message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Delivery {
    /// It started a turn.
    Started,
    /// It went into the running turn.
    Steered,
    /// It waits for the running turn to end.
    Queued,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSendResult {
    pub delivery: Delivery,
    /// Set when queued: the `queue_id` its `input/submitted` event will carry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_id: Option<String>,
}

method!(
    /// Take a queued message back before it is delivered: to drop it, edit it, or
    /// steer it into the running turn instead. Returns its text and attachments.
    ThreadUnqueue, "thread.unqueue", ThreadUnqueueParams => ThreadUnqueueResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadUnqueueParams {
    pub thread_id: ThreadId,
    /// From `thread.send` or the `input/queued` event.
    pub queue_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadUnqueueResult {
    pub text: String,
    /// Its attachments, which can be sent again by `path`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
}

method!(
    /// Read a file attached to one of the thread's messages, to show it.
    ThreadAttachment, "thread.attachment", ThreadAttachmentParams => ThreadAttachmentResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadAttachmentParams {
    pub thread_id: ThreadId,
    /// `Attachment::path` as the thread's events give it.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadAttachmentResult {
    /// Base64-encoded.
    pub data: String,
    pub mime: String,
}

method!(
    /// Change a thread's permission mode. Refused while a turn runs. An attached
    /// provider session is released; the next message resumes it in the new mode.
    ThreadSetMode, "thread.set_mode", ThreadSetModeParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSetModeParams {
    pub thread_id: ThreadId,
    /// Absent: back to the agent's own configuration.
    #[serde(default)]
    pub permission_mode: Option<PermissionMode>,
}

method!(
    /// Whether one thread goes on by itself after a usage limit cut a turn off,
    /// whatever the settings say; absent: as the settings say. Allowed while a turn
    /// runs.
    ThreadSetAutoResume, "thread.set_auto_resume", ThreadSetAutoResumeParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSetAutoResumeParams {
    pub thread_id: ThreadId,
    #[serde(default)]
    pub enabled: Option<bool>,
}

method!(
    /// Call off the wait of a thread for a usage limit to start over: it stays as the
    /// limit left it until someone writes to it. A no-op when it waits for nothing.
    ThreadCancelResume, "thread.cancel_resume", ThreadCancelResumeParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadCancelResumeParams {
    pub thread_id: ThreadId,
}

method!(
    /// Turn an MCP server set up in qcc on or off for one thread. The agent's own
    /// servers are not qcc's to switch. The threads it starts are not affected.
    /// A provider that declared `mcp_live` changes the running session at once; for
    /// another the session is released as soon as no turn runs, so that the next
    /// message resumes it with the change.
    ThreadSetMcp, "thread.set_mcp", ThreadSetMcpParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSetMcpParams {
    pub thread_id: ThreadId,
    pub server: String,
    pub enabled: bool,
}

method!(
    /// Start the conversation afresh in the same thread: the next message starts a
    /// new session instead of resuming the one before. What came before stays in
    /// the journal as an earlier conversation; transcripts start after it. Refused
    /// while a turn runs.
    ThreadReset, "thread.reset", ThreadResetParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadResetParams {
    pub thread_id: ThreadId,
}

method!(
    /// The turns of a thread that ended, oldest first, and whether the thread can be
    /// forked from each one.
    ThreadTurns, "thread.turns", ThreadTurnsParams => ThreadTurnsResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadTurnsParams {
    pub thread_id: ThreadId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadTurnsResult {
    pub turns: Vec<TurnSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TurnSummary {
    pub turn_id: TurnId,
    /// Its place among the thread's ended turns, from 1: what `qcc thread fork`
    /// takes.
    pub number: u32,
    pub status: TurnStatus,
    /// The first line of the message that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// The first line of the agent's last message in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
    /// Why the thread cannot be forked from it; absent when it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_blocker: Option<String>,
    /// The files a fork from it with `files` starts with; absent when no
    /// checkpoint holds them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<TurnFiles>,
    /// Why the thread cannot be rewound to it; absent when it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rewind_blocker: Option<String>,
    /// The thread was rewound to an earlier turn after it: the agent no longer
    /// knows it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rewound: bool,
}

/// Where the files as they stood after a turn come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TurnFiles {
    /// The checkpoint saved before the next turn, by `environment`.
    Checkpoint { environment: String, checkpoint: String },
    /// It is the thread's latest turn and none runs: the files as they are now,
    /// saved as a checkpoint when the fork is made.
    Now { environment: String },
}

method!(
    /// Fork a thread from the end of one of its turns: a new thread whose agent goes
    /// on from there with the conversation up to it, while the thread it came from
    /// stays as it is. Without `files` only the conversation is forked and the files
    /// are as they are now; with it, the fork gets a new directory whose files are as
    /// they stood after that turn. The fork stands where the thread stands (under
    /// the same parent).
    ThreadFork, "thread.fork", ThreadForkParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadForkParams {
    pub thread_id: ThreadId,
    /// The turn to fork from. Absent: the latest one it can be forked from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    /// An environment that makes the fork a working directory of its own from the
    /// thread's (`git-worktree`). Absent: the fork works in the thread's directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Start the fork's files as they stood after the turn, from the checkpoint
    /// `TurnSummary::files` names, in a new directory of the environment that saved
    /// it (`environment` may name only that one). The thread's own directory is
    /// left as it is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub files: bool,
}

method!(
    /// Take a thread back to the end of one of its turns, in place: its agent goes
    /// on from there with the conversation up to that turn, and forgets the turns
    /// after it, which stay in the timeline marked as rewound. With `files`, the
    /// files of the thread's directory are put back as they stood after that turn,
    /// from its checkpoint, once the files as they are are saved as a checkpoint.
    /// With `undo`, the latest rewind is undone instead, files included if it put
    /// them back; possible until the next turn starts. Refused while a turn runs,
    /// and while another thread works in the same directory.
    ThreadRewind, "thread.rewind", ThreadRewindParams => ThreadRewindResult
);

method!(
    /// What `thread.rewind` with these parameters would do, changing nothing: which
    /// files would change, and why it cannot be done, if it cannot.
    ThreadRewindPreview, "thread.rewind_preview", ThreadRewindParams => RewindPreview
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadRewindParams {
    pub thread_id: ThreadId,
    /// The turn to go back to; ignored with `undo`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    /// Put the files back too, from the checkpoint `TurnSummary::files` names.
    /// Ignored with `undo`, which puts the files back if the rewind did.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub files: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub undo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadRewindResult {
    pub thread: Thread,
    /// The files put back: `added` came back, `modified` was overwritten,
    /// `deleted` was removed.
    pub files: Vec<ChangedFile>,
    /// The checkpoint the files as they were just before were saved in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct RewindPreview {
    /// The turn the thread goes back to, by its place among the ended turns; with
    /// `undo`, the turn the rewind being undone went back to.
    pub number: u32,
    /// How many ended turns after it the agent forgets (with `undo`: gets back).
    pub later_turns: u32,
    /// Why it cannot be done; absent when it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocker: Option<String>,
    /// Why the files cannot be put back; absent when they can (or are not asked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_blocker: Option<String>,
    /// The files that would change, as `ThreadRewindResult::files`.
    pub files: Vec<ChangedFile>,
    /// The checkpoint the files would come from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<String>,
    /// The directory whose files would change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Other open threads working in the same git checkout, which would see the
    /// files change under them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sharing: Vec<ThreadId>,
}

method!(
    /// Ask the agent to compact its context: to sum up the conversation so far and
    /// go on from the summary. Only for a provider that declared `compact`, and
    /// refused while a turn runs. The agent does it in a turn of its own, which
    /// ends with `session/compacted`; a thread without a session resumes one first.
    ThreadCompact, "thread.compact", ThreadCompactParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadCompactParams {
    pub thread_id: ThreadId,
}

method!(
    /// Turn a skill on or off in one thread. Off takes effect when the thread's next
    /// session starts: the agent may have read it already. On is told to a running
    /// session with the next message, so it need not start again.
    ThreadSetSkill, "thread.set_skill", ThreadSetSkillParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSetSkillParams {
    pub thread_id: ThreadId,
    pub skill: String,
    pub enabled: bool,
}

method!(
    /// Go on with another agent, model or effort. Refused while a turn runs. An
    /// attached session is released; with the same provider the next message resumes
    /// it the new way, with another provider a new session starts and is told the
    /// conversation so far. A permission mode the new provider cannot enforce is
    /// dropped.
    ThreadSetAgent, "thread.set_agent", ThreadSetAgentParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSetAgentParams {
    pub thread_id: ThreadId,
    pub provider: ProviderId,
    /// Absent: the agent's default model.
    #[serde(default)]
    pub model: Option<String>,
    /// Absent: the agent's default effort.
    #[serde(default)]
    pub effort: Option<String>,
}

method!(
    /// Interrupt the running turn or release the session. Returns once the provider
    /// answered and everything open is settled.
    ThreadStop, "thread.stop", ThreadStopParams => Empty
);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum StopMode {
    /// Settle the running turn as interrupted; the session stays attached.
    #[default]
    Interrupt,
    /// Also detach the provider session. The thread can be resumed by sending input.
    Release,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadStopParams {
    pub thread_id: ThreadId,
    #[serde(default)]
    pub mode: StopMode,
}

method!(
    /// Stop one task the agent runs — a command, a monitor, a sub-agent — and nothing
    /// else: a running turn goes on, and an idle agent is not woken. It is told with
    /// its next message, or by `thread.report_stopped`. Only for a wait or an item's
    /// task with `can_stop`. Returns once the task ended; an error says why it did not.
    ThreadStopTask, "thread.stop_task", ThreadStopTaskParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadStopTaskParams {
    pub thread_id: ThreadId,
    /// `AgentWait::id` or `ItemTask::id`.
    pub task_id: String,
}

method!(
    /// Tell the agent now, in a turn of its own, of the tasks the user stopped
    /// (`Thread::stopped`) instead of with its next message. Refused while it works.
    ThreadReportStopped, "thread.report_stopped", ThreadReportStoppedParams => ThreadSendResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadReportStoppedParams {
    pub thread_id: ThreadId,
}

method!(ThreadList, "thread.list", ThreadListParams => ThreadListResult);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadListParams {
    #[serde(default)]
    pub include_archived: bool,
    /// Only the threads in this state. `archived` lists the archived ones alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ThreadState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadListResult {
    /// Oldest first.
    pub threads: Vec<Thread>,
}

method!(
    /// Follow every thread, archived ones included: whenever a thread appears or its
    /// projection changes, a [`THREAD_UPDATED`] notification carries the new, whole
    /// projection, until [`ThreadUnsubscribe`] or the connection closes. Streamed text
    /// does not count as a change.
    ///
    /// The answer lists only the threads a window cannot draw itself without: every
    /// thread that is not archived, and the archived ancestors of those.
    /// [`ThreadListArchived`] gives the other archived ones.
    ThreadWatch, "thread.watch", ThreadWatchParams => ThreadListResult
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadWatchParams {
    /// A client-chosen id, echoed in every notification.
    pub subscription: u64,
}

method!(
    /// Every archived thread, for a window to fetch once it has drawn what
    /// [`ThreadWatch`] listed. What a window shows only of an open thread is left out:
    /// `context`, `mcp_servers`, `usage`, and an `activity` that is not the agent's own
    /// message. [`ThreadGet`] gives the whole projection. Watch first, so that no change
    /// falls between the two answers.
    ThreadListArchived, "thread.list_archived", ThreadListArchivedParams => ThreadListArchivedResult
);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadListArchivedParams {
    /// The `revision` of the answer the client already holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub have: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadListArchivedResult {
    /// Names what the list holds: it changes whenever the list does.
    pub revision: String,
    /// Oldest first. Absent when `have` is the revision: the client has the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threads: Option<Vec<Thread>>,
}

/// Notification: a watched thread appeared or changed.
pub const THREAD_UPDATED: &str = "thread.updated";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadUpdatedNotification {
    pub subscription: u64,
    pub thread: Thread,
}

method!(ThreadGet, "thread.get", ThreadGetParams => ThreadResult);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadGetParams {
    pub thread_id: ThreadId,
}

method!(
    /// Put a thread away: release its session, remove its environment and leave it
    /// out of listings. Its timeline stays readable. Refused while a turn runs, and
    /// when removing the environment would lose work unless `force` is set.
    ///
    /// With `descendants`, the threads started under it at any depth go too, deepest
    /// first, and the answer reports each of them. Working descendants are stopped
    /// on the way; the thread itself must not be working. A descendant that refuses
    /// keeps its ancestors (the thread included) out of the archive, so no archived
    /// thread is left with live threads under it; the other branches go on.
    ThreadArchive, "thread.archive", ThreadArchiveParams => ThreadArchiveResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadArchiveParams {
    pub thread_id: ThreadId,
    #[serde(default)]
    pub force: bool,
    /// Archive the threads started under this one as well.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descendants: bool,
    /// End what runs in the terminals of the threads. Without it a thread with a program
    /// running in one is not archived.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stop_terminals: bool,
    /// A client-chosen id. While the call runs, [`THREAD_ARCHIVE_PROGRESS`]
    /// notifications carrying it tell the connection that asked how far it got:
    /// archiving a tree, or removing a worktree, can take a while.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<u64>,
}

/// Notification to the connection that called `thread.archive` with `progress`:
/// the archive moved on. Each one carries every thread of the call as it stands
/// now, so a client only shows the latest. The last one, sent before the answer,
/// has every thread in a final step.
pub const THREAD_ARCHIVE_PROGRESS: &str = "thread.archive_progress";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadArchiveProgressNotification {
    /// The `progress` of the call it is about.
    pub progress: u64,
    /// The threads in the order they are archived: deepest first, the thread asked
    /// for last.
    pub threads: Vec<ArchiveProgress>,
}

/// Where one thread of an archive is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ArchiveProgress {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The thread it is under in this archive; absent for the thread asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ThreadId>,
    pub step: ArchiveStep,
}

/// A step of archiving one thread. The first three are under way, the rest final.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArchiveStep {
    /// Its turn has not come yet.
    Waiting,
    /// Its provider session is being released. `working`: a turn was running, and
    /// releasing the session stops it.
    StoppingSession {
        working: bool,
    },
    /// The environment that made its working directory is removing it.
    RemovingEnvironment {
        /// The environment's name, as it calls itself.
        environment: String,
    },
    Archived,
    /// It stays, and why.
    Refused {
        code: i32,
        message: String,
    },
    /// It stays because a thread under it refused.
    Kept,
}

impl ArchiveStep {
    /// Whether nothing more happens to the thread in this archive.
    pub fn is_final(&self) -> bool {
        matches!(self, Self::Archived | Self::Refused { .. } | Self::Kept)
    }
}

/// The archived thread, and with `descendants` what happened to the threads under
/// it. Without `descendants` this is just `{ thread }`, and a refusal is an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadArchiveResult {
    /// The thread asked for, as it is now: not archived if something under it, or
    /// it itself, refused.
    pub thread: Thread,
    /// Descendants archived by this call, deepest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub archived: Vec<Thread>,
    /// Descendants that were working and were stopped to be archived.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stopped: Vec<ThreadId>,
    /// Threads of the tree, the thread asked for included, that refused and stay
    /// as they were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<ArchiveRefusal>,
    /// Threads left alone because a thread under them refused.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<ThreadId>,
}

/// Why one thread of an archived tree stays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ArchiveRefusal {
    pub thread_id: ThreadId,
    /// The error code archiving it alone would have answered with, such as
    /// `ENVIRONMENT_ERROR` for uncommitted work.
    pub code: i32,
    pub message: String,
}

method!(
    /// The files a thread changed in its environment, and the revisions it saved there.
    ThreadChanges, "thread.changes", ThreadChangesParams => ThreadChangesResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadChangesParams {
    pub thread_id: ThreadId,
    /// Which part of the work; all of it when absent.
    #[serde(default, skip_serializing_if = "ChangeScope::is_all")]
    pub scope: ChangeScope,
    /// Tell a file that moved as one, with its `old_path`, not as one deleted and one added.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renames: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadChangesResult {
    pub changes: EnvironmentChanges,
}

method!(
    /// Files and folders under a thread's working directory whose relative path
    /// matches `query` fuzzily (its characters in order, as fzf matches), best
    /// first. What `.gitignore` leaves out, `.git` and hidden folders are skipped.
    /// The daemon keeps the scanned list for a few seconds, so asking again as the
    /// user types does not walk the tree again.
    ThreadPaths, "thread.paths", ThreadPathsParams => ThreadPathsResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadPathsParams {
    pub thread_id: ThreadId,
    /// Matched against each relative path; every path, shortest first, when empty.
    #[serde(default)]
    pub query: String,
    /// At most this many matches; 50 when absent, never more than 500.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadPathsResult {
    /// Best first.
    pub paths: Vec<PathMatch>,
    /// The folder was too large to scan whole: some paths are missing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PathMatch {
    /// Relative to the working directory, `/`-separated, without a trailing `/`.
    pub path: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dir: bool,
    /// The positions of the matched characters in `path`, counted in characters.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<u32>,
}

method!(
    /// Read a file to show it: text whole up to a size, a picture as its bytes, and
    /// of anything else only its size. A relative `path` is under the thread's working
    /// directory (its worktree, for a thread in one); one that leads out of it (by
    /// `..` or through a link) is refused. An absolute `path` is read wherever it is:
    /// it is for a file the user asked to see. Only a regular file is read.
    ThreadReadFile, "thread.read_file", ThreadReadFileParams => ThreadReadFileResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadReadFileParams {
    pub thread_id: ThreadId,
    /// Relative to the working directory, `/`-separated, or absolute.
    pub path: String,
    /// Text longer than this many bytes is not read; 2 MiB when absent, never more
    /// than 16 MiB. Pictures are read up to 16 MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadReadFileResult {
    /// The path asked for, `/`-separated, without `./`: relative or absolute as asked.
    pub path: String,
    pub size: u64,
    pub content: FileContent,
}

/// What a read file holds, as far as it is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileContent {
    /// UTF-8 text, whole.
    Text { text: String },
    /// A picture, base64-encoded.
    Image { mime: String, data: String },
    /// Neither text nor a picture: not read.
    Binary,
    /// Larger than the limit, which it gives: not read.
    TooLarge { limit: u64 },
}

method!(
    /// A part of a video, sound or 3D model file, so that a large one is played or drawn
    /// without being held whole. The path is taken and checked as by `thread.read_file`.
    /// A file of any other name is refused: `thread.read_file` gives no bytes of it.
    ThreadReadFileRange, "thread.read_file_range", ThreadReadFileRangeParams => ThreadReadFileRangeResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadReadFileRangeParams {
    pub thread_id: ThreadId,
    /// As in [`ThreadReadFileParams::path`].
    pub path: String,
    #[serde(default)]
    pub offset: u64,
    /// How many bytes to read, at most 4 MiB at once; 0 asks only about the file.
    pub length: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadReadFileRangeResult {
    /// Of the whole file.
    pub size: u64,
    /// When the file was last written, in milliseconds since 1970.
    pub modified: u64,
    /// By the file's name, like `video/mp4` or `model/stl`.
    pub mime: String,
    /// The bytes from `offset`, base64-encoded: fewer than asked for at the end.
    pub data: String,
}

method!(
    /// A link by which the browser of a remote device plays a video or a sound, asking
    /// the gateway for byte ranges: a `<video>` cannot send the device's token. It names
    /// one file for one device. Refused to local clients, which read ranges.
    ThreadFileLink, "thread.file_link", ThreadFileLinkParams => ThreadFileLinkResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadFileLinkParams {
    pub thread_id: ThreadId,
    /// As in [`ThreadReadFileParams::path`].
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadFileLinkResult {
    /// A path on the gateway, like `/media/<ticket>`.
    pub url: String,
    pub size: u64,
    /// When the file was last written, in milliseconds since 1970.
    pub modified: u64,
}

method!(
    /// The files and folders in one folder under a thread's working directory, as
    /// git sees it: what `.gitignore` leaves out, `.git`, `node_modules`, `target`
    /// and the like are skipped, as for `thread.paths`, unless `include_ignored`
    /// asks for them too. Folders first, then by name. A link is listed only when
    /// it leads somewhere inside the directory.
    ThreadListDir, "thread.list_dir", ThreadListDirParams => ThreadListDirResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadListDirParams {
    pub thread_id: ThreadId,
    /// Relative to the working directory; the directory itself when empty.
    #[serde(default)]
    pub path: String,
    /// List what git ignores and the always-skipped folders (`node_modules`,
    /// `target`, …) as well, marked `ignored`; `.git` is still left out. Only this
    /// one folder is read, so a huge ignored folder costs nothing until it is
    /// listed itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_ignored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadListDirResult {
    pub entries: Vec<DirEntry>,
    /// The folder had more entries than are listed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DirEntry {
    pub name: String,
    /// Relative to the working directory, `/`-separated.
    pub path: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dir: bool,
    /// A symbolic link (to somewhere inside the working directory).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub link: bool,
    /// In bytes, for a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Left out unless `include_ignored` is asked for: git ignores it, it is one
    /// of the always-skipped folders, or it is inside such a folder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ignored: bool,
}

method!(
    /// Which of these paths exist: what the app asks before it makes a path in an
    /// agent's text a link. A relative path is under the thread's working directory,
    /// and one that leads out of it is never found. An absolute one is looked for
    /// wherever it is, and found if it is a file or a folder.
    ThreadStat, "thread.stat", ThreadStatParams => ThreadStatResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadStatParams {
    pub thread_id: ThreadId,
    /// Relative to the working directory, or absolute; at most 1000.
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadStatResult {
    /// The paths that exist, as asked, in the order asked.
    pub found: Vec<PathMatch>,
}

method!(
    /// Find a word in the files under a thread's working directory: where else a
    /// name is used, for the app's file viewer. The query is a literal, never a
    /// pattern, and matches within one line. Files are walked as for
    /// `thread.list_dir` (what `.gitignore` leaves out, `.git`, `node_modules`,
    /// `target` and the like are skipped), whether or not the directory is a git
    /// repository. Binary files (with a NUL byte) and files over 2 MiB are not
    /// searched, and symbolic links are not followed, so nothing outside the
    /// directory is read. A directory that is not there yet (its environment is
    /// being prepared) has no matches.
    ThreadSearch, "thread.search", ThreadSearchParams => ThreadSearchResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSearchParams {
    pub thread_id: ThreadId,
    /// Taken literally; not empty, and within one line.
    pub query: String,
    /// Only where the query is not part of a longer identifier: a word character
    /// (a letter, digit or `_`) at either end of the query must not be next to
    /// another one. True when absent.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub whole_word: bool,
    /// True when absent.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub case_sensitive: bool,
    /// At most this many matches; 500 when absent, never more than 5000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

fn yes() -> bool {
    true
}

fn is_true(value: &bool) -> bool {
    *value
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSearchResult {
    /// By path, compared segment by segment (`src/a/x.rs` before `src/a.rs`), then
    /// by line and column. Every match is its own entry, several on one line too.
    pub matches: Vec<SearchMatch>,
    /// The search stopped early, at the limit or after 10 seconds of walking a
    /// large directory.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SearchMatch {
    /// Relative to the working directory, `/`-separated.
    pub path: String,
    /// 1-based.
    pub line: u32,
    /// Where the match starts in its line, 1-based, in characters (Unicode scalar
    /// values, not bytes or UTF-16 units), as `path:line:column` is read.
    pub column: u32,
    /// How long the match is, in characters.
    pub length: u32,
    /// The line, without its line ending. A line longer than 300 characters is
    /// cut to that many around the match; `text_start` says where the cut begins.
    pub line_text: String,
    /// The characters of the line left out before `line_text`; the match starts
    /// at character `column - 1 - text_start` of `line_text`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub text_start: u32,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

method!(
    /// Everything a thread changed in its environment, as one unified diff; with
    /// `paths`, only those files. A file that moved is deleted in one place and added in
    /// the other, unless it is in `moved`.
    ThreadDiff, "thread.diff", ThreadDiffParams => ThreadDiffResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadDiffParams {
    pub thread_id: ThreadId,
    /// Only these files, by their paths in `thread.changes`; every file when empty.
    /// A large change is read a few files at a time this way, and none of them is
    /// crowded out of a diff cut short by the others.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// Those of `paths` that `thread.changes` gave an `old_path`: each is compared with the
    /// file that was there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<MovedFile>,
    /// Which part of the work; all of it when absent.
    #[serde(default, skip_serializing_if = "ChangeScope::is_all")]
    pub scope: ChangeScope,
    /// Each changed file whole, its unchanged lines as context around the changes,
    /// instead of a few lines around each change. Meant for a file or two at a time:
    /// the diff of every file in full soon hits the size limit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub full: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadDiffResult {
    pub diff: String,
    /// The diff was cut short because it is too large.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

method!(
    /// Bring what a thread did in its environment back to the directory the
    /// environment was made from: `apply` leaves it there uncommitted, `merge`
    /// commits it on the thread's branch and merges that branch. Refused, changing
    /// nothing, when it does not fit (conflicts) and while a turn runs.
    ThreadDeliver, "thread.deliver", ThreadDeliverParams => ThreadDeliverResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadDeliverParams {
    pub thread_id: ThreadId,
    pub mode: DeliverMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadDeliverResult {
    /// What was done, in a sentence.
    pub message: String,
}

method!(
    /// Move a thread that works in its directory into an environment of its own
    /// (a git worktree), between turns. With `carry_changes` its uncommitted work
    /// goes along and leaves the directory. The session is released; the next one
    /// starts in the new directory and is told the conversation.
    ThreadIsolate, "thread.isolate", ThreadIsolateParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadIsolateParams {
    pub thread_id: ThreadId,
    /// Id of a contributed environment (`git-worktree`).
    pub environment: String,
    #[serde(default)]
    pub carry_changes: bool,
    /// As in `thread.spawn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_dir: Option<String>,
    /// As in `thread.spawn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// As in `thread.spawn`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reuse_branch: bool,
}

method!(
    /// Wait until threads finish: each is done (idle, failed or archived, with
    /// nothing the agent waits on in the background to bring it back) or waits for
    /// the user to answer. Returns at once if that already holds.
    ThreadWait, "thread.wait", ThreadWaitParams => ThreadWaitResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadWaitParams {
    pub thread_ids: Vec<ThreadId>,
    /// Return when any of them finishes instead of all.
    #[serde(default)]
    pub any: bool,
    /// Count a thread as finished once no turn runs in it, even while its agent
    /// still waits on work in the background and will come back on its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub turn: bool,
    /// Give up after this long and say so in `timed_out`. Absent: wait as long as
    /// it takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadWaitResult {
    /// In the order asked.
    pub threads: Vec<WaitedThread>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timed_out: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct WaitedThread {
    pub thread: Thread,
    pub state: ThreadState,
    /// The text of the agent's latest message: usually the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_message: Option<String>,
}

method!(
    /// Read a thread's events after a cursor and optionally keep following it.
    ThreadEvents, "thread.events", ThreadEventsParams => ThreadEventsResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadEventsParams {
    pub thread_id: ThreadId,
    /// Return events with `seq > after`. Zero reads from the beginning.
    #[serde(default)]
    pub after: u64,
    /// Read the thread as it was at this event: what came later is neither returned nor counted
    /// as finishing or replacing anything, and `outputs` stays empty. Not with a subscription.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u64>,
    /// A client-chosen id. When present, events appended later are pushed as
    /// [`THREAD_EVENT`] notifications carrying it, until [`ThreadUnsubscribe`] or
    /// the connection closes. The backlog and the live stream never have a gap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription: Option<u64>,
    /// Asks for the brief timeline. Absent: every event as it was journaled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<BriefTimeline>,
}

/// A backlog for a client that folds it into items and shows their outputs on demand. It folds
/// into the same items, except that a long output is an excerpt ([`Item::cut`]), whose whole is
/// read by [`ThreadItemOutput`]. Left out is what a later event of the same answer replaces: the
/// text deltas of a finished item and what its `item/started` held, and all but the last of the
/// events that each replace the one before. What is pushed to the subscription is never cut.
///
/// [`Item::cut`]: qcc_domain::Item::cut
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct BriefTimeline {
    /// Regular expressions, in the syntax of Rust's `regex`, for the lines the client reads
    /// something off without showing them. A line that one of them matches stays in the excerpt
    /// whole. It is matched as printed, and again without colors, by each part that a carriage
    /// return ends.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ThreadEventsResult {
    pub events: Vec<ThreadEvent>,
    /// What the items running now have printed so far. It is not among the events:
    /// only an item's final output is kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<LiveOutput>,
}

method!(
    /// Read the whole output of an item whose output a brief timeline cut.
    ThreadItemOutput, "thread.item_output", ThreadItemOutputParams => ThreadItemOutputResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadItemOutputParams {
    pub thread_id: ThreadId,
    pub item_id: ItemId,
    /// [`CutOutput::seq`](qcc_domain::CutOutput::seq) of the item: with it the journal of the
    /// thread is not looked through.
    pub seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadItemOutputResult {
    pub output: String,
}

method!(ThreadUnsubscribe, "thread.unsubscribe", ThreadUnsubscribeParams => Empty);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadUnsubscribeParams {
    pub subscription: u64,
}

/// Notification: one event of a followed thread.
pub const THREAD_EVENT: &str = "thread.event";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ThreadEventNotification {
    pub subscription: u64,
    pub event: ThreadEvent,
}

/// Notification: what a running item of a followed thread printed since the last one.
/// Sent a few times a second at most, however often the command prints.
pub const THREAD_OUTPUT: &str = "thread.output";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadOutputNotification {
    pub subscription: u64,
    pub item_id: ItemId,
    pub text: String,
    /// When present, `text` replaces everything sent before, with this many lines
    /// before it let go; otherwise it follows what was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_lines: Option<u64>,
}

method!(
    /// Give a thread a name of the user's choosing instead of its first message.
    ThreadRename, "thread.rename", ThreadRenameParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadRenameParams {
    pub thread_id: ThreadId,
    pub title: String,
}

method!(
    /// Put a thread into a project, move it to another or take it out (`None`).
    ThreadSetProject, "thread.set_project", ThreadSetProjectParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSetProjectParams {
    pub thread_id: ThreadId,
    #[serde(default)]
    pub project: Option<ProjectId>,
}

method!(
    /// Place a thread under another, or take it out to stand on its own (`None`).
    /// Refused when it would make a thread its own ancestor, or leave a thread
    /// running looser than the one it is placed under.
    ThreadSetParent, "thread.set_parent", ThreadSetParentParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadSetParentParams {
    pub thread_id: ThreadId,
    #[serde(default)]
    pub parent: Option<ThreadId>,
}

// ----- projects ---------------------------------------------------------------------

method!(
    /// What every thread spent and how its turns went, hour by hour, oldest first,
    /// archived threads included. Hours with nothing in them are left out.
    UsageHistory, "usage.history", Empty => UsageHistoryResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UsageHistoryResult {
    pub bucket_ms: u64,
    pub buckets: Vec<UsageBucket>,
}

method!(
    /// What every thread used — commands, tools, MCP tools, skills — how often, how
    /// the uses ended and how long they took, hour by hour, oldest first, archived
    /// threads included.
    UsageTools, "usage.tools", Empty => UsageToolsResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UsageToolsResult {
    pub bucket_ms: u64,
    pub buckets: Vec<ToolBucket>,
}

method!(
    /// Every project, oldest first.
    ProjectList, "project.list", Empty => ProjectListResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProjectListResult {
    pub projects: Vec<Project>,
}

/// Notification to connections that watch threads: the projects changed. Carries
/// all of them.
pub const PROJECTS_UPDATED: &str = "projects.updated";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProjectsUpdatedNotification {
    pub subscription: u64,
    pub projects: Vec<Project>,
}

method!(
    /// Make a project. Threads outside any project whose directory is in one of its
    /// folders join it.
    ProjectCreate, "project.create", ProjectCreateParams => ProjectResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProjectCreateParams {
    pub name: String,
    /// Absolute paths of existing directories: repositories or plain folders.
    pub folders: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<ProjectIcon>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<IconColor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProjectResult {
    pub project: Project,
}

method!(
    /// Rename a project, change its folders, icon or color. Threads outside any project whose
    /// directory is in a new folder join it; threads already in it stay.
    ProjectUpdate, "project.update", ProjectUpdateParams => ProjectResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProjectUpdateParams {
    pub id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The whole new list. Absent: unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folders: Option<Vec<String>>,
    /// Absent: unchanged; `null`: no icon any more.
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    #[specta(type = Option<ProjectIcon>)]
    pub icon: Option<Option<ProjectIcon>>,
    /// Absent: unchanged; `null`: no color any more.
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    #[specta(type = Option<IconColor>)]
    pub color: Option<Option<IconColor>>,
}

/// A field that is there, `null` or not, as `Some`; with `#[serde(default)]` an
/// absent one stays `None`. This tells "leave it" from "clear it".
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

method!(
    /// Delete a project. Its threads stay, outside any project; their files are not
    /// touched.
    ProjectDelete, "project.delete", ProjectDeleteParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProjectDeleteParams {
    pub id: ProjectId,
}

// ----- automations ------------------------------------------------------------------

/// An automation and where it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AutomationEntry {
    pub automation: Automation,
    /// When it runs next, in milliseconds since the Unix epoch. Absent while it is
    /// switched off, and for a schedule with no time left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_run_at: Option<u64>,
    /// The latest time it came due, whatever came of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run: Option<AutomationRun>,
}

method!(
    /// Every automation, oldest first.
    AutomationList, "automation.list", Empty => AutomationListResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AutomationListResult {
    pub automations: Vec<AutomationEntry>,
}

/// Notification to connections that watch threads: an automation was made,
/// changed, deleted or ran. Carries all of them.
pub const AUTOMATIONS_UPDATED: &str = "automations.updated";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AutomationsUpdatedNotification {
    pub subscription: u64,
    pub automations: Vec<AutomationEntry>,
}

method!(
    /// Make an automation. The schedule, the provider, the directory, the
    /// environment and the permission mode are checked now, not at its first run.
    AutomationCreate, "automation.create", AutomationSpec => AutomationResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AutomationResult {
    pub automation: AutomationEntry,
}

method!(
    /// Replace what an automation is. A new schedule, or switching it on, counts
    /// from now: runs it would have had before are not made up for.
    AutomationUpdate, "automation.update", AutomationUpdateParams => AutomationResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AutomationUpdateParams {
    pub id: AutomationId,
    pub spec: AutomationSpec,
}

method!(
    /// Switch an automation on or off.
    AutomationSetEnabled, "automation.set_enabled", AutomationSetEnabledParams => AutomationResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AutomationSetEnabledParams {
    pub id: AutomationId,
    pub enabled: bool,
}

method!(
    /// Delete an automation and its history. The threads it started stay.
    AutomationDelete, "automation.delete", AutomationIdParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AutomationIdParams {
    pub id: AutomationId,
}

method!(
    /// Run an automation now, whether it is switched on or not. Its schedule goes
    /// on as before. A run that would overlap the previous one is skipped as a
    /// scheduled one would be; the answer says so.
    AutomationRunNow, "automation.run", AutomationIdParams => AutomationRunResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AutomationRunResult {
    pub run: AutomationRun,
}

method!(
    /// An automation's latest runs, newest first.
    AutomationRuns, "automation.runs", AutomationRunsParams => AutomationRunsResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AutomationRunsParams {
    pub id: AutomationId,
    /// Absent: all that are kept (the latest 100).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AutomationRunsResult {
    pub runs: Vec<AutomationRun>,
}

// ----- comments ---------------------------------------------------------------------

method!(
    /// The comments left on a thread's changes, oldest first.
    CommentList, "comment.list", CommentListParams => CommentListResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommentListParams {
    pub thread_id: ThreadId,
    /// Resolved comments too. Absent: only the open ones.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommentListResult {
    pub comments: Vec<LineComment>,
}

method!(
    /// Leave a comment on a line of a thread's changes, for its agent to act on.
    CommentAdd, "comment.add", CommentAddParams => CommentResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommentAddParams {
    pub thread_id: ThreadId,
    /// The file, as the thread's diff names it.
    pub path: String,
    /// 1-based, counted on `side`.
    pub line: u32,
    #[serde(default)]
    pub side: DiffSide,
    /// The text of the line, to find it by once the code moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommentResult {
    pub comment: LineComment,
}

method!(
    /// Mark comments dealt with, saying what was done; or, with `reopen`, open them
    /// again. Every id must name a comment, or nothing changes.
    CommentResolve, "comment.resolve", CommentResolveParams => CommentListResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommentResolveParams {
    pub comment_ids: Vec<CommentId>,
    /// What was done about them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reopen: bool,
}

method!(
    /// Take a comment back.
    CommentDelete, "comment.delete", CommentDeleteParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommentDeleteParams {
    pub comment_id: CommentId,
}

/// Notification to connections that watch threads: the comments on a thread's
/// changes changed. Carries all of them, resolved ones too.
pub const COMMENTS_UPDATED: &str = "comments.updated";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommentsUpdatedNotification {
    pub subscription: u64,
    pub thread_id: ThreadId,
    pub comments: Vec<LineComment>,
}

// ----- interactions -----------------------------------------------------------------

method!(
    /// Answer an approval or a question a provider is waiting on.
    InteractionResolve, "interaction.resolve", InteractionResolveParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct InteractionResolveParams {
    pub thread_id: ThreadId,
    pub interaction_id: InteractionId,
    pub resolution: InteractionResolution,
}

// ----- secrets ----------------------------------------------------------------------
//
// Values travel only in `secret.set` and `secret.answer` (to the daemon) and in the
// answer to `secret.reveal` (to the caller who named them). Nothing else carries one.

method!(
    /// Every secret, without values, and where the values are kept.
    SecretList, "secret.list", Empty => SecretListResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SecretListResult {
    pub backend: SecretBackend,
    /// By scope (global first, then by project), then by name.
    pub secrets: Vec<SecretInfo>,
}

method!(
    /// Store a secret, or give an existing one a new value.
    SecretSet, "secret.set", SecretSetParams => SecretResult
);

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SecretSetParams {
    pub name: String,
    pub scope: SecretScope,
    pub value: String,
}

/// Leaves the value out, so a request logged by mistake does not carry it.
impl std::fmt::Debug for SecretSetParams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretSetParams")
            .field("name", &self.name)
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SecretResult {
    pub secret: SecretInfo,
}

method!(
    /// Delete a secret: its value and its name.
    SecretDelete, "secret.delete", SecretDeleteParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SecretDeleteParams {
    pub name: String,
    pub scope: SecretScope,
}

method!(
    /// The values of the named secrets, for `qcc secret exec` to put in a command's
    /// environment. A project's secret wins over the global one of its name. Fails,
    /// naming them, if some are not there.
    SecretReveal, "secret.reveal", SecretRevealParams => SecretRevealResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SecretRevealParams {
    pub names: Vec<String>,
    /// Look in this project before the global secrets. Absent: global ones only,
    /// unless `thread_id` is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
    /// Look in this thread's project before the global secrets. Wins over `project`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SecretRevealResult {
    pub secrets: Vec<RevealedSecret>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct RevealedSecret {
    pub name: String,
    pub scope: SecretScope,
    pub value: String,
}

impl std::fmt::Debug for SecretRevealResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.secrets.iter().map(|secret| secret.name.as_str()).collect();
        f.debug_struct("SecretRevealResult").field("names", &names).finish_non_exhaustive()
    }
}

method!(
    /// An agent asks the user for a secret: the thread waits on a request with a
    /// hidden field until the user stores a value or declines, and only then is
    /// this answered. A turn that ends first cancels the request.
    SecretAsk, "secret.ask", SecretAskParams => SecretAskResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SecretAskParams {
    pub thread_id: ThreadId,
    pub name: String,
    /// What the secret is for and where to get it, shown to the user.
    pub prompt: String,
    /// Absent: the thread's project, or global for a thread outside projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<SecretScope>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum SecretAskOutcome {
    Stored,
    Declined,
    /// Nobody answered: the turn ended or the thread stopped first.
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SecretAskResult {
    pub outcome: SecretAskOutcome,
    pub name: String,
    pub scope: SecretScope,
}

method!(
    /// The user's answer to a secret request: the value, stored before the request
    /// is resolved, or no value to decline.
    SecretAnswer, "secret.answer", SecretAnswerParams => Empty
);

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SecretAnswerParams {
    pub thread_id: ThreadId,
    pub interaction_id: InteractionId,
    /// Absent: the user declined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

impl std::fmt::Debug for SecretAnswerParams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretAnswerParams")
            .field("thread_id", &self.thread_id)
            .field("interaction_id", &self.interaction_id)
            .field("declined", &self.value.is_none())
            .finish_non_exhaustive()
    }
}

/// Notification to connections that watch threads: secrets were added, changed or
/// deleted. Carries all of them, without values.
pub const SECRETS_UPDATED: &str = "secrets.updated";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SecretsUpdatedNotification {
    pub subscription: u64,
    pub backend: SecretBackend,
    pub secrets: Vec<SecretInfo>,
}

// ----- MCP sign-in -----------------------------------------------------------------
//
// Tokens never travel: the daemon keeps them and its proxy adds them to what agents
// send. Only `mcp.endpoint` hands out something that grants access: the proxy's own
// token for one caller.

method!(
    /// How signing in stands for each MCP server that signs in with OAuth.
    McpStatus, "mcp.status", Empty => McpStatusResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpStatusResult {
    /// By server name; only servers with `oauth` set.
    pub servers: BTreeMap<String, McpAuthStatus>,
    /// Where the authorization server sends the browser back: the daemon's own
    /// listener on the loopback interface. Absent while it does not listen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirect_uri: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpAuthStatus {
    pub state: McpAuthState,
    /// When the access token runs out, in ms since the epoch. The daemon refreshes
    /// it before then on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    /// Why the last sign-in or refresh failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum McpAuthState {
    /// The daemon holds a token it can use or refresh.
    SignedIn,
    /// Never signed in, or signed out.
    SignedOut,
    /// The token ran out and could not be refreshed: sign in again.
    Expired,
}

method!(
    /// Whether an HTTP MCP server wants OAuth: it answers an unauthenticated
    /// request with 401. Nothing is saved.
    McpProbe, "mcp.probe", McpProbeParams => McpProbeResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpProbeParams {
    pub url: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpProbeResult {
    pub oauth: bool,
}

method!(
    /// Begin signing in to an HTTP MCP server: discover its authorization server,
    /// register a client if needed, and return the page the user opens. A server
    /// without `oauth` gets it. Finish with `mcp.login_finish`.
    McpLogin, "mcp.login", McpLoginParams => McpLoginResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpLoginParams {
    pub name: String,
    /// The user pastes where the browser ended (`mcp.login_finish` with
    /// `response`): the daemon does not listen for the browser.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paste: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpLoginResult {
    pub login_id: String,
    pub authorization_url: String,
    pub redirect_uri: String,
    /// The daemon waits for the browser at `redirect_uri`. False when the user
    /// asked to paste, or when the redirect URI is not on this machine: then only
    /// a pasted response finishes the sign-in.
    pub listening: bool,
}

method!(
    /// Finish a sign-in. With `response` (the URL the browser was sent back to, or
    /// just the code), the daemon takes the code from it; without, it waits for the
    /// browser to come back to its listener. Answers once the tokens are stored.
    McpLoginFinish, "mcp.login_finish", McpLoginFinishParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpLoginFinishParams {
    pub login_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<String>,
}

method!(
    /// Forget the tokens of an MCP server. Sessions lose it until the next sign-in.
    McpLogout, "mcp.logout", McpLogoutParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpLogoutParams {
    pub name: String,
}

method!(
    /// Where to reach an HTTP MCP server through the daemon's proxy, and the header
    /// that lets the caller in: what `qcc mcp connect` bridges stdio to.
    McpEndpoint, "mcp.endpoint", McpEndpointParams => McpEndpointResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpEndpointParams {
    pub name: String,
    /// The thread asking, whose own proxy token is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpEndpointResult {
    pub url: String,
    pub headers: BTreeMap<String, String>,
}

pub const MCP_AUTH_UPDATED: &str = "mcp.auth_updated";

/// Notification to connections that watch threads: signing in to an MCP server
/// changed. Carries every server's state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpAuthUpdatedNotification {
    pub subscription: u64,
    pub servers: BTreeMap<String, McpAuthStatus>,
}

// ----- plugins ----------------------------------------------------------------------

method!(
    /// Every installed plugin, the ones turned off included.
    PluginList, "plugin.list", Empty => PluginListResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PluginListResult {
    pub plugins: Vec<PluginInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PluginInfo {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub version: String,
    /// Shipped with the daemon.
    pub bundled: bool,
    /// A plugin turned off is not running: what it contributed is listed empty.
    pub enabled: bool,
    /// Turned on but could not be started: why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// An example or test plugin, not one for everyday use (`example` in its
    /// manifest). Clients hide what it contributes unless asked to show it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub example: bool,
    /// Permissions in effect: requested by the manifest and granted by the user.
    pub permissions: PluginPermissions,
    pub providers: Vec<ProviderInfo>,
    pub environments: Vec<EnvironmentInfo>,
    pub commands: Vec<CommandInfo>,
    /// Names of the skills it offers to agents.
    pub skills: Vec<String>,
    /// Settings of its own; their values are in `Settings::plugins`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<SettingField>,
    /// It lists changes to review (`review.list`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_source: Option<ReviewSourceInfo>,
}

method!(
    /// Turn a plugin on and start it, at once and for later starts of the daemon.
    PluginEnable, "plugin.enable", PluginEnableParams => PluginResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PluginEnableParams {
    pub id: String,
}

method!(
    /// Turn a plugin off and stop it, at once and for later starts of the daemon.
    /// Its agents, environments, commands, skills and views go away; threads made
    /// with them stay readable but take no messages until it is back. Refused while
    /// one of its agents is working, unless `force`: then the turn is cut short.
    /// Idle sessions of its agents are closed either way.
    PluginDisable, "plugin.disable", PluginDisableParams => PluginResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PluginDisableParams {
    pub id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PluginResult {
    pub plugin: PluginInfo,
}

/// Notification to connections that watch threads: a plugin was turned on or off,
/// so the agents, environments, commands and views on offer changed. Carries every
/// plugin, as `plugin.list` does.
pub const PLUGINS_UPDATED: &str = "plugins.updated";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PluginsUpdatedNotification {
    pub subscription: u64,
    pub plugins: Vec<PluginInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PluginPermissions {
    pub deltas: bool,
    pub kv: bool,
    pub timers: bool,
    pub threads: bool,
    pub skills: bool,
    /// Hears of every turn that ends.
    #[serde(default)]
    pub turn_events: bool,
    /// Leaves and reads comments on lines of threads' changes.
    #[serde(default)]
    pub comments: bool,
    /// Reads files in threads' working directories and its own folder.
    #[serde(default)]
    pub files: bool,
    /// Writes files in its own folder.
    #[serde(default)]
    pub own_files: bool,
    /// Hears of every thread's changes.
    #[serde(default)]
    pub thread_events: bool,
    /// Shows the user notifications.
    #[serde(default)]
    pub notifications: bool,
    /// Adds text to the start of every agent session.
    #[serde(default)]
    pub session_context: bool,
    /// Turns agents' own memory off in their sessions, keeping theirs instead.
    #[serde(default)]
    pub native_memory: bool,
    /// Asks what a folder belongs to: the key of its repository.
    #[serde(default)]
    pub project_keys: bool,
    /// Reads what agents keep in their own memory, through their providers.
    #[serde(default)]
    pub read_native_memory: bool,
    /// Turns speech into text for voice input: hears the user's recordings.
    #[serde(default)]
    pub transcription: bool,
    /// Lists changes to review on code hosts.
    #[serde(default)]
    pub reviews: bool,
    /// Tells qcc which folders the user worked in with its agents.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent_folders: bool,
    /// Executables the plugin may run.
    pub process: Vec<String>,
    /// Folders of the user's home whose files it reads, relative to the home.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub home_files: Vec<String>,
    /// Files in the temporary folder it reads agents' output from as they grow
    /// (`agent-{uid}/*/tasks/*.output`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output_files: Vec<String>,
    /// Names of the user's secrets it reads (`GITLAB_*`: every name with that prefix).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<String>,
    /// Origins it sends HTTP requests to (`https://*`: any host over https).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub http: Vec<String>,
}

// ----- voice input ------------------------------------------------------------------

/// The largest recording `voice.transcribe` takes, in bytes before base64: some
/// minutes of speech at the bitrate a recorder for speech uses.
pub const MAX_VOICE_AUDIO_BYTES: usize = 8 * 1024 * 1024;

method!(
    /// The ways to turn speech into text there are, the one in use, and whether it can
    /// be used now: asks every plugin with the `transcription` permission, each time,
    /// since what they depend on (an agent's sign-in) changes without qcc knowing.
    /// `voice.updated` says that asking again is worth it.
    VoiceStatus, "voice.status", Empty => VoiceStatusResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct VoiceStatusResult {
    /// In the order of the plugins' ids, each plugin's in its own order.
    pub recognizers: Vec<VoiceRecognizer>,
    /// The one recordings go to: the one the user chose, there or not, ready or not;
    /// until they choose, the first one ready.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<VoiceChoice>,
    /// Why voice input cannot be used now, in a sentence for the user. Absent: it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// A recognizer by its plugin and its id there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct VoiceChoice {
    pub plugin: String,
    pub recognizer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct VoiceRecognizer {
    pub plugin: String,
    /// Unique within the plugin.
    pub id: String,
    pub name: String,
    /// What it understands or where recordings go, in a few words.
    pub description: String,
    /// Recordings stay on this computer.
    pub local: bool,
    /// It takes the sound while the user speaks (`voice.open`) and shows text
    /// meanwhile; otherwise only whole recordings (`voice.transcribe`).
    pub live: bool,
    /// What it takes on the disk, in bytes, when it has to be installed to be used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    pub state: VoiceRecognizerState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VoiceRecognizerState {
    Ready,
    /// `reason` tells the user what to do about it.
    Unavailable {
        reason: String,
    },
    NotInstalled {
        /// Bytes an earlier try left.
        done: u64,
        /// Why it ended, unless the user stopped it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Installing {
        done: u64,
    },
}

method!(
    /// Use a recognizer from now on. Refused unless it is ready.
    VoiceChoose, "voice.choose", VoiceChoice => Empty
);
method!(
    /// Get what a recognizer needs onto the computer; `voice.status` says how far it
    /// is. Once it is there it is the one in use.
    VoiceInstall, "voice.install", VoiceChoice => Empty
);
method!(
    /// Stop getting it. What arrived is kept, and the next `voice.install` goes on.
    VoiceStopInstall, "voice.stop_install", VoiceChoice => Empty
);
method!(
    /// Delete it from the computer. One in use stays the choice, not ready: recordings
    /// never go elsewhere by themselves.
    VoiceUninstall, "voice.uninstall", VoiceChoice => Empty
);

/// Sent to watchers: some recognizer's state or the choice changed.
pub const VOICE_UPDATED: &str = "voice.updated";

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct VoiceUpdatedNotification {
    pub subscription: u64,
}

method!(
    /// Turn a recording into text with the recognizer in use, one that is not `live`.
    /// The recording is not kept; where the plugin sends it is its business (its
    /// description says).
    VoiceTranscribe, "voice.transcribe", VoiceTranscribeParams => VoiceTranscribeResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct VoiceTranscribeParams {
    /// The recording, base64-encoded; at most [`MAX_VOICE_AUDIO_BYTES`] decoded.
    pub audio: String,
    /// Its media type as the recorder gave it: `audio/webm;codecs=opus`, `audio/mp4`.
    pub mime: String,
    /// Words the speaker is likely to use (names, terms), to help the recognizer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct VoiceTranscribeResult {
    /// Empty when nothing was said.
    pub text: String,
}

method!(
    /// Start a recording with the recognizer in use, a `live` one: its sound follows
    /// with `voice.audio`, and what is recognized comes back as `voice.live` on the
    /// same connection and no other. Dropped when the connection ends.
    VoiceOpen, "voice.open", Empty => VoiceOpenResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct VoiceOpenResult {
    pub recording: u64,
}

method!(
    /// The next sound of a recording. Sent for a recording that is over, it is ignored.
    VoiceAudio, "voice.audio", VoiceAudioParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct VoiceAudioParams {
    pub recording: u64,
    /// 16 kHz, one channel, 16-bit signed little-endian samples, base64-encoded.
    pub pcm: String,
}

method!(
    /// The recording is over: the text of all of it, recognized once more in one piece.
    VoiceFinish, "voice.finish", VoiceRecordingParams => VoiceTranscribeResult
);
method!(
    /// Drop a recording, before `voice.finish` or while it is being answered.
    VoiceCancel, "voice.cancel", VoiceRecordingParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct VoiceRecordingParams {
    pub recording: u64,
}

/// What is recognized of a recording that goes on, for the connection it came on.
pub const VOICE_LIVE: &str = "voice.live";

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct VoiceLiveNotification {
    pub recording: u64,
    /// Will not change until the recording is over.
    pub committed: String,
    /// What follows it so far: may change with the next words.
    pub draft: String,
    pub stage: VoiceLiveStage,
}

/// How the recognizer of a recording that goes on is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VoiceLiveStage {
    Starting,
    Hearing,
    /// It broke off and is started once more, with all it had heard.
    Restarting,
    /// No more text comes before the recording is over, which goes on.
    Stopped {
        reason: String,
    },
}

// ----- skills -----------------------------------------------------------------------

method!(
    /// The skills plugins offer, and which of them the user turned off.
    SkillList, "skill.list", Empty => SkillListResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SkillListResult {
    /// By name.
    pub skills: Vec<SkillStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SkillStatus {
    pub name: String,
    pub description: String,
    pub plugin: String,
    /// Given only to threads that ask for it, not to every session.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_request: bool,
    /// Turned off in the settings: no session gets it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    /// Where agents read it.
    pub path: String,
}

method!(
    /// A skill's text and the files of its folder: a plugin's skill by `name`, or an
    /// agent's own by the `path` `provider.skills` gave for it. Nothing else is read:
    /// a path no agent reported is refused, and `file` stays inside the skill's folder.
    SkillRead, "skill.read", SkillReadParams => SkillReadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SkillReadParams {
    /// A skill a plugin offers (`skill.list`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// An agent's own skill, by the path its provider reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// A file of the skill's folder, relative to it and `/`-separated; the skill's
    /// own file when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SkillReadResult {
    /// The skill's own file (`SKILL.md`), absolute.
    pub path: String,
    /// The file asked for; its `path` is relative to the skill's folder.
    pub file: ThreadReadFileResult,
    /// The files of the skill's folder, relative to it, by path. A skill kept as a
    /// single file has only that one.
    pub files: Vec<SkillFile>,
    /// There were more files than are listed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SkillFile {
    /// Relative to the skill's folder, `/`-separated.
    pub path: String,
    pub size: u64,
}

// ----- providers --------------------------------------------------------------------

method!(
    /// The models a provider's agent offers. The first call asks the agent (which can
    /// take a few seconds); the answer is kept until `refresh` asks again.
    ProviderModels, "provider.models", ProviderModelsParams => ProviderModelsResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderModelsParams {
    pub provider: ProviderId,
    #[serde(default)]
    pub refresh: bool,
}

method!(
    /// The skills a provider's agent finds by itself (its own folders, its
    /// plugins, and with `thread` the project it works in), as the agent reports
    /// them. Shown, not switched. The first call asks the agent; the answer is kept,
    /// for each working directory, until `refresh` asks again.
    ProviderSkills, "provider.skills", ProviderSkillsParams => ProviderSkillsResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderSkillsParams {
    pub provider: ProviderId,
    #[serde(default)]
    pub refresh: bool,
    /// Ask about this thread's working directory, so the project's own skills
    /// (such as `.claude/skills` there) are among the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<ThreadId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderSkillsResult {
    /// In the provider's order: the user's own first, then the rest of where the agent
    /// has skills from, the built-in last; by name within each. Empty when the agent
    /// cannot tell.
    pub skills: Vec<AgentSkill>,
}

method!(
    /// The slash commands a provider's agent runs when a message sent through qcc
    /// starts with `/name`: its built-in ones that work there and the user's and
    /// the project's (with `thread`, those of the thread's working directory).
    /// Empty for an agent whose provider cannot tell. The first call asks the agent;
    /// the answer is kept, for each working directory, until `refresh` asks again.
    /// For a thread whose live session told its commands, those, as it last told.
    ProviderCommands, "provider.commands", ProviderCommandsParams => ProviderCommandsResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderCommandsParams {
    pub provider: ProviderId,
    #[serde(default)]
    pub refresh: bool,
    /// Ask about this thread's working directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<ThreadId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderCommandsResult {
    /// By name.
    pub commands: Vec<AgentCommand>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderModelsResult {
    /// In the agent's order. Empty when the agent cannot tell.
    pub models: Vec<ModelInfo>,
}

method!(
    /// What the providers' accounts have spent of their subscriptions' usage limits,
    /// as last reported: by an agent during a session, or when asked. `refresh` asks
    /// the providers that report limits now (it runs their agents, without a
    /// prompt) and answers once they did.
    ProviderRateLimits, "provider.limits", ProviderLimitsParams => ProviderLimitsResult
);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderLimitsParams {
    /// Only this provider. Absent: every provider that reports limits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ProviderId>,
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderLimitsResult {
    /// By provider id; a provider whose limits were never reported is not listed.
    pub limits: Vec<ProviderLimits>,
    /// Providers a refresh could not read, with why. What they reported before
    /// stays in `limits`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<ProviderLimitsError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderLimitsError {
    pub provider: ProviderId,
    pub message: String,
}

/// Notification to connections that watch threads: a provider reported its
/// account's usage limits. Carries what is known of that provider now.
pub const LIMITS_UPDATED: &str = "limits.updated";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct LimitsUpdatedNotification {
    pub subscription: u64,
    pub limits: ProviderLimits,
}

/// Notification to connections that watch threads: a plugin asks to tell the user
/// something. A desktop app shows it the way its system shows notifications; it is
/// not kept for clients that connect later. Paired devices that subscribed
/// ([`PushSubscribe`]) are sent the same by Web Push, connected or not.
pub const NOTIFICATION_SHOW: &str = "notification.show";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct NotificationShowNotification {
    pub subscription: u64,
    pub plugin: String,
    /// One line: what it is about.
    pub title: String,
    /// A sentence or two, plain text.
    pub body: String,
    /// The thread it is about, which a click on it opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    /// Not worth showing while the user looks at `thread_id` in a focused window.
    #[serde(default)]
    pub quiet_when_shown: bool,
}

// ----- agents -----------------------------------------------------------------------

/// The program an agent runs, as it is found now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AgentProgramStatus {
    pub name: String,
    /// The file that runs. Absent: the agent is not installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Why there is none, or why the configured one cannot run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// A shell command that installs it, as the provider gives it.
    pub install: String,
    /// Where installing it is described.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AgentStatus {
    pub provider: ProviderId,
    pub name: String,
    /// The agent of an example plugin, which the app shows only on request.
    pub example: bool,
    /// Absent for an agent that runs no program: it is always installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<AgentProgramStatus>,
    pub installed: bool,
    /// What the user chose; absent when they chose nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<bool>,
    /// Offered for new threads: `choice`, or else `installed`.
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AgentListResult {
    /// Every agent of the running plugins.
    pub agents: Vec<AgentStatus>,
    /// The agent a new thread gets when none is named: the one the settings name, if
    /// it is enabled and installed, or else the first that is both and not an
    /// example. Absent when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_provider: Option<ProviderId>,
}

// Looks for the programs anew each time, so an agent installed a moment ago is found.
method!(AgentList, "agent.list", Empty => AgentListResult);

/// Sent to watchers when the answer of `agent.list` changes: settings, plugins, or a
/// program that some client's `agent.list` found or missed.
pub const AGENTS_UPDATED: &str = "agents.updated";

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct AgentsUpdatedNotification {
    pub subscription: u64,
    pub result: AgentListResult,
}

// ----- first run --------------------------------------------------------------------

/// A folder the user worked in with some agent, offered as a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct FoundFolder {
    /// Canonical. A linked git worktree is its repository's main checkout.
    pub path: String,
    /// What an agent calls it, or the folder's own name.
    pub name: String,
    /// The agents it was used in.
    pub providers: Vec<ProviderId>,
    /// When it was last used, in milliseconds since the Unix epoch. Absent: no
    /// agent says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used: Option<u64>,
    /// How many sessions ran in it, as far as the agents count them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sessions: Option<u32>,
    /// Used within the last 30 days.
    pub recent: bool,
    /// The project it already belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
}

/// An agent whose folders could not be listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DiscoverError {
    pub provider: ProviderId,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProjectDiscoverResult {
    /// The latest used first.
    pub folders: Vec<FoundFolder>,
    pub errors: Vec<DiscoverError>,
}

// Asks every installed agent; only reads their files.
method!(ProjectDiscover, "project.discover", Empty => ProjectDiscoverResult);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProjectImportFolder {
    pub path: String,
    /// Absent: the folder's own name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProjectImportParams {
    pub folders: Vec<ProjectImportFolder>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProjectImportResult {
    /// The projects made. A folder that already belongs to one makes none.
    pub projects: Vec<Project>,
}

// A project for each folder.
method!(ProjectImport, "project.import", ProjectImportParams => ProjectImportResult);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SetupStatus {
    /// The first-run setup was finished or skipped.
    pub completed: bool,
    /// Worth showing: not completed, and there is neither a thread nor a project.
    pub pending: bool,
}

method!(SetupGet, "setup.status", Empty => SetupStatus);

method!(SetupComplete, "setup.complete", Empty => SetupStatus);

// ----- settings ---------------------------------------------------------------------

/// What the user set for the daemon. Kept in `<data>/settings.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Settings {
    /// The agent a new thread gets when none is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_provider: Option<ProviderId>,
    /// Where the programs plugins run live, by the name a plugin runs them by
    /// (`claude` → `/opt/claude/bin/claude`). A name not here is looked up on the
    /// daemon's `PATH`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub programs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub providers: BTreeMap<ProviderId, ProviderSettings>,
    /// MCP servers every agent session gets on top of those the agent's own
    /// configuration names, by server name. A change reaches running sessions the
    /// way `thread.set_mcp` does.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mcp_servers: BTreeMap<String, McpServerSettings>,
    /// What the user set for skills plugins offer, by skill name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skills: BTreeMap<String, SkillSettings>,
    /// The values of plugins' own settings (`PluginInfo::settings`): by plugin id,
    /// then by setting id. A setting not here has its default.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugins: BTreeMap<String, BTreeMap<String, String>>,
    /// Plugins turned off, by id, sorted. Changed only by `plugin.enable` and
    /// `plugin.disable`, which start and stop them: `settings.set` keeps it as it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_plugins: Vec<String>,
    /// The first-run setup was finished or skipped. Changed only by
    /// `setup.complete`: `settings.set` keeps it as it is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub setup_completed: bool,
    /// A thread whose turn a usage limit cut off goes on by itself once the limit
    /// starts over, unless it is set otherwise (`thread.set_auto_resume`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resume_after_limit: bool,
    /// Whether a thread an agent started tells that agent's thread when it finishes
    /// the work it was given, unless it is set otherwise when started. Absent: it
    /// does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_children: Option<bool>,
    #[serde(default, skip_serializing_if = "ReviewSettings::is_unset")]
    pub reviews: ReviewSettings,
    /// What turns the user's speech into text. Changed only by `voice.choose` and
    /// `voice.install`: `settings.set` keeps it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<VoiceChoice>,
}

impl Settings {
    pub fn reports_children(&self) -> bool {
        self.report_children.unwrap_or(true)
    }
}

/// How agents work on the changes of others the user reviews.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSettings {
    /// The agent each new review starts with, for its pre-review and the questions about the
    /// change. Clients read it where they offer to start one; `review.start` names the agent
    /// itself, and a review started already keeps its own. Absent: the client's last choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<ReviewAgent>,
    /// The mode of a review's thread and of each question asked from now on, in any
    /// review. An agent without it gets the nearest stricter one it has. Absent:
    /// `auto`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// What a pre-review is asked to do, by any agent. qcc adds the change and the form of
    /// the answer to it. Absent: `SettingsResult::prereview_prompt`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Whether a review is made from the folder of a qcc project that has the repository.
    /// Otherwise it is made from a clone of qcc's own all the same. Absent: it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_projects: Option<bool>,
    /// The folder new clones are made in, an absolute path. Those made before stay where
    /// they are and in use. Absent: `SettingsResult::review_clones_dir`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clones_dir: Option<String>,
    /// When the directory of a review is deleted, which archives the review. Absent: some
    /// time after its change is merged or closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_worktrees: Option<WorktreeCleanup>,
    /// The days without a review after which a clone is deleted; 0: never. Absent:
    /// [`Self::CLONE_DAYS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_clones_after: Option<u32>,
}

/// An agent as it is chosen for reviews.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewAgent {
    pub provider: ProviderId,
    /// Absent: what a new thread of the agent gets when none is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Absent: what a new thread of the agent gets when none is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum WorktreeCleanup {
    /// Once its change is merged or closed.
    #[default]
    Ended,
    Never,
}

impl ReviewSettings {
    pub const CLONE_DAYS: u32 = 30;

    pub fn uses_projects(&self) -> bool {
        self.use_projects.unwrap_or(true)
    }

    /// The days an unused clone stays; none: for good.
    pub fn clone_days(&self) -> Option<u32> {
        Some(self.delete_clones_after.unwrap_or(Self::CLONE_DAYS)).filter(|days| *days > 0)
    }

    pub fn deletes_worktrees(&self) -> bool {
        self.delete_worktrees.unwrap_or_default() == WorktreeCleanup::Ended
    }

    pub const DEFAULT_PROMPT: &'static str = "\
        Review this change as a whole and check it in the code. Point out what is dangerous, \
        wrong or badly designed, and gaps in tests and security. Skip style and trifles. Use \
        your skills where they fit. Asked for a comment to the author, write one to three \
        sentences: first what will break, then what you suggest, in the language the merge \
        request is discussed in.";

    /// A prompt of nothing but blanks is none.
    pub fn prompt(&self) -> &str {
        let own = self.prompt.as_deref().map(str::trim);
        own.filter(|prompt| !prompt.is_empty()).unwrap_or(Self::DEFAULT_PROMPT)
    }

    pub fn mode(&self) -> PermissionMode {
        self.permission_mode.unwrap_or(PermissionMode::Auto)
    }

    /// A prompt that says no more than the default is not kept: the user gets a better
    /// default as it comes. Neither is another choice that is the default.
    pub fn settle(&mut self) {
        if self.prompt() == Self::DEFAULT_PROMPT {
            self.prompt = None;
        }
        self.agent = self.agent.take().filter(|agent| !agent.provider.as_str().is_empty());
        if let Some(agent) = &mut self.agent {
            for name in [&mut agent.model, &mut agent.effort] {
                *name = name.take().map(|name| name.trim().to_owned()).filter(|n| !n.is_empty());
            }
        }
        self.use_projects = self.use_projects.filter(|use_projects| !use_projects);
        self.clones_dir = self.clones_dir.take().map(|dir| dir.trim().to_owned());
        self.clones_dir = self.clones_dir.take().filter(|dir| !dir.is_empty());
        self.delete_worktrees =
            self.delete_worktrees.filter(|when| *when != WorktreeCleanup::default());
        self.delete_clones_after =
            self.delete_clones_after.filter(|days| *days != Self::CLONE_DAYS);
    }

    fn is_unset(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SkillSettings {
    /// No session gets it, whatever a thread asks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpServerSettings {
    pub transport: McpTransport,
    /// The daemon signs in to this HTTP server with OAuth and agents reach it through
    /// the daemon's proxy, which adds the token. Absent: agents reach it directly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<McpOAuth>,
    /// Kept in the settings but given to no session.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
}

/// How the daemon signs in to an MCP server that wants OAuth. Every field may be
/// left out: the client is then registered dynamically and asks for the scopes the
/// server names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct McpOAuth {
    /// A client registered by hand with the server's authorization server, for one
    /// that does not register clients dynamically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// The name of a global qcc secret that holds the client's secret, for a
    /// confidential client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// The scopes to ask for, separated by spaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scopes: Option<String>,
    /// Where the authorization server sends the browser back, for a client
    /// registered by hand whose redirect URI the provider fixed. A loopback one
    /// (`http://localhost:3000/callback`) gets a listener of its own while a sign-in
    /// waits; any other is finished by pasting where the browser ended. Absent: the
    /// daemon's own address (`McpStatusResult::redirect_uri`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirect_uri: Option<String>,
    /// How the client proves itself at the token endpoint. Absent: the way its
    /// registration named, else `client_secret_basic` for a client with a secret
    /// (`client_secret_post` if the server only takes that) and `none` without one;
    /// a server that refuses one secret way is asked once the other way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_auth_method: Option<McpTokenAuthMethod>,
}

/// A client authentication method at the token endpoint (RFC 7591, section 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum McpTokenAuthMethod {
    /// The id and secret in an HTTP Basic `Authorization` header.
    ClientSecretBasic,
    /// The id and secret as `client_id` and `client_secret` in the form.
    ClientSecretPost,
    /// Only `client_id` in the form: a public client.
    None,
}

impl McpTokenAuthMethod {
    pub const ALL: [Self; 3] = [Self::ClientSecretBasic, Self::ClientSecretPost, Self::None];

    /// The name RFC 7591 and servers' metadata use.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClientSecretBasic => "client_secret_basic",
            Self::ClientSecretPost => "client_secret_post",
            Self::None => "none",
        }
    }
}

impl std::fmt::Display for McpTokenAuthMethod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for McpTokenAuthMethod {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL.into_iter().find(|method| method.as_str() == name).ok_or_else(|| {
            format!("{name:?} is not client_secret_basic, client_secret_post or none")
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProviderSettings {
    /// The model a new thread gets when none is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The effort a new thread gets when none is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The permission mode a new thread gets when none is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// Variables every session of this agent sees (an API key, a config path).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Whether the agent is offered for new threads. Absent: the user chose nothing,
    /// and it is offered exactly when its program is found (`agent.list`). Threads
    /// it already has go on either way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// A program some plugin may run, and which file that is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ProgramStatus {
    pub name: String,
    /// The plugins whose `process` permission names it.
    pub plugins: Vec<String>,
    /// The file that runs. Absent when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Why there is none, or why the configured one cannot run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SettingsResult {
    pub settings: Settings,
    /// Every program plugins may run, by name.
    pub programs: Vec<ProgramStatus>,
    /// What a pre-review is asked to do unless `ReviewSettings::prompt` says otherwise.
    pub prereview_prompt: String,
    /// Where repositories are cloned for reviews unless `ReviewSettings::clones_dir` says
    /// otherwise.
    pub review_clones_dir: String,
}

/// What a paired device is given in place of each value of `Settings::providers`'
/// `env` and of an MCP server's `env` and `headers`: this prefix and where the value
/// is kept. Sent back by `settings.set`, it stands for the stored value.
pub const HIDDEN_VALUE_PREFIX: &str = "qcc:hidden:";

method!(
    /// The settings. A paired device gets no values of variables and headers, see
    /// [`HIDDEN_VALUE_PREFIX`].
    SettingsGet, "settings.get", Empty => SettingsResult
);

method!(
    /// Replace the settings. They apply at once: to programs started from now on and
    /// to threads spawned from now on.
    SettingsSet, "settings.set", SettingsSetParams => SettingsResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SettingsSetParams {
    pub settings: Settings,
}

/// Sent to watchers whenever the daemon saves its settings, whoever changed them, so
/// open windows follow the CLI and each other.
pub const SETTINGS_UPDATED: &str = "settings.updated";

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct SettingsUpdatedNotification {
    pub subscription: u64,
    pub result: SettingsResult,
}

// ----- desktop settings -------------------------------------------------------------

method!(
    /// What the user chose for the desktop app as one device sees it: the settings
    /// shared by every device with that device's own screen settings
    /// ([`DesktopSettings::screen`]), and the app's blocks as it last published them.
    DesktopGet, "desktop.get", DesktopGetParams => DesktopResult
);

method!(
    /// Replace what the user chose for the desktop app, as one device sees it. A
    /// change of shared settings reaches every connection that watches threads
    /// (`desktop.updated`), a change of screen settings only those of the device, so
    /// open windows follow at once.
    DesktopSet, "desktop.set", DesktopSetParams => DesktopResult
);

/// The desktop app on this computer, which connects over the unix socket, as a
/// device. Paired remote devices go by their ids from `remote.pair`.
pub const DESKTOP_DEVICE: &str = "desktop";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DesktopGetParams {
    /// [`DESKTOP_DEVICE`], a paired device's id, or a name only one device has.
    /// Absent: the device of the connection asking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

/// The device whose screen settings a result holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DesktopDevice {
    /// [`DESKTOP_DEVICE`] or a paired device's id.
    pub id: String,
    pub name: String,
}

method!(
    /// The app tells the daemon which blocks it has, for clients that change the
    /// layout without it (the CLI). Kept until the next one.
    DesktopPublish, "desktop.publish", DesktopPublishParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DesktopResult {
    pub settings: DesktopSettings,
    pub device: DesktopDevice,
    /// Absent until an app has published one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<DesktopCatalog>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DesktopSetParams {
    pub settings: DesktopSettings,
    /// As in [`DesktopGetParams`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DesktopPublishParams {
    pub catalog: DesktopCatalog,
}

/// Notification to connections that watch threads: the desktop settings as their
/// device sees them changed.
pub const DESKTOP_UPDATED: &str = "desktop.updated";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DesktopUpdatedNotification {
    pub subscription: u64,
    pub settings: DesktopSettings,
}

// ----- plugin commands --------------------------------------------------------------

method!(
    /// The commands plugins contribute.
    CommandList, "command.list", Empty => CommandListResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommandListResult {
    pub commands: Vec<CommandContribution>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommandContribution {
    pub plugin: String,
    #[serde(flatten)]
    pub command: CommandInfo,
}

method!(
    /// Run a plugin's command.
    CommandRun, "command.run", CommandRunParams => CommandRunResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommandRunParams {
    pub plugin: String,
    pub command: String,
    /// Required by a command that acts on a thread. For any other command, the
    /// thread it is run from (`QCC_THREAD_ID`), which the plugin is told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    #[serde(default)]
    pub args: BTreeMap<String, String>,
    /// The caller's working directory, an absolute path, which the plugin is told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommandRunResult {
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    /// What the command found, for programs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

// ----- plugin UI --------------------------------------------------------------------

method!(
    /// The views and item renderers plugins contribute to the app.
    UiContributions, "ui.contributions", Empty => UiContributionsResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UiContributionsResult {
    pub views: Vec<UiViewContribution>,
    pub items: Vec<UiItemContribution>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UiViewContribution {
    pub plugin: String,
    #[serde(flatten)]
    pub view: UiViewInfo,
    /// The providers the same plugin contributes: what `ownThreads` means.
    pub providers: Vec<ProviderId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UiItemContribution {
    pub plugin: String,
    /// The extension item kind the plugin draws; always `<plugin>/<name>`.
    pub kind: String,
}

/// A tree of UI nodes. Each node is an object with a `type`; the app draws the
/// types it knows and skips the rest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct UiTreeResult {
    pub tree: Value,
}

/// Notification to connections that watch threads: a plugin's view shows something
/// else now and is worth asking for again (`ui.render`). For one thread's copy of
/// a thread view, or every copy when `thread_id` is absent.
pub const UI_CHANGED: &str = "ui.changed";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UiChangedNotification {
    pub subscription: u64,
    pub plugin: String,
    pub view: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

method!(
    /// Ask a plugin to draw one of its views.
    UiRender, "ui.render", UiRenderParams => UiTreeResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UiRenderParams {
    pub plugin: String,
    pub view: String,
    /// The thread a thread tab is shown for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

method!(
    /// Tell a plugin the user activated a node of its view. The answer replaces
    /// the view.
    UiAction, "ui.action", UiActionParams => UiTreeResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UiActionParams {
    pub plugin: String,
    pub view: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    pub action: String,
    /// What the node carried: a button's value, the text of an input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

method!(
    /// Ask a plugin to draw a timeline item of one of its extension kinds.
    UiRenderItem, "ui.render_item", UiRenderItemParams => UiTreeResult
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct UiRenderItemParams {
    pub plugin: String,
    pub kind: String,
    #[serde(default)]
    pub payload: Value,
}

method!(
    /// Read one file of a plugin's web bundle.
    UiAsset, "ui.asset", UiAssetParams => UiAssetResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UiAssetParams {
    pub plugin: String,
    /// Relative to the bundle: `index.html`, `assets/app.js`.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UiAssetResult {
    /// Base64-encoded.
    pub data: String,
    pub content_type: String,
}

// ----- remote access ----------------------------------------------------------------

method!(
    /// Whether the network gateway is on, where it listens and which devices may use it.
    RemoteStatus, "remote.status", Empty => RemoteStatusResult
);

method!(
    /// Turn the network gateway on, remembered across restarts. The browser app and a
    /// WebSocket to the daemon's API are then served on `listen`.
    RemoteEnable, "remote.enable", RemoteEnableParams => RemoteStatusResult
);

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
pub struct RemoteEnableParams {
    /// `ip:port`. Absent: the address set before, else this computer's address in the
    /// local network on the default port. A wildcard address (`0.0.0.0`) is taken only
    /// when given here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen: Option<String>,
    /// Names besides IP addresses the app is opened by (`pc.lan`, `pc.local`); they
    /// replace the ones set before. Absent: the ones set before stay. A listed name is
    /// accepted with any port, as a reverse proxy in front of the gateway sends it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosts: Option<Vec<String>>,
    /// IP addresses of reverse proxies whose `X-Forwarded-For` names the device's
    /// address; they replace the ones set before. Absent: the ones set before stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted_proxies: Option<Vec<String>>,
    /// The address clients open the app by, such as a reverse proxy's
    /// `https://qcc.home.example`: an `http` or `https` URL without a path. Pairing
    /// links lead there, and its host name is allowed as if listed in `hosts`. An empty
    /// string forgets it. Absent: the one set before stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_url: Option<String>,
}

method!(
    /// Turn the network gateway off and close its connections. Paired devices stay.
    RemoteDisable, "remote.disable", Empty => RemoteStatusResult
);

method!(
    /// Make a token for a new device. Its value is returned only here: the daemon keeps
    /// a hash of it.
    RemotePair, "remote.pair", RemotePairParams => RemotePairResult
);

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
pub struct RemotePairParams {
    /// What the user calls the device. Absent: a name of the daemon's choosing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The address the link leads to this once, as `public_url` of `remote.enable`.
    /// Absent: the public address set, else the gateway's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct RemotePairResult {
    pub device: RemoteDevice,
    pub token: String,
    /// The link that pairs a browser: the app's address with the token in its fragment.
    /// Absent while the gateway is off, unless the request named the address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

impl std::fmt::Debug for RemotePairResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemotePairResult").field("device", &self.device).finish_non_exhaustive()
    }
}

method!(
    /// Revoke a device's token and close its connections.
    RemoteRevoke, "remote.revoke", RemoteRevokeParams => RemoteStatusResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct RemoteRevokeParams {
    /// The device's id, or its name when no id matches.
    pub device: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct RemoteStatusResult {
    pub enabled: bool,
    /// The address set for the gateway, as given. Absent: this computer's address in
    /// the local network, found when the gateway starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen: Option<String>,
    /// Names besides IP addresses the app may be opened by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    /// Reverse proxies whose `X-Forwarded-For` is believed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trusted_proxies: Vec<String>,
    /// The address set for clients to open the app by, normalized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_url: Option<String>,
    /// Where it actually listens, while it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The app's address for a browser, while the gateway listens: the public address
    /// if one is set, else the gateway's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Why it is on but does not listen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The folder the browser app is served from. Absent: none was found, and only the
    /// API is served.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_dir: Option<String>,
    /// Oldest first.
    pub devices: Vec<RemoteDevice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct RemoteDevice {
    pub id: String,
    pub name: String,
    /// Milliseconds since the Unix epoch.
    pub created_at: u64,
    /// When it last connected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_at: Option<u64>,
    /// The address it last connected from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_address: Option<String>,
}

// ----- push notifications ------------------------------------------------------------

method!(
    /// What a paired device's browser needs to receive notifications by Web Push while the
    /// app is closed, and what the daemon has of it. Only on a paired device's connection,
    /// as are the other `push` methods: a subscription belongs to the device.
    PushStatus, "push.status", Empty => PushStatusResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PushStatusResult {
    /// The daemon's VAPID public key, what a browser subscribes with: an uncompressed
    /// P-256 point in unpadded base64url. A subscription made with another key is of no use.
    pub public_key: String,
    /// Where the device's notifications go. Absent: it has no subscription, or its push
    /// service said that the one it had is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
}

method!(
    /// Send the device's notifications to this subscription, in place of any it had. It
    /// ends with `push.unsubscribe`, when the device is revoked, or when the push service
    /// says that it is gone.
    PushSubscribe, "push.subscribe", PushSubscribeParams => PushStatusResult
);

/// A browser's `PushSubscription`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PushSubscribeParams {
    /// An `https` address of the browser's push service. Whoever knows it may try to push.
    pub endpoint: String,
    /// The browser's public key, unpadded base64url.
    pub p256dh: String,
    /// The secret it shares with the sender, unpadded base64url.
    pub auth: String,
}

impl std::fmt::Debug for PushSubscribeParams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PushSubscribeParams").finish_non_exhaustive()
    }
}

method!(
    /// Send the device no more notifications.
    PushUnsubscribe, "push.unsubscribe", Empty => PushStatusResult
);

method!(
    /// Which thread the user has before them in this connection's window, told whenever it
    /// changes. No push goes out about it when the notification is `quiet_when_shown`. It
    /// is forgotten with the connection.
    AttentionSet, "attention.set", AttentionSetParams => Empty
);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AttentionSetParams {
    /// Absent: none, or the user is not at the window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_project_update_tells_an_absent_icon_from_a_cleared_one() {
        let read =
            |value: Value| serde_json::from_value::<ProjectUpdateParams>(value).unwrap().icon;
        assert_eq!(read(json!({"id": "p"})), None);
        assert_eq!(read(json!({"id": "p", "icon": null})), Some(None));
        assert_eq!(
            read(json!({"id": "p", "icon": {"kind": "emoji", "emoji": "🚀"}})),
            Some(Some(ProjectIcon::Emoji { emoji: "🚀".into() }))
        );

        let write = |icon| {
            let params = ProjectUpdateParams {
                id: ProjectId::new("p"),
                name: None,
                folders: None,
                icon,
                color: None,
            };
            serde_json::to_value(params).unwrap()
        };
        assert_eq!(write(None), json!({"id": "p"}));
        assert_eq!(write(Some(None)), json!({"id": "p", "icon": null}));
    }

    #[test]
    fn a_project_update_tells_an_absent_color_from_a_cleared_one() {
        let read =
            |value: Value| serde_json::from_value::<ProjectUpdateParams>(value).unwrap().color;
        assert_eq!(read(json!({"id": "p"})), None);
        assert_eq!(read(json!({"id": "p", "color": null})), Some(None));
        assert_eq!(read(json!({"id": "p", "color": "teal"})), Some(Some(IconColor::Teal)));

        let write = |color| {
            let params = ProjectUpdateParams {
                id: ProjectId::new("p"),
                name: None,
                folders: None,
                icon: None,
                color,
            };
            serde_json::to_value(params).unwrap()
        };
        assert_eq!(write(None), json!({"id": "p"}));
        assert_eq!(write(Some(None)), json!({"id": "p", "color": null}));
    }
}
