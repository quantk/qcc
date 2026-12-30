use serde::{Deserialize, Serialize};

use crate::context::ContextUsage;
use crate::event::{EventPayload, ThreadEvent};
use crate::ids::{AutomationId, InteractionId, ProjectId, ProviderId, ThreadId, TurnId};
use crate::interaction::InteractionRequest;
use crate::item::{Item, ItemShape, ItemStatus, Todo, TodoStatus};
use crate::prereview::ThreadPrereview;
use crate::provider::{McpServerStatus, PermissionMode};
use crate::review::{EnvironmentFetch, ThreadQuestion, ThreadReview};
use crate::review_comment::ReviewComment;
use crate::review_submission::ReviewSubmission;
use crate::usage::ThreadUsage;
use crate::wait::{AgentWait, StoppedTask};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum TurnStatus {
    Completed,
    Failed,
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ThreadStatus {
    Idle,
    Active,
    /// The provider session could not be started or died with an error.
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum EnvironmentState {
    /// Not prepared yet, or being prepared.
    Pending,
    Ready,
    /// Preparation failed; the next message tries again.
    Failed,
    /// The directory was removed. The thread cannot run any more.
    Removed,
}

/// A thread that goes on by itself once a usage limit starts over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PendingResume {
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    /// The window that ran out, as its service names it.
    pub window: String,
}

/// The working directory a thread asked an environment plugin to make for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadEnvironment {
    pub id: String,
    /// The directory the thread was asked to work on. Its own `cwd` points into
    /// the environment once that is ready.
    pub source_dir: String,
    /// What the environment starts from; its meaning belongs to the environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    pub state: EnvironmentState,
    /// The thread worked in `source_dir` before and moves in: its uncommitted work
    /// goes along.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub carry_changes: bool,
    /// Where the user asked the environment to make its directory. Absent: the
    /// environment picks the place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// What the user asked the environment's branch to be called. Absent: the
    /// environment names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// `branch` may exist already: the environment continues on it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reuse_branch: bool,
    /// A checkpoint of this environment the directory starts with the files of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<String>,
    /// Commits to get from a remote and start from, instead of anything there is in
    /// `source_dir`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetch: Option<EnvironmentFetch>,
    /// While `Pending`: the repository is being cloned into `source_dir` first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cloning: bool,
}

/// Where a forked thread's conversation comes from: a turn of another thread. The
/// fork goes on from the end of that turn; the thread it came from is left as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ForkOrigin {
    pub thread: ThreadId,
    pub turn: TurnId,
    /// The sequence number of the turn's `turn/completed` in that thread: its
    /// events up to this one are the fork's conversation before its own.
    pub seq: u64,
}

/// Where a thread is, as far as someone waiting on it cares. Derived by the core
/// from the projection and what is in flight; never journaled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ThreadState {
    /// A turn runs, a message waits for one, or the session is starting.
    Working,
    /// The agent waits for the user to answer an approval or a question.
    Waiting,
    Idle,
    Failed,
    Archived,
}

impl ThreadState {
    /// No turn runs and none is due. The agent may still come back on its own for
    /// something it waits on in the background: [`ThreadState::is_done`] says
    /// whether it will.
    pub fn is_settled(self) -> bool {
        matches!(self, Self::Idle | Self::Failed | Self::Archived)
    }

    /// Settled, and nothing brings the agent back by itself: it waits on nothing in
    /// the background (a wait that is `passive` does not count), or its last turn was
    /// cut short, which leaves what it waited on without a turn to report to.
    ///
    /// The projection does not show that a wait has just ended and the agent is about to
    /// take it up: the daemon, which knows, holds the thread not done until then.
    pub fn is_done(self, thread: &Thread) -> bool {
        match self {
            Self::Failed | Self::Archived => true,
            Self::Idle => !thread.awaits_background() || thread.last_turn_cut_short(),
            Self::Working | Self::Waiting => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    User,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TranscriptEntry {
    pub role: Role,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PendingInteraction {
    pub id: InteractionId,
    pub request: InteractionRequest,
}

/// What kind of thing an agent last did. Mirrors the item shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ActivityKind {
    AgentMessage,
    Reasoning,
    Plan,
    Todos,
    Command,
    FileChange,
    FileRead,
    Search,
    Tool,
    Extension,
}

/// The latest item of a thread, cut down to one line: enough to tell at a glance
/// what the agent is doing without reading its timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadActivity {
    pub kind: ActivityKind,
    /// The command, path, query or tool name; for text, its first line once the
    /// item has settled. Never longer than [`ACTIVITY_MAX_CHARS`] characters.
    pub detail: String,
    pub status: ItemStatus,
}

pub const ACTIVITY_MAX_CHARS: usize = 200;

impl ThreadActivity {
    fn of(item: &Item) -> Self {
        let (kind, detail) = match &item.shape {
            ItemShape::AgentMessage { text } => (ActivityKind::AgentMessage, first_line(text)),
            ItemShape::Reasoning { text } => (ActivityKind::Reasoning, first_line(text)),
            ItemShape::Plan { text } => (ActivityKind::Plan, first_line(text)),
            ItemShape::Todos { todos } => (ActivityKind::Todos, todos_line(todos)),
            ItemShape::Command { command, .. } => (ActivityKind::Command, first_line(command)),
            ItemShape::FileChange { path, .. } => (ActivityKind::FileChange, first_line(path)),
            ItemShape::FileRead { path, .. } => (ActivityKind::FileRead, first_line(path)),
            ItemShape::Search { query } => (ActivityKind::Search, first_line(query)),
            ItemShape::Tool { name, .. } => (ActivityKind::Tool, first_line(name)),
            ItemShape::Extension { kind, .. } => (ActivityKind::Extension, first_line(kind)),
        };
        Self { kind, detail, status: item.status }
    }
}

fn first_line_within(text: &str, max: usize) -> String {
    let line = text.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim();
    line.chars().take(max).collect()
}

fn first_line(text: &str) -> String {
    first_line_within(text, ACTIVITY_MAX_CHARS)
}

/// The entry the agent works on, or how far it got when it works on none.
fn todos_line(todos: &[Todo]) -> String {
    match todos.iter().find(|todo| todo.status == TodoStatus::InProgress) {
        Some(todo) => first_line(todo.doing()),
        None => {
            let done = todos.iter().filter(|todo| todo.status == TodoStatus::Completed).count();
            format!("{done}/{} done", todos.len())
        }
    }
}

/// The unit of work: one conversation with one provider in one working directory.
///
/// This is a projection: every field after creation changes only through
/// [`Thread::apply`], so replaying the journal rebuilds it exactly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Thread {
    pub id: ThreadId,
    pub provider: ProviderId,
    /// Where the agent works. For a thread with an environment this is the source
    /// directory until the environment is ready.
    pub cwd: String,
    /// Absent: the thread works directly in `cwd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<ThreadEnvironment>,
    /// As chosen in qcc. Absent: the agent's own default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// How hard the model thinks, as its provider names the level. Absent: the
    /// agent's own default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The model the agent's session actually runs, as the agent last said: its
    /// own default when `model` is absent, or one it switched to on its own.
    /// Absent until a session says, for agents that do not, and once the thread
    /// goes on with another agent, model or effort.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_model: Option<String>,
    /// The effort the session actually runs, as `session_model`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ThreadId>,
    /// The thread whose agent started this one on the user's behalf, as a thread
    /// of the user's own rather than a child: it is not under it and not held to
    /// its permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<ThreadId>,
    /// A thread a plugin keeps for its own use: clients leave it out of their
    /// lists and overviews, and reach it by its id.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// The automation that started the thread on its schedule. The automation may
    /// have been deleted since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<AutomationId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
    /// Absent: the agent's own configuration decides what it may do unasked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// Whether the thread goes on by itself after a usage limit cut a turn off.
    /// Absent: as the daemon's settings say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_resume: Option<bool>,
    /// Whether qcc tells the parent's agent when this thread finishes the work the
    /// parent gave it. Absent: as the daemon's settings say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_to_parent: Option<bool>,
    /// Set while the thread waits for a usage limit to start over. A new message,
    /// a reset or archiving ends the wait.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_resume: Option<PendingResume>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The title was given in qcc (`thread/title`), by the user or whoever started
    /// the thread: the agent's own name for its conversation no longer replaces it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub named: bool,
    pub status: ThreadStatus,
    /// The provider's durable session handle, used to resume after a restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_session: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub created_at: u64,
    pub updated_at: u64,
    /// Sequence number of the last event applied.
    pub last_seq: u64,
    /// Messages waiting for the running turn to end.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub queued_inputs: u32,
    /// Approvals and questions the agent is waiting on, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_interactions: Vec<PendingInteraction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<ThreadActivity>,
    /// The agent's task list as it last settled it; empty for agents that keep
    /// none and after the conversation started afresh.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub todos: Vec<Todo>,
    /// As the agent last said. Empty for agents that do not say, and whenever no
    /// session runs: the waits go with the session.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<AgentWait>,
    /// The tasks the user asked to stop that have not stopped yet. They go with the
    /// session, as the waits do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stopping: Vec<StoppedTask>,
    /// The tasks the user stopped that the agent has not been told of: it is, with
    /// its next message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stopped: Vec<StoppedTask>,
    /// When the running turn started, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_started_at: Option<u64>,
    /// How the latest turn ended. Absent while one runs and before the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_turn_status: Option<TurnStatus>,
    /// When the latest turn ended, in milliseconds since the Unix epoch: what a
    /// client compares with what the user has seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_turn_at: Option<u64>,
    #[serde(default, skip_serializing_if = "ThreadUsage::is_empty")]
    pub usage: ThreadUsage,
    /// What the context window holds, part by part, as the agent last said; without
    /// the entries of each part. Absent for agents that do not say and after the
    /// conversation started afresh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<ContextUsage>,
    /// The MCP servers of the current session as its agent reports them, in the
    /// order they were first reported. Empty until it says and for agents that do not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<McpServerStatus>,
    /// MCP servers set up in qcc that this thread keeps off, by name, sorted: its
    /// sessions start without them. Not passed on to the threads it starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_disabled: Vec<String>,
    /// Skills offered on request that this thread gets, by name, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills_enabled: Vec<String>,
    /// Skills every session gets that this thread goes without, by name, sorted.
    /// Neither list is passed on to the threads it starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills_disabled: Vec<String>,
    /// How many times the conversation was started afresh (`thread/reset`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub conversations: u32,
    /// Put away: it takes no more input and is left out of listings.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    /// The provider changed, or the thread moved into an environment, since the
    /// last session started. The next session has nothing to resume and is told
    /// the conversation so far instead.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub handover: bool,
    /// The thread was forked from a turn of another one. It is not that thread's
    /// child: it stands where that thread stands (under the same parent, if any).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from: Option<ForkOrigin>,
    /// The point in `provider_session` the next session forks from, in the
    /// provider's terms. Cleared once the provider names the new session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_at: Option<String>,
    /// The thread was opened to review a change on a code host. Until its first
    /// message it has a directory with the change and no agent running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<ThreadReview>,
    /// The thread answers a question about the change its parent is a review of. It
    /// works in the parent's directory and is hidden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<ThreadQuestion>,
    /// What the review's agent found in the change, once it was asked to look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prereview: Option<ThreadPrereview>,
    /// What the user says to the author of the change under review, sent or not, in the
    /// order it was begun.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub review_comments: Vec<ReviewComment>,
    /// The latest time the user sent several of them together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_submission: Option<ReviewSubmission>,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

const TITLE_MAX_CHARS: usize = 80;

impl Thread {
    pub fn apply(&mut self, event: &ThreadEvent) {
        // Filing or naming a thread is not something it did, nor is its MCP
        // servers connecting.
        if !matches!(
            event.payload,
            EventPayload::ProjectChanged { .. }
                | EventPayload::TitleChanged { .. }
                | EventPayload::SessionTitled { .. }
                | EventPayload::SessionModelChanged { .. }
                | EventPayload::ParentChanged { .. }
                | EventPayload::McpServersChanged { .. }
                | EventPayload::WaitsChanged { .. }
                | EventPayload::TaskStopping { .. }
                | EventPayload::TaskStopped { .. }
                | EventPayload::TaskStopFailed { .. }
                | EventPayload::ReviewFileViewed { .. }
                | EventPayload::ReviewEnded { .. }
                | EventPayload::QuestionChanged { .. }
                | EventPayload::ReviewCommentChanged { .. }
                | EventPayload::ReviewSubmissionChanged { .. }
                | EventPayload::FindingDismissed { .. }
                | EventPayload::FindingsHidden { .. }
        ) {
            self.updated_at = event.ts;
        }
        self.last_seq = event.seq;
        // The first message names the thread, whether it was sent or queued.
        if self.title.is_none()
            && let EventPayload::InputSubmitted { text, .. }
            | EventPayload::InputQueued { text, .. } = &event.payload
        {
            let line = first_line_within(text, TITLE_MAX_CHARS);
            if !line.is_empty() {
                self.title = Some(line);
            }
        }
        // Whoever writes to the thread, or ends its conversation, takes the place of
        // the resume it waited for.
        if matches!(
            event.payload,
            EventPayload::InputSubmitted { .. }
                | EventPayload::InputQueued { .. }
                | EventPayload::ConversationReset
                | EventPayload::ThreadArchived
        ) {
            self.pending_resume = None;
        }
        // Every message to the agent tells it what was stopped since the last one.
        if matches!(
            event.payload,
            EventPayload::InputSubmitted { .. } | EventPayload::ConversationReset
        ) {
            self.stopped.clear();
        }
        match &event.payload {
            EventPayload::ThreadStatusChanged { status } => {
                self.status = *status;
                // The session died: nothing it waited on will come back.
                if *status == ThreadStatus::Failed {
                    self.session_gone();
                }
            }
            EventPayload::SessionStarted { provider_session, .. } => {
                if let Some(session) = provider_session {
                    self.name_session(session);
                }
                self.handover = false;
                // A new process: whatever the old one waited on went with it.
                self.session_gone();
            }
            EventPayload::SessionEnded { .. } => self.session_gone(),
            EventPayload::ProjectChanged { project } => self.project.clone_from(project),
            EventPayload::ParentChanged { parent } => self.parent.clone_from(parent),
            EventPayload::TitleChanged { title } => {
                self.title = Some(title.clone());
                self.named = true;
            }
            EventPayload::SessionTitled { title } => {
                if !self.named {
                    self.title = Some(title.clone());
                }
            }
            EventPayload::SessionModelChanged { model, effort } => {
                self.session_model.clone_from(model);
                self.session_effort.clone_from(effort);
            }
            EventPayload::AgentChanged { provider, model, effort } => {
                // What the old session ran says nothing of the next one.
                self.session_model = None;
                self.session_effort = None;
                if *provider != self.provider {
                    self.provider = provider.clone();
                    self.provider_session = None;
                    self.fork_at = None;
                    self.handover = true;
                }
                self.model.clone_from(model);
                self.effort.clone_from(effort);
            }
            EventPayload::SessionIdentified { provider_session } => {
                self.name_session(provider_session);
            }
            EventPayload::InputQueued { .. } => self.queued_inputs += 1,
            EventPayload::InputSubmitted { queue_id: Some(_), .. }
            | EventPayload::InputDropped { .. } => {
                self.queued_inputs = self.queued_inputs.saturating_sub(1);
            }
            EventPayload::InteractionRequested { interaction_id, request, .. } => {
                self.pending_interactions.push(PendingInteraction {
                    id: interaction_id.clone(),
                    request: request.clone(),
                });
            }
            EventPayload::InteractionResolved { interaction_id, .. } => {
                self.pending_interactions.retain(|pending| &pending.id != interaction_id);
            }
            EventPayload::TurnStarted { .. } => {
                self.turn_started_at = Some(event.ts);
                self.last_turn_status = None;
            }
            EventPayload::TurnCompleted { status, .. } => {
                self.usage.turn_ended(*status, self.turn_started_at.take(), event.ts);
                self.last_turn_status = Some(*status);
                self.last_turn_at = Some(event.ts);
            }
            // A sub-agent's step tells what the thread is doing while its turn runs;
            // one in the background must not stand for the thread's last word.
            EventPayload::ItemStarted { item, .. } | EventPayload::ItemCompleted { item, .. }
                if item.parent.is_some() =>
            {
                if self.turn_started_at.is_some() {
                    self.activity = Some(ThreadActivity::of(item));
                }
            }
            // Something left running in the background ended: old news by now.
            EventPayload::ItemCompleted { item, .. } if item.in_background() => {}
            // The agent went on without waiting for it: for the thread, it is done.
            EventPayload::ItemTaskChanged { task, .. } if task.background => {
                if let Some(activity) = &mut self.activity
                    && activity.status == ItemStatus::Pending
                {
                    activity.status = ItemStatus::Completed;
                }
            }
            EventPayload::ItemStarted { item, .. } | EventPayload::ItemCompleted { item, .. } => {
                self.activity = Some(ThreadActivity::of(item));
                // Only a list the agent actually settled counts: a call that was
                // refused or cut short changed nothing.
                if let ItemShape::Todos { todos } = &item.shape
                    && item.status == ItemStatus::Completed
                {
                    self.todos.clone_from(todos);
                }
            }
            EventPayload::PermissionModeChanged { permission_mode } => {
                self.permission_mode = *permission_mode;
            }
            EventPayload::ResumeScheduled { at, window } => {
                self.pending_resume = Some(PendingResume { at: *at, window: window.clone() });
            }
            EventPayload::ResumeCancelled => self.pending_resume = None,
            EventPayload::AutoResumeChanged { enabled } => self.auto_resume = *enabled,
            EventPayload::ReportToParentChanged { enabled } => self.report_to_parent = *enabled,
            EventPayload::EnvironmentAttached { environment } => {
                self.environment = Some(environment.clone());
                // The session lives in the old directory; the next one starts in
                // the new one and is told the conversation.
                if self.provider_session.take().is_some() {
                    self.handover = true;
                }
                self.fork_at = None;
            }
            EventPayload::EnvironmentDetached { .. } => self.environment = None,
            EventPayload::EnvironmentPreparing => self.set_environment(EnvironmentState::Pending),
            EventPayload::EnvironmentCloning => {
                self.set_environment(EnvironmentState::Pending);
                if let Some(environment) = &mut self.environment {
                    environment.cloning = true;
                }
            }
            EventPayload::EnvironmentReady { cwd } => {
                self.cwd.clone_from(cwd);
                self.set_environment(EnvironmentState::Ready);
            }
            EventPayload::EnvironmentFailed { .. } => {
                self.set_environment(EnvironmentState::Failed);
            }
            EventPayload::EnvironmentRemoved => self.set_environment(EnvironmentState::Removed),
            EventPayload::McpServersChanged { servers } => self.mcp_servers.clone_from(servers),
            EventPayload::WaitsChanged { waits } => self.waits.clone_from(waits),
            EventPayload::TaskStopping { task } => self.stopping.push(task.clone()),
            EventPayload::TaskStopped { task } => {
                self.stopping.retain(|stopping| stopping.id != task.id);
                self.stopped.push(task.clone());
            }
            EventPayload::TaskStopFailed { task, .. } => {
                self.stopping.retain(|stopping| stopping.id != task.id);
            }
            EventPayload::McpDisabledChanged { disabled } => self.mcp_disabled.clone_from(disabled),
            EventPayload::SkillsChanged { enabled, disabled } => {
                self.skills_enabled.clone_from(enabled);
                self.skills_disabled.clone_from(disabled);
            }
            EventPayload::UsageUpdated { usage } => {
                self.usage.report(usage);
            }
            EventPayload::ContextUsageUpdated { context } => {
                if context.window.is_some() {
                    self.usage.context_window = context.window;
                }
                self.context = Some(context.summary());
            }
            EventPayload::ConversationReset => {
                self.usage.reset();
                self.context = None;
                self.todos.clear();
                self.provider_session = None;
                self.fork_at = None;
                self.handover = false;
                self.conversations += 1;
            }
            // The next session is made from the old one at the point rewound to; a
            // session of its own, so the fork is done once the provider names it.
            EventPayload::ThreadRewound { provider_session, point, .. } => {
                self.provider_session = Some(provider_session.clone());
                self.fork_at = Some(point.clone());
                self.after_rewind();
            }
            EventPayload::RewindUndone { provider_session, fork_at, .. } => {
                self.provider_session.clone_from(provider_session);
                self.fork_at.clone_from(fork_at);
                self.after_rewind();
            }
            EventPayload::ReviewAttached { review } => {
                let mut review = review.clone();
                if let Some(before) = self.review.take() {
                    let state = self.environment.as_ref().map(|environment| environment.state);
                    review.follow(before, state == Some(EnvironmentState::Ready));
                }
                self.review = Some(review);
            }
            EventPayload::QuestionChanged { question } => self.question = Some(question.clone()),
            EventPayload::ReviewCommentChanged { comment } => {
                let known = self.review_comments.iter_mut().find(|known| known.id == comment.id);
                let arrived = comment.posted().is_some()
                    && known.as_ref().is_none_or(|known| known.posted().is_none());
                if let Some(review) = self.review.as_mut().filter(|_| arrived) {
                    review.reviewed = Some(review.head.clone());
                }
                match known {
                    Some(known) => known.clone_from(comment),
                    None => self.review_comments.push(ReviewComment::clone(comment)),
                }
            }
            EventPayload::ReviewSubmissionChanged { submission } => {
                self.review_submission.clone_from(submission);
            }
            EventPayload::PrereviewChanged { run } => {
                self.prereview.get_or_insert_default().set_run(run.as_ref());
            }
            EventPayload::PrereviewReported { report } => {
                self.prereview.get_or_insert_default().set_report(report);
            }
            EventPayload::FindingsAdded { findings, .. } => {
                self.prereview.get_or_insert_default().add(findings);
            }
            EventPayload::ReviewApproved { head } => {
                if let Some(review) = &mut self.review {
                    review.reviewed = Some(head.clone());
                }
            }
            EventPayload::FindingDismissed { finding, dismissed } => {
                self.prereview.get_or_insert_default().set_dismissed(finding, *dismissed);
            }
            EventPayload::FindingsHidden { hidden, severities } => {
                let prereview = self.prereview.get_or_insert_default();
                prereview.hidden = *hidden;
                prereview.hidden_severities.clone_from(severities);
            }
            EventPayload::ReviewFileViewed { path, viewed } => {
                if let Some(review) = &mut self.review {
                    review.set_viewed(path, *viewed);
                }
            }
            EventPayload::ReviewEnded { ended } => {
                if let Some(review) = &mut self.review {
                    review.ended.clone_from(ended);
                }
            }
            EventPayload::ThreadArchived => self.archived = true,
            _ => {}
        }
    }

    /// The agent waits on something in the background that it comes back for.
    pub fn awaits_background(&self) -> bool {
        self.waits.iter().any(|wait| !wait.passive)
    }

    pub fn last_turn_cut_short(&self) -> bool {
        matches!(self.last_turn_status, Some(TurnStatus::Failed | TurnStatus::Interrupted))
    }

    /// The provider named the session the thread has now. A session forked from
    /// another one has a name of its own: once it is named, the fork is done.
    fn name_session(&mut self, session: &str) {
        if self.provider_session.as_deref() != Some(session) {
            self.fork_at = None;
        }
        self.provider_session = Some(session.to_owned());
    }

    fn session_gone(&mut self) {
        self.waits.clear();
        self.stopping.clear();
    }

    /// What the session knew and planned is not what the conversation it goes on
    /// with knows.
    fn after_rewind(&mut self) {
        self.context = None;
        self.todos.clear();
        self.handover = false;
        self.pending_resume = None;
    }

    fn set_environment(&mut self, state: EnvironmentState) {
        if let Some(environment) = &mut self.environment {
            environment.state = state;
            environment.cloning = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{ItemId, TurnId};
    use crate::interaction::InteractionResolution;

    #[test]
    fn an_environment_journaled_before_placement_reads_and_writes_as_it_was() {
        let old = r#"{"id":"git-worktree","source_dir":"/src/app","base":"main","state":"ready"}"#;
        let environment: ThreadEnvironment = serde_json::from_str(old).unwrap();
        assert_eq!(
            (&environment.dir, &environment.branch, environment.reuse_branch),
            (&None, &None, false)
        );
        assert_eq!(serde_json::to_string(&environment).unwrap(), old);
    }

    fn thread() -> Thread {
        Thread {
            id: ThreadId::new("t"),
            provider: ProviderId::new("echo"),
            cwd: "/work".into(),
            environment: None,
            model: None,
            effort: None,
            session_model: None,
            session_effort: None,
            parent: None,
            started_by: None,
            hidden: false,
            automation: None,
            project: None,
            permission_mode: None,
            auto_resume: None,
            report_to_parent: None,
            pending_resume: None,
            title: None,
            named: false,
            status: ThreadStatus::Idle,
            provider_session: None,
            created_at: 0,
            updated_at: 0,
            last_seq: 0,
            queued_inputs: 0,
            pending_interactions: Vec::new(),
            mcp_servers: Vec::new(),
            mcp_disabled: Vec::new(),
            skills_enabled: Vec::new(),
            skills_disabled: Vec::new(),
            conversations: 0,
            activity: None,
            todos: Vec::new(),
            waits: Vec::new(),
            stopping: Vec::new(),
            stopped: Vec::new(),
            turn_started_at: None,
            last_turn_status: None,
            last_turn_at: None,
            usage: ThreadUsage::default(),
            context: None,
            archived: false,
            handover: false,
            forked_from: None,
            fork_at: None,
            review: None,
            question: None,
            prereview: None,
            review_comments: Vec::new(),
            review_submission: None,
        }
    }

    fn apply(thread: &mut Thread, payloads: Vec<EventPayload>) {
        for payload in payloads {
            let seq = thread.last_seq + 1;
            thread.apply(&ThreadEvent { thread_id: thread.id.clone(), seq, ts: seq * 10, payload });
        }
    }

    #[test]
    fn a_wait_for_a_usage_limit_ends_with_the_next_message_or_a_cancel() {
        let scheduled = || EventPayload::ResumeScheduled { at: 99, window: "5-hour".into() };
        let mut thread = thread();
        apply(&mut thread, vec![scheduled()]);
        assert_eq!(thread.pending_resume.as_ref().map(|p| p.at), Some(99));

        apply(&mut thread, vec![EventPayload::ResumeCancelled]);
        assert_eq!(thread.pending_resume, None);

        for next in [
            EventPayload::InputSubmitted {
                text: "go".into(),
                notes: Vec::new(),
                attachments: Vec::new(),
                steered: false,
                queue_id: None,
                origin: None,
            },
            EventPayload::ConversationReset,
            EventPayload::ThreadArchived,
        ] {
            apply(&mut thread, vec![scheduled(), next]);
            assert_eq!(thread.pending_resume, None);
        }
        apply(&mut thread, vec![EventPayload::AutoResumeChanged { enabled: Some(true) }]);
        assert_eq!(thread.auto_resume, Some(true));
    }

    #[test]
    fn the_window_the_breakdown_tells_stays_for_reports_that_do_not() {
        let mut thread = thread();
        let breakdown = crate::context::ContextUsage {
            used: 23_000,
            window: Some(1_000_000),
            estimated: false,
            categories: Vec::new(),
            entries: Vec::new(),
        };
        let report =
            crate::usage::UsageSnapshot { context_used: Some(305_000), ..Default::default() };
        apply(
            &mut thread,
            vec![
                EventPayload::ContextUsageUpdated { context: breakdown },
                EventPayload::UsageUpdated { usage: report },
            ],
        );
        assert_eq!(
            (thread.usage.context_used, thread.usage.context_window),
            (Some(305_000), Some(1_000_000))
        );
    }

    #[test]
    fn the_projection_keeps_the_latest_settled_task_list() {
        let mut thread = thread();
        let turn = TurnId::new("u");
        let todo = |text: &str, status| Todo { text: text.into(), status, active_form: None };
        let list = |status, todos: Vec<Todo>| Item {
            task: None,
            cut: None,
            parent: None,
            id: ItemId::new("i"),
            status,
            shape: ItemShape::Todos { todos },
        };
        let first = vec![
            todo("Read the code", TodoStatus::Completed),
            todo("Write the test", TodoStatus::InProgress),
            todo("Fix it", TodoStatus::Pending),
        ];
        apply(
            &mut thread,
            vec![
                EventPayload::TurnStarted { turn_id: turn.clone() },
                EventPayload::ItemCompleted {
                    turn_id: turn.clone(),
                    item: list(ItemStatus::Completed, first.clone()),
                },
            ],
        );
        assert_eq!(thread.todos, first);
        let activity = thread.activity.clone().unwrap();
        assert_eq!(
            (activity.kind, activity.detail.as_str()),
            (ActivityKind::Todos, "Write the test")
        );

        // An entry in progress reads as what it does, when the agent says.
        let mut doing = first.clone();
        doing[1].active_form = Some("Writing the test".into());
        apply(
            &mut thread,
            vec![EventPayload::ItemCompleted {
                turn_id: turn.clone(),
                item: list(ItemStatus::Completed, doing),
            }],
        );
        assert_eq!(thread.activity.as_ref().unwrap().detail, "Writing the test");
        apply(
            &mut thread,
            vec![EventPayload::ItemCompleted {
                turn_id: turn.clone(),
                item: list(ItemStatus::Completed, first.clone()),
            }],
        );

        // A list that did not settle leaves the last one standing.
        apply(
            &mut thread,
            vec![
                EventPayload::ItemStarted {
                    turn_id: turn.clone(),
                    item: list(ItemStatus::Pending, vec![]),
                },
                EventPayload::ItemCompleted {
                    turn_id: turn.clone(),
                    item: list(ItemStatus::Declined, vec![]),
                },
            ],
        );
        assert_eq!(thread.todos, first);

        let done = vec![todo("Read the code", TodoStatus::Completed)];
        apply(
            &mut thread,
            vec![EventPayload::ItemCompleted {
                turn_id: turn,
                item: list(ItemStatus::Completed, done.clone()),
            }],
        );
        assert_eq!(thread.todos, done);
        assert_eq!(thread.activity.as_ref().unwrap().detail, "1/1 done");

        apply(&mut thread, vec![EventPayload::ConversationReset]);
        assert!(thread.todos.is_empty());
    }

    #[test]
    fn the_projection_says_what_the_agent_is_doing() {
        let mut thread = thread();
        let turn = TurnId::new("u");
        let command = |status| Item {
            task: None,
            cut: None,
            parent: None,
            id: ItemId::new("i"),
            status,
            shape: ItemShape::Command {
                command: "cargo test\n--workspace".into(),
                cwd: None,
                output: None,
                exit_code: None,
            },
        };
        apply(
            &mut thread,
            vec![
                EventPayload::TurnStarted { turn_id: turn.clone() },
                EventPayload::ItemStarted {
                    turn_id: turn.clone(),
                    item: command(ItemStatus::Pending),
                },
            ],
        );
        assert_eq!(thread.turn_started_at, Some(10));
        assert_eq!(
            thread.activity,
            Some(ThreadActivity {
                kind: ActivityKind::Command,
                detail: "cargo test".into(),
                status: ItemStatus::Pending,
            })
        );

        let request =
            InteractionRequest::Approval { title: "Run?".into(), detail: None, options: vec![] };
        apply(
            &mut thread,
            vec![EventPayload::InteractionRequested {
                interaction_id: InteractionId::new("x"),
                turn_id: None,
                item_id: None,
                request: request.clone(),
            }],
        );
        assert_eq!(
            thread.pending_interactions,
            vec![PendingInteraction { id: InteractionId::new("x"), request }]
        );

        apply(
            &mut thread,
            vec![
                EventPayload::InteractionResolved {
                    interaction_id: InteractionId::new("x"),
                    resolution: InteractionResolution::Cancelled,
                },
                EventPayload::ItemCompleted {
                    turn_id: turn.clone(),
                    item: command(ItemStatus::Failed),
                },
                EventPayload::TurnCompleted {
                    turn_id: turn,
                    status: TurnStatus::Failed,
                    error: None,
                    point: None,
                },
            ],
        );
        assert!(thread.pending_interactions.is_empty());
        assert_eq!(
            thread.activity.as_ref().map(|activity| activity.status),
            Some(ItemStatus::Failed)
        );
        assert_eq!(thread.turn_started_at, None);
        assert_eq!(thread.last_turn_status, Some(TurnStatus::Failed));
        assert_eq!(thread.last_turn_at, Some(thread.updated_at));
    }

    #[test]
    fn another_agent_starts_afresh_and_is_handed_the_conversation() {
        let mut thread = thread();
        thread.provider_session = Some("s".into());
        let model = |model: &str| EventPayload::AgentChanged {
            provider: ProviderId::new("echo"),
            model: Some(model.into()),
            effort: Some("high".into()),
        };
        apply(&mut thread, vec![model("big")]);
        // Another model of the same agent resumes the same session.
        assert_eq!(thread.model.as_deref(), Some("big"));
        assert_eq!(thread.effort.as_deref(), Some("high"));
        assert_eq!(thread.provider_session.as_deref(), Some("s"));
        assert!(!thread.handover);

        apply(
            &mut thread,
            vec![EventPayload::AgentChanged {
                provider: ProviderId::new("other"),
                model: None,
                effort: None,
            }],
        );
        assert_eq!(thread.provider, ProviderId::new("other"));
        assert_eq!(thread.model, None);
        assert_eq!(thread.effort, None);
        assert_eq!(thread.provider_session, None);
        assert!(thread.handover);

        apply(
            &mut thread,
            vec![EventPayload::SessionStarted { provider_session: None, resumed: false }],
        );
        assert!(!thread.handover);
    }

    #[test]
    fn a_rewind_forks_the_next_session_and_undoing_it_resumes_the_old_one() {
        let mut thread = thread();
        thread.provider_session = Some("s1".into());
        thread.todos = vec![
            serde_json::from_value(serde_json::json!({
                "text": "a", "status": "pending"
            }))
            .unwrap(),
        ];
        apply(
            &mut thread,
            vec![EventPayload::ThreadRewound {
                turn_id: crate::ids::TurnId::new("u1"),
                number: 1,
                turn_seq: 3,
                provider_session: "s1".into(),
                point: "1".into(),
                previous_session: Some("s1".into()),
                previous_fork_at: None,
                files: None,
            }],
        );
        assert_eq!(
            (thread.provider_session.as_deref(), thread.fork_at.as_deref()),
            (Some("s1"), Some("1"))
        );
        assert!(thread.todos.is_empty());
        apply(
            &mut thread,
            vec![EventPayload::RewindUndone {
                rewind_seq: 4,
                provider_session: Some("s1".into()),
                fork_at: None,
                files: None,
            }],
        );
        assert_eq!(
            (thread.provider_session.as_deref(), thread.fork_at.as_deref()),
            (Some("s1"), None)
        );
    }

    #[test]
    fn a_fork_waits_for_the_provider_to_name_its_own_session() {
        let mut thread = thread();
        thread.provider_session = Some("source".into());
        thread.fork_at = Some("point".into());
        // A bridge that knows the new name only later starts without one, or with
        // the session it forks from: the fork is still to be made.
        apply(
            &mut thread,
            vec![
                EventPayload::SessionStarted { provider_session: None, resumed: true },
                EventPayload::SessionStarted {
                    provider_session: Some("source".into()),
                    resumed: true,
                },
            ],
        );
        assert_eq!(thread.fork_at.as_deref(), Some("point"));
        apply(
            &mut thread,
            vec![EventPayload::SessionIdentified { provider_session: "forked".into() }],
        );
        assert_eq!(thread.provider_session.as_deref(), Some("forked"));
        assert_eq!(thread.fork_at, None);

        // Starting the conversation afresh forgets a fork not made yet.
        thread.fork_at = Some("point".into());
        apply(&mut thread, vec![EventPayload::ConversationReset]);
        assert_eq!((thread.provider_session.as_deref(), thread.fork_at.as_deref()), (None, None));
    }

    #[test]
    fn a_sub_agent_in_the_background_does_not_speak_for_the_thread() {
        let mut thread = thread();
        let turn = TurnId::new("u");
        let message = |id: &str, text: &str, parent: Option<&str>| Item {
            task: None,
            cut: None,
            id: ItemId::new(id),
            status: ItemStatus::Completed,
            parent: parent.map(ItemId::new),
            shape: ItemShape::AgentMessage { text: text.into() },
        };
        let mut seq = 0;
        let mut apply = |thread: &mut Thread, payload: EventPayload| {
            seq += 1;
            thread.apply(&ThreadEvent { thread_id: thread.id.clone(), seq, ts: seq * 10, payload });
        };
        apply(&mut thread, EventPayload::TurnStarted { turn_id: turn.clone() });
        let during = message("s1", "Looking", Some("a"));
        apply(&mut thread, EventPayload::ItemCompleted { turn_id: turn.clone(), item: during });
        assert_eq!(thread.activity.as_ref().unwrap().detail, "Looking");
        let reply = message("m", "All done", None);
        apply(&mut thread, EventPayload::ItemCompleted { turn_id: turn.clone(), item: reply });
        let ended = EventPayload::TurnCompleted {
            turn_id: turn.clone(),
            status: TurnStatus::Completed,
            error: None,
            point: None,
        };
        apply(&mut thread, ended);
        let after = message("s2", "Still at it", Some("a"));
        apply(&mut thread, EventPayload::ItemCompleted { turn_id: turn, item: after });
        assert_eq!(thread.activity.as_ref().unwrap().detail, "All done");
    }

    #[test]
    fn activity_is_one_short_line() {
        let long = "x".repeat(ACTIVITY_MAX_CHARS * 2);
        let item = Item {
            task: None,
            cut: None,
            parent: None,
            id: ItemId::new("i"),
            status: ItemStatus::Completed,
            shape: ItemShape::AgentMessage { text: format!("\n\n  {long}\nsecond line") },
        };
        let activity = ThreadActivity::of(&item);
        assert_eq!(activity.detail.chars().count(), ACTIVITY_MAX_CHARS);
        assert!(activity.detail.chars().all(|c| c == 'x'));
    }
}
