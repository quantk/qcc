//! What the daemon asks of a plugin, in domain terms. The WIT types stay inside this
//! crate.

use qcc_domain::{
    AgentCommand, AgentSkill, ApprovalOutcome, BegunComment, ChangeScope, CommandInfo,
    CommentAuthor, CommentId, CommentOutcome, CommentTarget, DeliverMode, DiffSide,
    EnvironmentChanges, EnvironmentFetch, EnvironmentInfo, InteractionResolution, LineComment,
    McpServer, ModelInfo, MovedFile, NativeMemory, NativeMemoryReport, PermissionMode,
    PostedComment, ProjectKey, ProviderId, ProviderInfo, RateLimits, ReviewApproval, ReviewDetail,
    ReviewDiscussion, ReviewDiscussions, ReviewList, ReviewScope, ReviewSourceInfo, SettingField,
    SkillInfo, SkillRef, SubmissionOutcome, SubmittedComment, Thread, ThreadId, ThreadState,
    TranscriptEntry, TurnStatus, UiViewInfo, UserInput,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Contribution {
    Provider(ProviderInfo),
    Environment(EnvironmentInfo),
    UiView(UiViewInfo),
    /// The plugin draws timeline items of this extension kind.
    UiItem(String),
    Command(CommandInfo),
    Skill(SkillInfo),
    Setting(SettingField),
    ReviewSource(ReviewSourceInfo),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionStart {
    pub thread: ThreadId,
    pub cwd: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Provider session handle from an earlier start of this thread.
    pub resume: Option<String>,
    /// Fork `resume` from this point instead of continuing it.
    pub fork_at: Option<String>,
    pub prompt: Option<UserInput>,
    /// Absent: the agent's own configuration decides.
    pub permission_mode: Option<PermissionMode>,
    pub env: Vec<(String, String)>,
    pub skills: Vec<SkillRef>,
    /// Other folders of the thread's project.
    pub extra_dirs: Vec<String>,
    /// MCP servers to add to the agent's own: those of qcc the thread wants.
    pub mcp_servers: Vec<McpServer>,
    /// Keep the agent's own memory on; false only for a `switchable` provider while
    /// a plugin keeps the agents' memory in its place.
    pub native_memory: bool,
    /// What plugins add to the session, one text each.
    pub context: Vec<String>,
}

/// A session is about to start: what plugins with `session_context` are asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionOpening {
    pub thread: ThreadId,
    pub provider: ProviderId,
    pub cwd: String,
    pub project: Option<ProjectKey>,
    pub native_memory: NativeMemory,
}

/// What a plugin with the `transcription` permission is asked. Recordings and
/// recognizers go by the ids the daemon and the plugin gave them.
#[derive(Clone, PartialEq, Eq)]
pub enum TranscriptionRequest {
    /// Answered with [`Outcome::Recognizers`].
    Recognizers,
    /// Answered with [`Outcome::Transcript`].
    Transcribe {
        recognizer: String,
        audio: Vec<u8>,
        /// Parameters included: `audio/webm;codecs=opus`.
        mime: String,
        hint: Option<String>,
    },
    Open {
        recording: u64,
        recognizer: String,
    },
    /// Posted: nobody waits for the answer.
    Audio {
        recording: u64,
        /// 16 kHz mono, 16-bit little-endian.
        pcm: Vec<u8>,
    },
    /// Answered with [`Outcome::Transcript`].
    Finish(u64),
    /// Posted.
    Cancel(u64),
    /// Answered with [`Outcome::Done`] once the recognizer can be used.
    Install(String),
    StopInstall(String),
    Uninstall(String),
}

impl std::fmt::Debug for TranscriptionRequest {
    // The user's voice does not belong in a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Recognizers => f.write_str("Recognizers"),
            Self::Transcribe { audio, mime, .. } => f
                .debug_struct("Transcribe")
                .field("bytes", &audio.len())
                .field("mime", mime)
                .finish_non_exhaustive(),
            Self::Open { recording, recognizer } => f
                .debug_struct("Open")
                .field("recording", recording)
                .field("recognizer", recognizer)
                .finish(),
            Self::Audio { recording, pcm } => f
                .debug_struct("Audio")
                .field("recording", recording)
                .field("bytes", &pcm.len())
                .finish(),
            Self::Finish(recording) => f.debug_tuple("Finish").field(recording).finish(),
            Self::Cancel(recording) => f.debug_tuple("Cancel").field(recording).finish(),
            Self::Install(id) => f.debug_tuple("Install").field(id).finish(),
            Self::StopInstall(id) => f.debug_tuple("StopInstall").field(id).finish(),
            Self::Uninstall(id) => f.debug_tuple("Uninstall").field(id).finish(),
        }
    }
}

/// What a plugin with the `reviews` permission is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewRequest {
    /// Answered with [`Outcome::ReviewList`].
    List {
        scope: ReviewScope,
        /// The user asked to look again.
        fresh: bool,
    },
    /// Answered with [`Outcome::ReviewDetail`].
    Get { id: String },
    /// Answered with [`Outcome::ReviewFound`].
    Find { url: String },
    /// Answered with [`Outcome::ReviewStates`].
    States { ids: Vec<String> },
    /// Answered with [`Outcome::ReviewComment`]. An error means that nothing was sent.
    Comment {
        id: String,
        /// The commit the user reads.
        head: String,
        text: String,
        target: CommentTarget,
    },
    /// Answered with [`Outcome::ReviewCommentFound`].
    FindComment {
        id: String,
        text: String,
        /// Milliseconds since the Unix epoch.
        since: u64,
        /// Ids of the comments that are known to be others.
        known: Vec<String>,
    },
    /// Answered with [`Outcome::ReviewBegun`].
    Begun { id: String },
    /// Answered with [`Outcome::ReviewSubmitted`]. An error means that nothing was sent.
    Submit {
        id: String,
        /// The commit the user reads.
        head: String,
        comments: Vec<SubmittedComment>,
        /// As the user saw them.
        begun: Vec<BegunComment>,
        approve: bool,
    },
    /// Answered with [`Outcome::ReviewApproval`].
    Approval { id: String },
    /// Answered with [`Outcome::ReviewApproved`].
    Approve {
        id: String,
        /// The commit the user reads.
        head: String,
    },
    /// Answered with [`Outcome::ReviewApproved`].
    TakeBackApproval { id: String },
    /// Answered with [`Outcome::ReviewDiscussions`].
    Discussions { id: String },
    /// Answered with [`Outcome::ReviewDiscussion`], as it is then.
    Resolve { id: String, discussion: String, resolved: bool },
    /// Answered with [`Outcome::ReviewLinesUrl`].
    LinesUrl { id: String, commit: String, path: String, first: u32, last: u32 },
}

/// One way of a plugin to turn speech into text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recognizer {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Recordings stay on this computer.
    pub local: bool,
    /// It takes the sound while the user speaks.
    pub live: bool,
    /// In bytes, when it has to be installed to be used.
    pub size: Option<u64>,
    pub state: RecognizerState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecognizerState {
    Ready,
    /// Why not, in a sentence for the user.
    Unavailable(String),
    NotInstalled {
        /// Bytes an earlier try left.
        done: u64,
        error: Option<String>,
    },
    Installing {
        done: u64,
    },
}

/// What a plugin tells about its recognizers by itself (`transcription` import).
#[derive(Clone, PartialEq, Eq)]
pub enum TranscriptionNews {
    Live { recording: u64, text: LiveText },
    Changed,
}

/// What is recognized of a recording that goes on.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct LiveText {
    pub committed: String,
    /// May still change.
    pub draft: String,
    pub stage: LiveStage,
}

/// How the recognizer of a recording that goes on is doing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum LiveStage {
    Starting,
    #[default]
    Hearing,
    /// It broke off and is started once more, with all it had heard.
    Restarting,
    /// No more text comes before the recording is over, and why.
    Stopped(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderRequest {
    Start(Box<SessionStart>),
    Input {
        thread: ThreadId,
        input: UserInput,
    },
    /// Input for the running turn; only for providers that declared `steer`.
    Steer {
        thread: ThreadId,
        input: UserInput,
    },
    Interrupt {
        thread: ThreadId,
    },
    Stop {
        thread: ThreadId,
    },
    /// The qcc MCP servers the running session should have now, replacing those it
    /// got. Only for providers that declared `mcp_live`.
    SetMcpServers {
        thread: ThreadId,
        servers: Vec<McpServer>,
    },
    /// Stop one task the agent runs; only for one it reported as `can_stop`.
    StopTask {
        thread: ThreadId,
        task: String,
    },
    ResolveInteraction {
        thread: ThreadId,
        request_id: String,
        resolution: InteractionResolution,
    },
    ListModels,
    /// The skills the agent finds by itself; in a thread's working directory, when
    /// one is given, so that the project's own skills are among them.
    ListSkills {
        cwd: Option<String>,
    },
    /// The slash commands the agent runs from a message; in a thread's working
    /// directory, when one is given. Only for providers that declared `list_commands`.
    ListCommands {
        cwd: Option<String>,
    },
    /// The account's usage limits now. Only for providers that declared `rate_limits`.
    ReadRateLimits,
    /// What the agent keeps in its own memory. Only for providers that declared
    /// `read_native_memory`; answered with [`Outcome::NativeMemory`].
    ReadNativeMemory,
    /// The folders the user worked in with the agent. Only for providers that
    /// declared `list_folders`, of a plugin with the `agent_folders` permission;
    /// answered with [`Outcome::Folders`].
    ListFolders,
    /// Only for providers that declared `compact`, while no turn runs.
    Compact {
        thread: ThreadId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentRequest {
    Prepare {
        thread: ThreadId,
        source_dir: String,
        /// A directory set aside for the plugin's environments.
        root: String,
        base: Option<String>,
        /// Take the uncommitted work of `source_dir` along into the new directory.
        carry_changes: bool,
        /// Where the user asked the directory to be, instead of inside `root`.
        dir: Option<String>,
        branch: Option<String>,
        /// `branch` may exist already.
        reuse_branch: bool,
        /// A checkpoint of this environment to start the files from.
        checkpoint: Option<String>,
        /// Commits to get from a remote and start from; only for an environment that
        /// declared `fetches`.
        fetch: Option<EnvironmentFetch>,
    },
    Remove {
        thread: ThreadId,
        cwd: String,
        force: bool,
    },
    Changes {
        thread: ThreadId,
        cwd: String,
        /// `cwd` is the thread's own directory, not one of the plugin's environments.
        inspect: bool,
        scope: ChangeScope,
        /// A file that moved as one, not as one deleted and one added.
        renames: bool,
    },
    Diff {
        thread: ThreadId,
        cwd: String,
        /// `cwd` is the thread's own directory, not one of the plugin's environments.
        inspect: bool,
        /// Only these files; every file when empty.
        paths: Vec<String>,
        /// Those of `paths` that moved.
        moved: Vec<MovedFile>,
        scope: ChangeScope,
        /// Whole files as context, not a few lines around each change.
        full: bool,
    },
    /// Answered with [`Outcome::EnvironmentDelivered`].
    Deliver {
        thread: ThreadId,
        cwd: String,
        mode: DeliverMode,
    },
    /// Answered with [`Outcome::CheckpointSaved`].
    Checkpoint {
        thread: ThreadId,
        cwd: String,
        /// `cwd` is the thread's own directory, not one of the plugin's environments.
        inspect: bool,
    },
    /// Answered with [`Outcome::FilesRestored`].
    Restore {
        thread: ThreadId,
        cwd: String,
        /// `cwd` is the thread's own directory, not one of the plugin's environments.
        inspect: bool,
        checkpoint: String,
        /// Only tell what would change.
        dry_run: bool,
    },
    /// Answered with [`Outcome::EnvironmentUpdated`].
    Update {
        thread: ThreadId,
        cwd: String,
        fetch: EnvironmentFetch,
        /// Files to tell whether their changes are still the same.
        paths: Vec<String>,
    },
    /// This and the next two only for an environment that declared `clones`. Answered
    /// with [`Outcome::Done`].
    Clone {
        /// Empty, and made for it.
        dir: String,
        addresses: Vec<String>,
        http_server: Option<String>,
    },
    /// Fails the [`Self::Clone`] into `dir`.
    StopClone {
        dir: String,
    },
    /// Refused when the clone in `dir` holds something that would be lost with it.
    CheckClone {
        dir: String,
    },
}

/// A request to draw. Each is answered with [`Outcome::UiTree`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiRequest {
    Render {
        view: String,
        thread: Option<ThreadId>,
    },
    Action {
        view: String,
        thread: Option<ThreadId>,
        action: String,
        value: Option<String>,
    },
    RenderItem {
        kind: String,
        /// The item's payload, as JSON.
        payload: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginRequest {
    Provider {
        provider: ProviderId,
        request: ProviderRequest,
    },
    Environment {
        environment: String,
        request: EnvironmentRequest,
    },
    Ui(UiRequest),
    /// Answered with [`Outcome::CommandResult`].
    Command {
        command: String,
        thread: Option<ThreadId>,
        args: Vec<(String, String)>,
        /// The thread whose agent ran it, for any command.
        caller: Option<ThreadId>,
        /// The working directory of whoever ran it.
        cwd: Option<String>,
    },
    /// Answered with [`Outcome::SessionContext`]; only for plugins with the
    /// `session_context` permission.
    SessionOpening(Box<SessionOpening>),
    /// Only for plugins with the `transcription` permission.
    Transcription(TranscriptionRequest),
    /// Only for plugins with the `reviews` permission.
    Review(ReviewRequest),
    /// A watched thread settled. Nobody waits for the answer; see
    /// [`crate::PluginHandle::post`].
    ThreadSettled(Box<SettledThread>),
    /// A thread changed. Only for plugins with the `thread-events` permission; posted
    /// like [`PluginRequest::ThreadSettled`].
    ThreadChanged(Box<ThreadChange>),
    /// The plugin's settings, by id, defaults filled in. Posted like
    /// [`PluginRequest::ThreadSettled`].
    Settings(Vec<(String, String)>),
    /// A turn of some thread ended; for plugins with the `turn_events` permission.
    /// Posted like [`PluginRequest::ThreadSettled`].
    TurnEnded {
        summary: Box<ThreadSummary>,
        status: TurnStatus,
    },
    /// The answer to a [`ThreadsCall::Diff`]. Posted like
    /// [`PluginRequest::ThreadSettled`].
    ThreadDiff {
        request: u64,
        thread: ThreadId,
        answer: Result<(String, bool), String>,
    },
    /// The comments on a thread's changes; for plugins with the `comments`
    /// permission. Posted like [`PluginRequest::ThreadSettled`].
    CommentsChanged(ThreadId),
    /// The answer to a [`ThreadsCall::Changes`]. Posted like
    /// [`PluginRequest::ThreadSettled`].
    ThreadChanges {
        request: u64,
        thread: ThreadId,
        answer: Result<EnvironmentChanges, String>,
    },
    /// The answer to a [`ThreadsCall::Models`]. Posted like
    /// [`PluginRequest::ThreadSettled`].
    ProviderModels {
        request: u64,
        provider: ProviderId,
        answer: Result<Vec<ModelInfo>, String>,
    },
    /// The answer to a [`ThreadsCall::ReadNativeMemory`]. Posted like
    /// [`PluginRequest::ThreadSettled`].
    NativeMemoryRead {
        request: u64,
        provider: ProviderId,
        answer: Result<NativeMemoryReport, String>,
    },
}

/// A thread as plugins see it: the projection and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadSummary {
    pub thread: Thread,
    pub state: ThreadState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettledThread {
    pub summary: ThreadSummary,
    pub last_message: Option<String>,
}

/// What happened to a thread since a plugin last heard of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadChange {
    pub summary: ThreadSummary,
    /// Absent for a thread new since then.
    pub previous: Option<ThreadState>,
    /// A turn ended since then; `summary.thread.last_turn_status` says how.
    pub turn_ended: bool,
    /// The agent's latest message, for a thread that is not working.
    pub last_message: Option<String>,
    /// What a waiting agent asks: the title of its oldest approval or question.
    pub request: Option<String>,
}

/// Something a plugin asks to show the user (`notifications` import).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub title: String,
    pub body: String,
    pub thread: Option<ThreadId>,
    /// Not worth showing while the user looks at `thread` in a focused window.
    pub quiet_when_shown: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadsCall {
    Spawn(SpawnThread),
    Send {
        thread: ThreadId,
        text: String,
    },
    Get(ThreadId),
    Transcript(ThreadId),
    Watch(ThreadId),
    /// Ask for the thread's diff; the answer is posted as
    /// [`PluginRequest::ThreadDiff`] with `request`, which the host picks.
    Diff {
        thread: ThreadId,
        request: u64,
    },
    /// Ask for the files the thread changed; answered like [`ThreadsCall::Diff`],
    /// with [`PluginRequest::ThreadChanges`].
    Changes {
        thread: ThreadId,
        request: u64,
    },
    SetSkill {
        thread: ThreadId,
        skill: String,
        enabled: bool,
    },
    Providers,
    /// Ask for a provider's models; the answer is posted as
    /// [`PluginRequest::ProviderModels`] with `request`, which the host picks.
    Models {
        provider: ProviderId,
        refresh: bool,
        request: u64,
    },
    /// The `views` import, which needs no permission: the plugin's own view shows
    /// something else now.
    RefreshView {
        view: String,
        thread: Option<ThreadId>,
    },
    /// The `comments` import, checked against the `comments` permission instead.
    AddComment(NewComment),
    /// The `comments` import: the thread's comments, resolved ones if asked for.
    ListComments {
        thread: ThreadId,
        include_resolved: bool,
    },
    /// The `comments` import: resolve or reopen comments the plugin left.
    ResolveComments {
        ids: Vec<CommentId>,
        resolution: Option<String>,
        reopen: bool,
    },
    /// The `comments` import, which needs `threads` too: hand comments to the agent.
    SendComments {
        thread: ThreadId,
        ids: Vec<CommentId>,
        text: String,
    },
    /// The `files` import, checked against the `files` permission: a file's text.
    ReadFile {
        root: FileRoot,
        path: String,
    },
    /// The `files` import: the names in a folder.
    ListFiles {
        root: FileRoot,
        dir: String,
    },
    /// The `files` import: the start of a file, up to `max_bytes`.
    FileHead {
        root: FileRoot,
        path: String,
        max_bytes: u32,
    },
    /// The `files` import: the entries of a folder, with when each was written.
    ListEntries {
        root: FileRoot,
        dir: String,
    },
    /// The `files` import: the names in one table of a JSON or TOML file.
    ObjectKeys {
        root: FileRoot,
        path: String,
        table: Option<String>,
    },
    /// The `own-files` import, checked against the `own-files` permission: replace a
    /// file of the plugin's own folder. Answered with its absolute path.
    WriteFile {
        path: String,
        content: String,
    },
    /// The `agent-memory` import, checked against the `read-native-memory`
    /// permission: the providers that read their agent's memory.
    NativeMemoryProviders,
    /// The `agent-memory` import: ask a provider to read its agent's memory; the
    /// answer is posted as [`PluginRequest::NativeMemoryRead`] with `request`.
    ReadNativeMemory {
        provider: ProviderId,
        request: u64,
    },
    /// The `secrets` import, its name already checked against the permission: a
    /// secret's value, looked up for the thread's project when a thread is named.
    Secret {
        name: String,
        thread: Option<ThreadId>,
    },
    /// The `project-keys` import, checked against its permission: what a folder
    /// belongs to.
    ProjectKey(KeyOf),
}

/// Whose project key the `project-keys` import asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyOf {
    Dir(String),
    Thread(ThreadId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRoot {
    Thread(ThreadId),
    Own,
    /// A folder some thread works in, by its path; any other is refused.
    WorkingDir(String),
    /// The user's home folder. The host lets only the folders the plugin's
    /// `home-files` permission names through.
    Home,
}

/// One entry of a folder, as `files.entries` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub is_dir: bool,
    /// When it was last written, in milliseconds since the Unix epoch.
    pub modified: u64,
}

/// A comment a plugin leaves. Its author's `plugin` is the caller, whatever the
/// plugin says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewComment {
    pub thread: ThreadId,
    pub path: String,
    pub line: u32,
    pub side: DiffSide,
    pub quote: Option<String>,
    pub text: String,
    pub author: CommentAuthor,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnThread {
    pub provider: ProviderId,
    /// Absent: a directory of the plugin's own.
    pub cwd: Option<String>,
    pub prompt: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub parent: Option<ThreadId>,
    pub environment: Option<String>,
    pub base: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    pub skills_enabled: Vec<String>,
    pub skills_disabled: Vec<String>,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadsAnswer {
    Done,
    Thread(Box<ThreadSummary>),
    Transcript(Vec<TranscriptEntry>),
    Providers(Vec<ProviderInfo>),
    Comment(Box<LineComment>),
    Comments(Vec<LineComment>),
    /// A file's text; `None` when there is no such file.
    File(Option<String>),
    Names(Vec<String>),
    Entries(Vec<FileEntry>),
    /// The keys of a table; `None` when there is no such file.
    Keys(Option<Vec<String>>),
    /// `None` when there is no such secret.
    Secret(Option<SecretValue>),
    ProjectKey(ProjectKey),
}

/// A secret's value on its way to a plugin. Its `Debug` leaves the value out, so
/// that logging a call or an answer never shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretValue(String);

impl SecretValue {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(self) -> String {
        self.0
    }
}

impl std::fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretValue(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    SessionStarted {
        provider_session: Option<String>,
    },
    Models(Vec<ModelInfo>),
    Skills(Vec<AgentSkill>),
    Commands(Vec<AgentCommand>),
    RateLimits(RateLimits),
    EnvironmentReady {
        cwd: String,
    },
    EnvironmentChanges(EnvironmentChanges),
    EnvironmentDiff {
        diff: String,
        truncated: bool,
    },
    /// What bringing the work back did, in a sentence.
    EnvironmentDelivered(String),
    /// The id of the checkpoint saved.
    CheckpointSaved(String),
    /// What restoring a checkpoint changed, or would change.
    FilesRestored(Vec<qcc_domain::ChangedFile>),
    EnvironmentUpdated {
        /// What the changes are measured against now.
        base: Option<String>,
        /// The files asked about whose changes are the same as they were.
        unchanged: Vec<String>,
    },
    /// A tree of UI nodes, as the JSON the plugin wrote.
    UiTree(String),
    CommandResult {
        message: String,
        thread: Option<ThreadId>,
        /// JSON text, as the plugin wrote it.
        data: Option<String>,
    },
    /// What a plugin adds to a session that starts.
    SessionContext {
        text: Option<String>,
        /// The plugin keeps the agents' memory in their place.
        replaces_memory: bool,
    },
    NativeMemory(NativeMemoryReport),
    Folders(Vec<qcc_domain::AgentFolder>),
    Recognizers(Vec<Recognizer>),
    /// The text of a recording; empty when nothing was said.
    Transcript(String),
    ReviewList(ReviewList),
    ReviewDetail(Box<ReviewDetail>),
    /// The id of the review a link points to, if it is a link to one.
    ReviewFound(Option<String>),
    /// How the reviews asked about stand, by id; those not told of for sure are missing.
    ReviewStates(Vec<(String, qcc_domain::ReviewState)>),
    ReviewComment(CommentOutcome),
    ReviewCommentFound(Option<PostedComment>),
    ReviewBegun(Vec<BegunComment>),
    ReviewSubmitted(SubmissionOutcome),
    ReviewApproval(ReviewApproval),
    ReviewApproved(ApprovalOutcome),
    ReviewDiscussions(ReviewDiscussions),
    ReviewDiscussion(Box<ReviewDiscussion>),
    /// Where lines of a file are read, if the code host has a page for them.
    ReviewLinesUrl(Option<String>),
}
