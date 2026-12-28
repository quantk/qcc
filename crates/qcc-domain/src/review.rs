//! Changes that wait for someone's review on a code host: merge requests, pull
//! requests. Which host it is stays with the plugin that lists them; here a review is
//! an opaque id with what a person needs to pick one, and what an environment needs to
//! fetch it.

use serde::{Deserialize, Serialize};

use crate::provider::ChangeKind;

/// What a plugin that lists reviews says of itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSourceInfo {
    /// The service: `GitLab`.
    pub name: String,
    /// One or two letters its entries are marked with: `GL`.
    pub mark: String,
    /// What the service calls a change under review: `merge request`.
    pub noun: String,
}

/// Which reviews to list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewScope {
    /// The ones the user is asked to review, and the ones they opened.
    InvolvingMe,
    /// Every open one of these repositories, by their keys (`host/path`, see
    /// [`crate::remote::Remote::key`]). A plugin leaves out the ones it does not serve.
    InRepositories(Vec<String>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewList {
    pub servers: Vec<ReviewServer>,
    pub reviews: Vec<ReviewSummary>,
}

/// One server a plugin asked. Its trouble is its own: the others' reviews are listed
/// all the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewServer {
    /// Its address, which its reviews name as their `server`.
    pub url: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<ReviewProblem>,
    /// What is missing from its reviews although nothing went wrong, in a sentence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewProblem {
    pub kind: ReviewProblemKind,
    /// A sentence for the user.
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ReviewProblemKind {
    /// Something only the user can set up is missing or wrong: a token.
    Setup,
    /// The server did not answer as it should; asking again later may help.
    Trouble,
}

/// Whose move it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ReviewStanding {
    WaitingForMe,
    /// The user reviewed it, and the author pushed or answered since.
    ChangedSinceReview,
    /// The user reviewed it last.
    WaitingForAuthor,
    /// The user opened it.
    Mine,
    /// Nobody asked the user.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ReviewState {
    Open,
    Merged,
    Closed,
}

/// The automatic checks of its latest commit, taken together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ReviewChecks {
    Running,
    Passed,
    Failed,
    /// Neither: cancelled, skipped or waiting for a person to start them.
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ReviewVerdict {
    Approved,
    ChangesRequested,
    Commented,
}

/// How many of the discussions the user started the others answered or resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewAnswers {
    pub answered: u32,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSummary {
    /// Opaque; the plugin finds the review by it.
    pub id: String,
    /// The [`ReviewServer::url`] it is on.
    pub server: String,
    /// The short name people use: `!128`, `#57`.
    pub label: String,
    pub title: String,
    pub url: String,
    /// `group/project`.
    pub repository: String,
    pub author: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
    pub standing: ReviewStanding,
    /// When the user was asked, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<u64>,
    /// Milliseconds since the Unix epoch.
    pub updated_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<ReviewChecks>,
    /// Lines, when the server says without being asked for the whole diff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additions: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deletions: Option<u32>,
    /// Pushed since the user's review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_commits: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<ReviewAnswers>,
    /// What the user said last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<ReviewVerdict>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewApprovals {
    pub given: u32,
    /// Absent when the server sets no number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewFile {
    pub path: String,
    /// Where a renamed file was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    /// Absent when the server does not count them (binary or very large files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additions: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deletions: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewDetail {
    pub summary: ReviewSummary,
    /// Markdown.
    pub description: String,
    pub source_branch: String,
    pub target_branch: String,
    /// The latest commit under review.
    pub head: String,
    pub state: ReviewState,
    /// Absent while the server has not worked it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflicts: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approvals: Option<ReviewApprovals>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_discussions: Option<u32>,
    pub files: Vec<ReviewFile>,
    /// The server listed only some of the files.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub files_cut: bool,
    /// How to get the commits.
    pub fetch: EnvironmentFetch,
}

/// Commits an environment gets from a remote before it makes its directory, which
/// holds `commit` and tells what changed since it parted from `base_ref`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct EnvironmentFetch {
    /// The repository, by every key a remote of it may have
    /// ([`crate::remote::Remote::key`]).
    pub remotes: Vec<String>,
    /// The ref on the server that holds the commit, also for one from a fork:
    /// `refs/merge-requests/128/head`.
    pub head_ref: String,
    /// The ref on the server it is to be merged into: `refs/heads/main`.
    pub base_ref: String,
    /// The commit expected at `head_ref`.
    pub commit: String,
}

/// The review a thread was opened for, as it was then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadReview {
    /// The plugin that lists it.
    pub plugin: String,
    /// [`ReviewSummary::id`].
    pub id: String,
    pub label: String,
    pub title: String,
    pub url: String,
    pub repository: String,
    pub author: String,
    pub source_branch: String,
    pub target_branch: String,
    /// The commit in the thread's directory.
    pub head: String,
    /// Files the user marked as viewed, by path, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub viewed: Vec<String>,
}

impl ThreadReview {
    pub fn new(plugin: String, detail: &ReviewDetail) -> Self {
        let summary = &detail.summary;
        Self {
            plugin,
            id: summary.id.clone(),
            label: summary.label.clone(),
            title: summary.title.clone(),
            url: summary.url.clone(),
            repository: summary.repository.clone(),
            author: summary.author.clone(),
            source_branch: detail.source_branch.clone(),
            target_branch: detail.target_branch.clone(),
            head: detail.head.clone(),
            viewed: Vec::new(),
        }
    }

    pub fn set_viewed(&mut self, path: &str, viewed: bool) {
        match (self.viewed.binary_search_by(|known| known.as_str().cmp(path)), viewed) {
            (Err(at), true) => self.viewed.insert(at, path.to_owned()),
            (Ok(at), false) => {
                self.viewed.remove(at);
            }
            _ => {}
        }
    }
}
