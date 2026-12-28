//! Changes that wait for the user's review on code hosts, listed by plugins
//! (permission `reviews`), and the threads opened to review them.

use qcc_domain::{
    ProviderId, ReviewDetail, ReviewServer, ReviewSourceInfo, ReviewSummary, ThreadId,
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
    /// The agent of the thread, once it is written to.
    pub provider: ProviderId,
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
