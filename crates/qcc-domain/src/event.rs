//! The canonical timeline. Append-only, strictly ordered per thread by `seq`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::attachment::Attachment;
use crate::ids::{InteractionId, ItemId, ProjectId, ProviderId, ThreadId, TurnId};
use crate::interaction::{InteractionRequest, InteractionResolution};
use crate::item::{Item, ItemTask};
use crate::prereview::{Finding, PrereviewReport, PrereviewRun, Severity};
use crate::provider::{McpServerStatus, PermissionMode};
use crate::review::{ReviewEnded, ThreadQuestion, ThreadReview};
use crate::review_comment::ReviewComment;
use crate::review_submission::ReviewSubmission;
use crate::thread::{Thread, ThreadStatus, TurnStatus};
use crate::usage::UsageSnapshot;
use crate::wait::{AgentWait, StoppedTask};

/// A message for the agent: what the user wrote, and what qcc tells the agent
/// along with it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserInput {
    pub text: String,
    /// Short facts the agent should know when it reads the message, written by qcc,
    /// not the user: what the user is looking at, a skill offered since the session
    /// started. The bridge hands them over the way its agent takes them.
    pub notes: Vec<String>,
    /// Files the user attached, already copied where qcc keeps them.
    pub attachments: Vec<Attachment>,
    /// Set when qcc wrote the message itself rather than pass on the user's.
    pub origin: Option<InputOrigin>,
}

/// Who wrote a message qcc sends to an agent on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InputOrigin {
    /// qcc reports on threads this one started that finished, in this order.
    ChildrenFinished { threads: Vec<ThreadId> },
    /// The user had these stopped, and had the agent told at once.
    TasksStopped { tasks: Vec<StoppedTask> },
    /// The user had the change this thread is a review of looked through.
    Prereview,
}

impl From<String> for UserInput {
    fn from(text: String) -> Self {
        Self { text, notes: Vec::new(), attachments: Vec::new(), origin: None }
    }
}

impl From<&str> for UserInput {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ThreadEvent {
    pub thread_id: ThreadId,
    /// Starts at 1 and has no gaps within a thread. A brief timeline leaves events out, so
    /// there it only grows.
    pub seq: u64,
    /// Milliseconds since the Unix epoch.
    pub ts: u64,
    #[serde(flatten)]
    pub payload: EventPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "type")]
pub enum EventPayload {
    /// Always the first event of a thread; carries the initial projection.
    #[serde(rename = "thread/created")]
    ThreadCreated { thread: Box<Thread> },

    #[serde(rename = "thread/status")]
    ThreadStatusChanged { status: ThreadStatus },

    #[serde(rename = "session/started")]
    SessionStarted {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_session: Option<String>,
        resumed: bool,
    },

    /// The provider named its session after it had started.
    #[serde(rename = "session/identified")]
    SessionIdentified { provider_session: String },

    #[serde(rename = "session/ended")]
    SessionEnded {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },

    #[serde(rename = "thread/permission-mode")]
    PermissionModeChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permission_mode: Option<PermissionMode>,
    },

    /// The thread goes on with another agent, model or effort. A different provider
    /// cannot resume the previous one's session: the next session starts afresh.
    #[serde(rename = "thread/agent")]
    AgentChanged {
        provider: ProviderId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
    },

    /// The thread was named in qcc: by the user, or by whoever started it.
    #[serde(rename = "thread/title")]
    TitleChanged { title: String },

    /// The agent named its conversation. It names the thread unless the thread
    /// was named in qcc ([`EventPayload::TitleChanged`]).
    #[serde(rename = "session/title")]
    SessionTitled { title: String },

    /// The model and effort the session actually runs, as its agent says; both
    /// replace the ones before. `None`: the agent did not say.
    #[serde(rename = "session/model")]
    SessionModelChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
    },

    #[serde(rename = "thread/project")]
    ProjectChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
    },

    #[serde(rename = "thread/parent")]
    ParentChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<ThreadId>,
    },

    /// The thread's last turn was cut off by an exhausted usage limit and goes on by
    /// itself once the window starts over at `at` (milliseconds since the Unix epoch).
    #[serde(rename = "resume/scheduled")]
    ResumeScheduled {
        at: u64,
        /// The window that ran out, as its service names it (`5-hour`, `Weekly`).
        window: String,
    },

    /// The user called off a scheduled resume. One that ends because the thread got
    /// a message is not journaled apart from that message.
    #[serde(rename = "resume/cancelled")]
    ResumeCancelled,

    /// Whether this thread goes on by itself after a usage limit. Absent: as the
    /// daemon's settings say.
    #[serde(rename = "thread/auto-resume")]
    AutoResumeChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
    },

    /// Whether qcc tells the parent's agent when this thread finishes. Absent: as
    /// the daemon's settings say.
    #[serde(rename = "thread/report-to-parent")]
    ReportToParentChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
    },

    /// Always the thread's last state change.
    #[serde(rename = "thread/archived")]
    ThreadArchived,

    /// A thread that worked without an environment gets one. Preparing it follows.
    #[serde(rename = "environment/attached")]
    EnvironmentAttached { environment: crate::thread::ThreadEnvironment },

    /// Moving into an environment failed; the thread stays where it worked.
    #[serde(rename = "environment/detached")]
    EnvironmentDetached { message: String },

    /// The environment plugin was asked (again) to make the working directory.
    #[serde(rename = "environment/preparing")]
    EnvironmentPreparing,

    /// The repository the directory is made from is being cloned first. Followed by
    /// `environment/preparing` or `environment/failed`.
    #[serde(rename = "environment/cloning")]
    EnvironmentCloning,

    /// The working directory exists; the thread works in `cwd` from now on.
    #[serde(rename = "environment/ready")]
    EnvironmentReady { cwd: String },

    #[serde(rename = "environment/failed")]
    EnvironmentFailed { message: String },

    #[serde(rename = "environment/removed")]
    EnvironmentRemoved,

    /// The files of the thread's directory were saved as they stood before the
    /// next turn: by `environment`, which can start a new directory from
    /// `checkpoint`.
    #[serde(rename = "checkpoint/saved")]
    CheckpointSaved { environment: String, checkpoint: String },

    #[serde(rename = "input/submitted")]
    InputSubmitted {
        text: String,
        /// What qcc told the agent along with the message (see [`UserInput::notes`]).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        notes: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
        /// Fed into the running turn instead of starting one.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        steered: bool,
        /// The queued input this delivery takes off the queue.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        queue_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<InputOrigin>,
    },

    /// A user message arrived while a turn was running and waits for it to end.
    #[serde(rename = "input/queued")]
    InputQueued {
        queue_id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        notes: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<InputOrigin>,
    },

    /// A queued message was discarded before delivery: the thread was stopped, or the
    /// user took the message back.
    #[serde(rename = "input/dropped")]
    InputDropped { queue_id: String },

    #[serde(rename = "turn/started")]
    TurnStarted { turn_id: TurnId },

    #[serde(rename = "turn/completed")]
    TurnCompleted {
        turn_id: TurnId,
        status: TurnStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        /// Where the provider session stands after the turn, in the provider's
        /// terms: a fork from this turn starts there. Absent: the turn cannot be
        /// forked from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        point: Option<String>,
    },

    /// Every item's first event.
    #[serde(rename = "item/started")]
    ItemStarted { turn_id: TurnId, item: Item },

    #[serde(rename = "item/text/delta")]
    ItemTextDelta { item_id: ItemId, text: String },

    /// Carries the full terminal item.
    #[serde(rename = "item/completed")]
    ItemCompleted { turn_id: TurnId, item: Item },

    /// The agent said what it runs an open item as, or that it went on without
    /// waiting for it.
    #[serde(rename = "item/task")]
    ItemTaskChanged { item_id: ItemId, task: ItemTask },

    #[serde(rename = "usage/updated")]
    UsageUpdated { usage: UsageSnapshot },

    /// What the context window of the session holds, part by part. Replaces the
    /// breakdown before.
    #[serde(rename = "context/usage")]
    ContextUsageUpdated { context: crate::context::ContextUsage },

    #[serde(rename = "session/compacted")]
    ContextCompacted { compaction: crate::delta::Compaction },

    /// The user started the conversation afresh in the same thread. The next session
    /// does not resume the previous one; what came before stays in the journal as
    /// an earlier conversation, and transcripts start after it.
    #[serde(rename = "thread/reset")]
    ConversationReset,

    /// The user took the thread back to the end of an earlier turn: its next session
    /// is made from `provider_session` at `point`, so the agent knows the
    /// conversation up to that turn and nothing after. The turns after it stay in the
    /// journal, marked as rewound (those whose `turn/completed` comes after `turn_seq`).
    #[serde(rename = "thread/rewound")]
    ThreadRewound {
        turn_id: TurnId,
        /// Its place among the thread's ended turns, from 1.
        number: u32,
        /// The sequence number of its `turn/completed`.
        turn_seq: u64,
        provider_session: String,
        point: String,
        /// Where the conversation stood before, for undoing the rewind.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous_session: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous_fork_at: Option<String>,
        /// The files went back too.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files: Option<RestoredFiles>,
    },

    /// The rewind recorded at `rewind_seq` was undone: the conversation is again where it
    /// stood before it, and with `files`, so are the files.
    #[serde(rename = "thread/rewind-undone")]
    RewindUndone {
        rewind_seq: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_session: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fork_at: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files: Option<RestoredFiles>,
    },

    /// The MCP servers of the session and how each is doing: the whole list, which
    /// replaces the one before. Empty when a new session starts.
    #[serde(rename = "mcp/servers")]
    McpServersChanged { servers: Vec<McpServerStatus> },

    /// The whole list, which replaces the one before.
    #[serde(rename = "thread/waits")]
    WaitsChanged { waits: Vec<AgentWait> },

    /// The user asked to stop a task the agent runs; how that went follows, unless the
    /// session ends first.
    #[serde(rename = "task/stopping")]
    TaskStopping { task: StoppedTask },

    /// The task is stopped at the user's word. The agent hears of it with its next
    /// message.
    #[serde(rename = "task/stopped")]
    TaskStopped { task: StoppedTask },

    /// The task was not stopped: the agent refused, did not answer, or it had ended.
    #[serde(rename = "task/stop-failed")]
    TaskStopFailed { task: StoppedTask, message: String },

    /// The MCP servers the thread keeps off: the whole list, sorted.
    #[serde(rename = "thread/mcp-disabled")]
    McpDisabledChanged { disabled: Vec<String> },

    /// The skills the thread takes beyond and leaves out of what every session
    /// gets: both whole lists, sorted.
    #[serde(rename = "thread/skills")]
    SkillsChanged {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        enabled: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        disabled: Vec<String>,
    },

    /// The thread is a review of this change, at this commit. A later one replaces
    /// it: its directory was made again, or taken on to a newer commit.
    #[serde(rename = "review/attached")]
    ReviewAttached { review: ThreadReview },

    /// The user marked a file of the review as viewed, or took the mark back.
    #[serde(rename = "review/viewed")]
    ReviewFileViewed { path: String, viewed: bool },

    /// The change under review was seen merged or closed on its server, or (without
    /// `ended`) open again.
    #[serde(rename = "review/ended")]
    ReviewEnded { ended: Option<ReviewEnded> },

    /// The thread is a question about the review its parent is. A later one replaces it:
    /// the user is done with the answer, or the agent was told of a newer commit.
    #[serde(rename = "review/question")]
    QuestionChanged { question: ThreadQuestion },

    /// A comment to the author of the change was begun, or became this.
    #[serde(rename = "review/comment")]
    ReviewCommentChanged { comment: Box<ReviewComment> },

    /// Comments were sent to the author together, or this came of it. Absent: the review
    /// went on, and what kept them from being sent is over.
    #[serde(rename = "review/submission")]
    ReviewSubmissionChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        submission: Option<ReviewSubmission>,
    },

    /// A pre-review was asked for, went on to its next step, or was taken back before it
    /// began (absent).
    #[serde(rename = "review/prereview")]
    PrereviewChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<PrereviewRun>,
    },

    /// The pre-review that ran came to this, in place of an earlier one's result.
    #[serde(rename = "review/prereview_report")]
    PrereviewReported { report: PrereviewReport },

    /// A check of the review found this in the commits that came after it was looked through.
    #[serde(rename = "review/findings_added")]
    FindingsAdded { findings: Vec<Finding>, head: String },

    /// The user approved of the change at this commit.
    #[serde(rename = "review/approved")]
    ReviewApproved { head: String },

    /// The user put a finding of the pre-review aside, or took it back.
    #[serde(rename = "review/finding_dismissed")]
    FindingDismissed { finding: Finding, dismissed: bool },

    /// The user chose which findings of the pre-review are shown: none if `hidden`, else all
    /// but those as serious as `severities`.
    #[serde(rename = "review/findings_hidden")]
    FindingsHidden {
        hidden: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        severities: Vec<Severity>,
    },

    #[serde(rename = "interaction/requested")]
    InteractionRequested {
        interaction_id: InteractionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_id: Option<TurnId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item_id: Option<ItemId>,
        request: InteractionRequest,
    },

    #[serde(rename = "interaction/resolved")]
    InteractionResolved { interaction_id: InteractionId, resolution: InteractionResolution },

    #[serde(rename = "provider/error")]
    ProviderError { message: String },

    #[serde(rename = "provider/warning")]
    ProviderWarning { message: String },

    #[serde(rename = "provider/unhandled")]
    ProviderUnhandled { payload: Value },
}

/// The files of a thread's directory put back from a checkpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct RestoredFiles {
    /// The environment that saved both checkpoints and restored the files.
    pub environment: String,
    /// The checkpoint whose files the directory has now.
    pub restored: String,
    /// The files as they were just before, saved as a checkpoint: what undoing
    /// puts back.
    pub saved: String,
    /// How many files changed, were deleted or came back.
    pub changed: u32,
}
