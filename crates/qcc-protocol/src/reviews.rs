//! Changes that wait for the user's review on code hosts, listed by plugins
//! (permission `reviews`), and the threads opened to review them.

use qcc_domain::{
    ApprovalOutcome, BegunComment, CodePlace, CommentLink, CommentTarget, KeptDiscussions,
    ProviderId, ReviewApproval, ReviewDetail, ReviewServer, ReviewSourceInfo, ReviewState,
    ReviewSummary, Severity, Thread, ThreadId,
};
use serde::{Deserialize, Serialize};

use crate::Method;
use crate::methods::ThreadResult;

method!(
    /// The changes to review, from every plugin that lists them, asked all at once.
    /// One that fails, or one of its servers, is told in its entry; the others'
    /// reviews are there all the same.
    ReviewList, "review.list", ReviewListParams => ReviewListResult
);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ReviewListScope {
    /// Those the user is asked to review and those they opened.
    #[default]
    InvolvingMe,
    /// Every open one of the repositories in the user's qcc projects and of those cloned
    /// for reviews.
    InProjects,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewListParams {
    #[serde(default)]
    pub scope: ReviewListScope,
    /// Look again now instead of taking an answer some minutes old.
    #[serde(default)]
    pub fresh: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewListResult {
    /// In the order of the plugins' ids.
    pub sources: Vec<ReviewSource>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSource {
    pub plugin: String,
    pub info: ReviewSourceInfo,
    /// The plugin did not answer: why. What it knew before is not here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub servers: Vec<ReviewServer>,
    pub reviews: Vec<ReviewSummary>,
}

method!(
    /// Everything about one change to review, as its server tells it now.
    ReviewGet, "review.get", ReviewRef => ReviewGetResult
);

/// A review as its plugin knows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewRef {
    pub plugin: String,
    /// `ReviewSummary::id`.
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewGetResult {
    pub review: ReviewDetail,
    pub repository: ReviewRepository,
}

/// Where the directory of a review would be made from, if it were started now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ReviewRepository {
    /// The folder of a qcc project has it.
    Project { dir: String },
    /// It was cloned for a review before, or is being cloned for one.
    Cloned { dir: String },
    /// It is cloned first, into a folder of its own in `dir`.
    ToClone { dir: String },
    /// The review cannot be started: why, and what to do about it.
    Missing { reason: String },
}

method!(
    /// The review a link points to, by the plugin that serves its address.
    ReviewFind, "review.find", ReviewFindParams => ReviewFindResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewFindParams {
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewFindResult {
    /// Absent: no plugin knows the link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<ReviewRef>,
}

method!(
    /// Open a change to review: a thread in a directory of its own that holds the
    /// change, made from the project folder with its repository, whose checkout stays as
    /// it is, or from a clone qcc makes for reviews when no project has it
    /// (`ReviewRepository`). No agent is started: that happens with the first message.
    /// Returns once the thread exists; the clone and the directory follow
    /// (`Thread::environment`). A change that has
    /// such a thread already is not opened twice: that thread is returned, and if its
    /// directory could not be made, that is tried again.
    ReviewStart, "review.start", ReviewStartParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewStartParams {
    pub plugin: String,
    pub id: String,
    /// The agent of the thread, once it is written to, and of the questions about the
    /// change. `thread.set_agent` changes it, and its model and effort.
    pub provider: ProviderId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Have the change looked through (`review.prereview`) as soon as its directory is
    /// there. Without it no agent is started, also when an earlier try to open the review
    /// asked for that.
    #[serde(default)]
    pub prereview: bool,
}

method!(
    /// Have the review's agent look through the change and report what it finds, by the
    /// prompt the settings give (`ReviewSettings::prompt`) and in their permission mode. It
    /// is a turn of the review's own conversation, started afresh, so that questions asked
    /// later go on from it; `thread.stop` stops it. Returns once it is on its way; how it
    /// goes is told by `Thread::prereview` and the thread's own state. Refused
    /// (`THREAD_BUSY`) while the thread's agent works.
    ReviewPrereview, "review.prereview", ReviewPrereviewParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewPrereviewParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    /// Have the agent only give its last answer again in a form qcc can read, in the same
    /// conversation. For an answer that was not read (`PrereviewState::Unread`).
    #[serde(default)]
    pub reformat: bool,
}

method!(
    /// Put a finding of the pre-review aside, or take it back.
    ReviewSetFindingDismissed, "review.set_finding_dismissed",
    ReviewSetFindingDismissedParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSetFindingDismissedParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    /// `Finding::id`.
    pub finding: String,
    pub dismissed: bool,
}

method!(
    /// Choose by their severity which threads are shown.
    ReviewSetFindingsHidden, "review.set_findings_hidden",
    ReviewSetFindingsHiddenParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSetFindingsHiddenParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    /// All of them; `severities` stay for when they are shown again.
    pub hidden: bool,
    /// Those as serious as these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub severities: Vec<Severity>,
}

method!(
    /// Mark a file of a review as viewed, or take the mark back.
    ReviewSetViewed, "review.set_viewed", ReviewSetViewedParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSetViewedParams {
    pub thread_id: ThreadId,
    /// As `thread.changes` names it.
    pub path: String,
    pub viewed: bool,
}

method!(
    /// Take a review on to the newest commit of its change: the commits are fetched and
    /// the thread's directory moves to them. Files whose changes stayed the same keep
    /// their viewed mark. Answered when it is done. Refused, with the review as it was,
    /// while an agent answers in the directory (`THREAD_BUSY`), when something there is not
    /// committed, and when the commits cannot be got. A review that is up to date stays.
    ReviewUpdate, "review.update", ReviewUpdateParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewUpdateParams {
    /// The review's thread.
    pub thread_id: ThreadId,
}

method!(
    /// Ask the review's agent about some lines of the change, or about all of it. The
    /// question is a hidden thread under the review's (`Thread::question`), in the same
    /// directory and in the permission mode the settings give reviews
    /// (`ReviewSettings::permission_mode`); the answer comes as that thread's
    /// conversation, and `thread.send` asks further. It starts from the end of the
    /// review's own conversation where there is one and the agent can fork it. Several
    /// questions may be asked at once.
    ReviewAsk, "review.ask", ReviewAskParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewAskParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    pub text: String,
    /// Absent: about the whole change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<CodePlace>,
    /// The finding of the pre-review it is about, by `Finding::id`: the agent is told it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finding: Option<String>,
    /// The discussion on the code host it is about, by `ReviewDiscussion::id`: the agent is
    /// told what was said there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discussion: Option<String>,
    /// The comment the user began by themselves it is about, by `ReviewComment::id`: the agent
    /// is told its lines and how it reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// How serious the user says the thread is, as with `review.set_severity`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
}

method!(
    /// Put the answer to a question away as understood, or take that back.
    ReviewSetQuestionDone, "review.set_question_done", ReviewSetQuestionDoneParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSetQuestionDoneParams {
    /// The question's thread.
    pub thread_id: ThreadId,
    pub done: bool,
}

method!(
    /// Delete a question, stopping its agent if it is still at work. Its thread is
    /// archived.
    ReviewDeleteQuestion, "review.delete_question", ReviewDeleteQuestionParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewDeleteQuestionParams {
    /// The question's thread.
    pub thread_id: ThreadId,
}

method!(
    /// Say something to the author of the change in a thread of the review: about a finding of
    /// the pre-review or a question, as an answer in a discussion, or in a comment the user
    /// began by themselves. It is a draft (`Thread::review_comments`): the one there is, or a
    /// new one. One put aside comes back with the text it had. Nothing is sent. What the
    /// comment is about is no longer put away, as saying something and passing over it exclude
    /// each other. In a discussion there may be one after another; a new one begins once the
    /// last is sent.
    ///
    /// No agent runs unless `write` or `answer` says so. It works in a hidden thread like
    /// those of questions; how far it is, that thread tells.
    ReviewDraftComment, "review.draft_comment", ReviewDraftCommentParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewDraftCommentParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    pub about: ReviewCommentAbout,
    /// Markdown, in the words of the user. Empty: the text the draft has. The one it had
    /// before can be taken back.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Have the agent write it: from the text, which is what the user wants said, or without
    /// one from the code and what was said in the thread. The text stays whatever comes of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub write: bool,
    /// Have the agent make the comment of its latest answer to this question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<ThreadId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ReviewCommentAbout {
    /// By `Finding::id`.
    Finding(String),
    /// The question's thread.
    Question(ThreadId),
    /// By `ReviewDiscussion::id`.
    Discussion(String),
    /// One the user began by themselves (`review.begin_comment`), by `ReviewComment::id`.
    Comment(String),
}

impl ReviewCommentAbout {
    /// What `KeptDiscussions` calls the thread by.
    pub fn key(&self) -> String {
        match self {
            Self::Finding(id) => format!("finding:{id}"),
            Self::Question(id) => format!("question:{id}"),
            Self::Discussion(id) => format!("discussion:{id}"),
            Self::Comment(id) => format!("comment:{id}"),
        }
    }
}

method!(
    /// Say something to the author of the change that nothing said before prompted: about
    /// these lines, or about all of it. It is a draft like any other (`Thread::review_comments`)
    /// and a thread of its own. No agent runs unless `write` says so. Nothing is sent.
    ReviewBeginComment, "review.begin_comment", ReviewBeginCommentParams => ReviewBeginCommentResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewBeginCommentParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    /// Absent: about the whole change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<CodePlace>,
    /// Markdown, in the words of the user. May be empty only if the agent is to write it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Have the agent write it: from `text`, which is what the user wants said, or without one
    /// from the code. The words of the user stay whatever comes of that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub write: bool,
    /// How serious the user says the thread is, as with `review.set_severity`. It is not in the
    /// comment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewBeginCommentResult {
    /// The review's thread.
    pub thread: Thread,
    /// `ReviewComment::id` of the one begun.
    pub comment: String,
}

/// A comment of a review, by `ReviewComment::id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewCommentRef {
    /// The review's thread.
    pub thread_id: ThreadId,
    pub comment: String,
}

method!(
    /// Take back the wish to say it. The text stays, for `review.draft_comment` to bring
    /// back.
    ReviewPutCommentAside, "review.put_comment_aside", ReviewCommentRef => ThreadResult
);

method!(
    /// Have the agent write the draft another way. To try again is to ask for what
    /// `ReviewComment::writing` says once more.
    ReviewRewriteComment, "review.rewrite_comment", ReviewRewriteCommentParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewRewriteCommentParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    pub comment: String,
    /// What the user wants changed, in their words. Absent: to put the text it has into good
    /// words, or to write one if it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub how: Option<String>,
    /// As in `review.draft_comment`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<ThreadId>,
}

method!(
    /// Stop the agent that writes a draft. Without a text to go back to, the comment is
    /// put aside.
    ReviewStopComment, "review.stop_comment", ReviewCommentRef => ThreadResult
);

method!(
    /// Set the text of a draft. It wins over what the agent is writing, which is stopped.
    ReviewEditComment, "review.edit_comment", ReviewEditCommentParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewEditCommentParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    pub comment: String,
    /// Markdown.
    pub text: String,
}

method!(
    /// Take a draft back to the text it had before. The text it has now comes round again
    /// after the oldest one.
    ReviewRestoreComment, "review.restore_comment", ReviewRestoreCommentParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewRestoreCommentParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    pub comment: String,
    /// Back to what the user had typed (`ReviewComment::yours`), past all the agent made of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub yours: bool,
}

method!(
    /// Whether a link to its lines may go at the end of a draft that cannot stand under them.
    /// Taken away, it stays away until the user wants it back.
    ReviewLinkComment, "review.link_comment", ReviewLinkCommentParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewLinkCommentParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    pub comment: String,
    pub linked: bool,
}

method!(
    /// The address of lines of a file at a commit of the change on its code host.
    ReviewLinesUrl, "review.lines_url", ReviewLinesUrlParams => ReviewLinesUrlResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewLinesUrlParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    /// The commit the lines are numbered in.
    pub commit: String,
    pub path: String,
    pub first: u32,
    pub last: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewLinesUrlResult {
    /// Absent: the code host has no page for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

method!(
    /// Send a draft to the author, as the user, without asking again: `head`, `text` and
    /// `target` are what the user sees, and a draft or a review that is something else by
    /// now is not sent. Answered once it is on its way; what became of it is in
    /// `ReviewComment::state`. One that is on its way already is not sent twice.
    ReviewSendComment, "review.send_comment", ReviewSendCommentParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSendCommentParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    pub comment: String,
    /// `ThreadReview::head`.
    pub head: String,
    pub text: String,
    pub target: CommentTarget,
    /// What the user sees at the end of it, and goes out as its last line. Only for a comment
    /// that cannot stand under its lines and is not `unlinked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<CommentLink>,
}

method!(
    /// Look on the server for a comment that may have arrived (`unsure`). Answered when that
    /// is done; what came of it is in `ReviewComment::state`.
    ReviewCheckComment, "review.check_comment", ReviewCommentRef => ThreadResult
);

method!(
    /// What people say about the change on its code host, and which threads of the review the
    /// user has seen. Answered with what was read last, or with `fresh` once the code host
    /// was asked again; if that failed, `KeptDiscussions::problem` says why. A source without
    /// `ReviewSourceInfo::discusses` has no discussions, and nobody is asked about a review
    /// that is archived.
    ReviewDiscussionsGet, "review.discussions", ReviewDiscussionsParams => KeptDiscussions
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewDiscussionsParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    #[serde(default)]
    pub fresh: bool,
}

method!(
    /// Resolve a discussion on the code host as the user, who pressed the button, or open it
    /// again. Answered when it is done; refused in the code host's words.
    ReviewResolve, "review.resolve", ReviewResolveParams => KeptDiscussions
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewResolveParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    /// `ReviewDiscussion::id`.
    pub discussion: String,
    pub resolved: bool,
}

method!(
    /// The user looked at a thread of the review as it is now: what is there is no news.
    ReviewSee, "review.see", ReviewSeeParams => KeptDiscussions
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSeeParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    pub about: ReviewCommentAbout,
    /// Of what is said in it only this is in sight. Absent: all of it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<ReviewThreadPart>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ReviewThreadPart {
    /// What people say on the code host.
    Host,
    /// The conversation with the agent.
    Agent,
}

method!(
    /// The user says how serious a thread of the review is, open or closed. It stands over what
    /// an agent said, then and later. The code host is not told.
    ReviewSetSeverity, "review.set_severity", ReviewSetSeverityParams => KeptDiscussions
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSetSeverityParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    pub about: ReviewCommentAbout,
    /// Absent: it has none. What the agent says of a finding takes back what the user said: the
    /// thread goes by the agent again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
}

method!(
    /// Have an agent compare threads of the review with its code and say of each whether it
    /// still stands (`KeptDiscussions::checks`). It closes nothing and sends nothing. Without
    /// `about`, all open threads, after an update of the review to the newest commit; the
    /// commits nobody looked through are searched for new problems, which become findings.
    /// Answered as soon as it is begun: how far it is, is in `KeptDiscussions::check_runs`.
    ReviewCheck, "review.check", ReviewCheckParams => KeptDiscussions
);

method!(
    /// Stop such a check; what the agent said by then is kept. One that ended before it was
    /// done is forgotten.
    ReviewStopCheck, "review.stop_check", ReviewCheckParams => KeptDiscussions
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewCheckParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    /// Only this thread, at the commit the review is at, open or closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<ReviewCommentAbout>,
}

/// Notification to connections that watch threads: what `review.discussions` answers for this
/// review is something else now.
pub const REVIEW_DISCUSSIONS_CHANGED: &str = "review.discussions_changed";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewDiscussionsChangedNotification {
    pub subscription: u64,
    pub thread_id: ThreadId,
}

/// A review, by its thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewThread {
    pub thread_id: ThreadId,
}

method!(
    /// The comments the user began on the code host's own site and has not published: the
    /// code host publishes them along with those of `review.submit`. For a source with
    /// `ReviewSourceInfo::submits`.
    ReviewBegun, "review.begun", ReviewThread => ReviewBegunResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewBegunResult {
    pub comments: Vec<BegunComment>,
}

method!(
    /// Send drafts to the author together, as the user, who confirmed what they see: `head`,
    /// the texts, the targets and what they began on the code host. If any of it is something
    /// else by now, nothing is sent. With `approve` the change is approved of once every
    /// comment arrived. Answered once it is on its way; what became of it is in
    /// `Thread::review_submission` and `ReviewComment::state`. The same comments are not sent
    /// twice; others are refused (`THREAD_BUSY`) until these are through.
    ReviewSubmit, "review.submit", ReviewSubmitParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSubmitParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    /// `ThreadReview::head`.
    pub head: String,
    /// In the order they are sent.
    pub comments: Vec<ReviewSubmitComment>,
    /// As `review.begun` told them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub begun: Vec<BegunComment>,
    #[serde(default)]
    pub approve: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSubmitComment {
    /// `ReviewComment::id`.
    pub comment: String,
    pub text: String,
    pub target: CommentTarget,
    /// As in `review.send_comment`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<CommentLink>,
}

method!(
    /// Whether the user approves of the change and may, asked of the code host now. For a
    /// source with `ReviewSourceInfo::approves`.
    ReviewApprovalGet, "review.approval", ReviewThread => ReviewApproval
);

method!(
    /// Approve of the change as the user, who confirmed it. Answered when it is done.
    ReviewApprove, "review.approve", ReviewApproveParams => ReviewApproveResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewApproveParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    /// `ThreadReview::head`: no other commit is approved of.
    pub head: String,
}

method!(
    /// Take the user's approval of the change back. Answered when it is done.
    ReviewTakeBackApproval, "review.take_back_approval", ReviewThread => ReviewApproveResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewApproveResult {
    pub outcome: ApprovalOutcome,
    /// How it stands after that. Absent when the code host did not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<ReviewApproval>,
}

method!(
    /// Have an agent write the prompt of the pre-review (`ReviewSettings::prompt`), as `text`
    /// tells it. It is a hidden thread in an empty directory, in the strictest mode the agent
    /// has, without MCP servers and what plugins add to a session. Its answer is what the
    /// agent says last; `thread.send` asks further. The settings stay as they are.
    /// `review.end_prompt` ends it, as does an hour without work or a restart of the daemon.
    ReviewWritePrompt, "review.write_prompt", ReviewWritePromptParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewWritePromptParams {
    pub provider: ProviderId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The whole message to the agent.
    pub text: String,
}

method!(
    /// End a thread of `review.write_prompt`, stopping its agent if it is at work. It is
    /// archived. Nothing happens to one that ended before.
    ReviewEndPrompt, "review.end_prompt", ReviewEndPromptParams => crate::methods::Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewEndPromptParams {
    pub thread_id: ThreadId,
}

method!(
    /// Stop cloning the repository of a review that waits for it. The review stays, failed,
    /// and `review.start` tries again. Other reviews waiting for the same clone still get
    /// it. Nothing happens to a review that waits for no clone.
    ReviewStopClone, "review.stop_clone", ReviewStopCloneParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewStopCloneParams {
    /// The review's thread.
    pub thread_id: ThreadId,
}

method!(
    /// The repositories qcc cloned for reviews and the reviews that are over, with what
    /// becomes of each. Asks no server.
    ReviewClones, "review.clones", crate::methods::Empty => ReviewClonesResult
);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewClonesResult {
    /// By repository.
    pub clones: Vec<ReviewClone>,
    /// Started reviews whose change is merged or closed.
    pub ended: Vec<EndedReview>,
    /// What the clones take on the disk.
    pub bytes: u64,
    /// What `review.cleanup` would free, as far as is known without asking the servers.
    pub frees: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewClone {
    pub id: String,
    /// As its server names it: `shop/shop-api`.
    pub repository: String,
    /// The server: `gitlab.example.com`.
    pub host: String,
    /// The clone itself, a bare repository.
    pub dir: String,
    /// Reviews made from it that are not archived.
    pub open_reviews: u32,
    /// Milliseconds since the Unix epoch.
    pub used_at: u64,
    pub bytes: u64,
    pub fate: CleanupFate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct EndedReview {
    pub thread_id: ThreadId,
    pub label: String,
    pub title: String,
    pub repository: String,
    pub state: ReviewState,
    /// What its directory takes on the disk.
    pub bytes: u64,
    pub fate: CleanupFate,
}

/// What cleaning up does with a clone or with the directory of a review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CleanupFate {
    /// It stays, and why.
    Kept { reason: String },
    /// It is deleted from this time on, in milliseconds since the Unix epoch, unless it is
    /// used before.
    Due { at: u64 },
    /// The repository is being cloned.
    Cloning,
}

method!(
    /// Clean up now what the daemon cleans up by itself every few hours: archive the
    /// reviews whose change is merged or closed, which deletes their directories, and
    /// delete the clones nothing was reviewed from for as long as the settings say. Only
    /// what qcc made goes, and nothing with uncommitted work or commits in it. Answered
    /// when it is done.
    ReviewCleanup, "review.cleanup", ReviewCleanupParams => ReviewCleanupResult
);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewCleanupParams {
    /// Only what the daemon would delete by itself by now: a review stays for a day after
    /// its change was seen merged or closed. Absent: that day is not waited for.
    #[serde(default)]
    pub only_due: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewCleanupResult {
    /// Reviews archived, by their labels.
    pub archived: Vec<CleanedReview>,
    /// Repositories whose clones were deleted.
    pub deleted: Vec<String>,
    pub freed: u64,
    /// What was tried and stayed: a line each, with the reason.
    pub kept: Vec<String>,
    /// Servers and plugins that did not tell how their reviews stand; those stayed.
    pub unanswered: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CleanedReview {
    pub thread_id: ThreadId,
    pub label: String,
    pub repository: String,
}
