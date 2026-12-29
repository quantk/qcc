//! What the reader of a change does in one go: sends the comments that are ready, and says
//! whether they approve of it.

use serde::{Deserialize, Serialize};

use crate::review::ReviewState;
use crate::review_comment::{CommentOutcome, CommentTarget};

/// Comments sent to the author together, the latest time the user did so.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSubmission {
    /// When it went out, in milliseconds since the Unix epoch.
    pub at: u64,
    /// By their ids. What became of each is in its own state.
    pub comments: Vec<String>,
    /// How many the user had begun on the code host's own site, which go along.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub begun: u32,
    /// The user approves of the change with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub approve: bool,
    pub state: SubmissionState,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SubmissionState {
    /// Kept before anything goes out, so that a daemon that stops meanwhile knows of it.
    Sending,
    /// Nothing was sent.
    Stopped { problem: SubmissionProblem },
    Done {
        /// How many of those begun on the code host stayed there.
        #[serde(default, skip_serializing_if = "is_zero")]
        begun_left: u32,
        /// Absent when it was not asked for, or not tried as not every comment arrived.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        approval: Option<ApprovalOutcome>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SubmissionProblem {
    pub kind: SubmissionProblemKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionProblemKind {
    /// The change has newer commits than the review.
    Behind,
    /// The change is merged or closed.
    Over,
    /// The comments begun on the code host are not those the user saw.
    BegunChanged,
    /// Any other reason.
    Unsent,
}

/// What came of approving, or of taking an approval back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApprovalOutcome {
    Done,
    /// The change has newer commits than the one approved of.
    Behind,
    Refused {
        message: String,
    },
    /// Nobody knows, and the code host does not tell how it stands either.
    Unsure {
        message: String,
    },
}

/// Whether the user approves of a change and may, as the code host has it now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewApproval {
    /// The latest commit of the change.
    pub head: String,
    pub state: ReviewState,
    pub by_me: bool,
    /// Why the user cannot approve now, or take their approval back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
    pub given: u32,
    /// Absent when the code host sets no number or does not tell it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<u32>,
    /// The code host merges the change by itself once nothing is in the way.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_merge: bool,
}

/// A comment the user began on the code host's own site and has not published there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct BegunComment {
    /// In the code host's terms.
    pub id: String,
    /// Markdown.
    pub text: String,
    /// Absent: about the change as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// What else is to know of it: that it is a reply, that the server runs a command in
    /// it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// One of the comments sent together, as the plugin gets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmittedComment {
    pub text: String,
    pub target: CommentTarget,
}

/// What came of sending comments together, as the plugin that sent them tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmissionOutcome {
    /// Nothing was sent: the change has newer commits.
    Behind,
    /// Nothing was sent: the change is no longer open.
    Over(ReviewState),
    /// Nothing was sent: the comments begun on the code host are not those the user saw.
    BegunChanged,
    Sent(Submitted),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submitted {
    /// Of each comment, in their order.
    pub comments: Vec<CommentOutcome>,
    pub begun_left: u32,
    pub approval: Option<ApprovalOutcome>,
}

impl ReviewSubmission {
    pub fn is_sending(&self) -> bool {
        self.state == SubmissionState::Sending
    }
}
