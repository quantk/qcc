//! Changes that wait for the user's review on code hosts, listed by plugins
//! (permission `reviews`), and the threads opened to review them.

use qcc_domain::{
    CodePlace, ProviderId, ReviewDetail, ReviewServer, ReviewSourceInfo, ReviewSummary, ThreadId,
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
    /// Every open one of the repositories in the user's qcc projects.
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
    /// The folder of a qcc project with its repository. Absent: there is none, and the
    /// review cannot be started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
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
    /// it is. No agent is started: that happens with the first message. Returns once the
    /// thread exists; the directory follows (`Thread::environment`). A change that has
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
    /// Hide what the pre-review found from the diff, or show it again.
    ReviewSetFindingsHidden, "review.set_findings_hidden",
    ReviewSetFindingsHiddenParams => ThreadResult
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSetFindingsHiddenParams {
    /// The review's thread.
    pub thread_id: ThreadId,
    pub hidden: bool,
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
