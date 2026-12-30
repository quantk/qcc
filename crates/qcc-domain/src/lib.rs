//! IO-free domain types of qcc.
//!
//! Two vocabularies live here:
//!
//! * [`delta`] — the narrow grammar a provider bridge speaks. A bridge parses its agent's
//!   dialect into semantic deltas and knows nothing about the timeline.
//! * [`event`] — the canonical timeline. Only the core's delta assembler constructs
//!   [`ThreadEvent`]s: it mints ids and owns ordering and lifecycle.
//!
//! This crate depends on neither an async runtime nor the plugin host.

pub mod attachment;
pub mod automation;
pub mod comment;
pub mod context;
pub mod delta;
pub mod event;
pub mod fork;
pub mod ids;
pub mod interaction;
pub mod item;
pub mod limits;
pub mod media;
pub mod native_memory;
pub mod prereview;
pub mod project;
pub mod provider;
pub mod remote;
pub mod review;
pub mod review_check;
pub mod review_comment;
pub mod review_discussion;
pub mod review_submission;
pub mod secret;
pub mod stats;
pub mod thread;
pub mod usage;
pub mod wait;

pub use attachment::{Attachment, guess_mime, is_image_mime};
pub use automation::{
    Automation, AutomationOutcome, AutomationOverlap, AutomationRun, AutomationSpec,
    AutomationThreadMode, AutomationTrigger,
};
pub use comment::{CommentAuthor, DiffSide, LineComment};
pub use context::{ContextCategory, ContextEntry, ContextKind, ContextUsage};
pub use delta::{Compaction, Delta, ItemKey, TextChannel};
pub use event::{EventPayload, InputOrigin, RestoredFiles, ThreadEvent, UserInput};
pub use fork::{
    HasSeq, History, TurnCheckpoint, TurnRecord, UndoableRewind, fork_blocker, history,
    mark_rewound, rewind_blocker, turns, undone_rewinds,
};
pub use ids::{
    AutomationId, CommentId, InteractionId, ItemId, ProjectId, ProviderId, ThreadId, TurnId,
};
pub use interaction::{
    InteractionOption, InteractionRequest, InteractionResolution, OptionKind, Question,
    QuestionAnswer, QuestionOption,
};
pub use item::{
    CutOutput, Item, ItemShape, ItemStatus, ItemTask, LiveOutput, SubAgent, Todo, TodoStatus,
};
pub use limits::{LimitStatus, LimitWindow, ProviderLimits, RateLimits};
pub use media::{is_played_mime, media_mime};
pub use native_memory::{MemoryKind, NativeMemoryItem, NativeMemoryReport, NativeMemorySkip};
pub use prereview::{
    Finding, PrereviewReport, PrereviewRun, PrereviewState, Severity, ThreadPrereview, Touched,
};
pub use project::{
    ICON_EMOJI_MAX, ICON_NAME_MAX, IconColor, Project, ProjectIcon, ProjectKey, is_icon_name,
    project_of,
};
pub use provider::{
    AgentCommand, AgentFolder, AgentProgram, AgentSkill, ChangeKind, ChangeScope, ChangedFile,
    CommandInfo, CommandParam, DeliverMode, EnvironmentChanges, EnvironmentInfo, ForkSupport,
    McpServer, McpServerStatus, McpState, McpTransport, ModelInfo, MovedFile, NativeMemory,
    PermissionMode, ProviderCapabilities, ProviderInfo, Record, Revision, SettingColumn,
    SettingColumnKind, SettingField, SettingKind, SkillInfo, SkillOrigin, SkillRef, UiPlacement,
    UiScope, UiViewInfo, plausible_icon, records,
};
pub use review::{
    AskedFinding, CodePlace, EnvironmentFetch, QuotedLine, ReviewAnswers, ReviewApprovals,
    ReviewChecks, ReviewDetail, ReviewEnded, ReviewFile, ReviewList, ReviewProblem,
    ReviewProblemKind, ReviewScope, ReviewServer, ReviewSourceInfo, ReviewStanding, ReviewState,
    ReviewSummary, ReviewVerdict, ThreadQuestion, ThreadReview,
};
pub use review_check::{
    CheckRun, CheckStep, CheckTask, CheckVerdict, ReviewChecked, SearchedCode, ThreadCheck,
};
pub use review_comment::{
    CommentLink, CommentOutcome, CommentProblem, CommentProblemKind, CommentState, CommentSubject,
    CommentTarget, CommentWriting, DiffLine, PostedComment, ReviewComment,
};
pub use review_discussion::{
    ClosedThread, DiscussionNote, DiscussionPlace, DiscussionResolution, KeptDiscussion,
    KeptDiscussions, OwnSeverity, ReviewDiscussion, ReviewDiscussions, SeenThread,
};
pub use review_submission::{
    ApprovalOutcome, BegunComment, ReviewApproval, ReviewSubmission, SubmissionOutcome,
    SubmissionProblem, SubmissionProblemKind, SubmissionState, Submitted, SubmittedComment,
};
pub use secret::{
    REDACT_MIN_LEN, Redactor, SECRET_DECLINED, SECRET_NAME_MAX, SECRET_STORED, SecretBackend,
    SecretBackendKind, SecretInfo, SecretScope, StreamRedactor, check_secret_name,
};
pub use stats::{ToolBucket, ToolKind, ToolUse};
pub use thread::{
    ActivityKind, EnvironmentState, ForkOrigin, PendingInteraction, PendingResume, Role, Thread,
    ThreadActivity, ThreadEnvironment, ThreadState, ThreadStatus, TranscriptEntry, TurnStatus,
};
pub use usage::{ThreadUsage, TokenUsage, UsageBucket, UsageSnapshot};
pub use wait::{AgentWait, StoppedTask, WaitKind, WaitReport};
