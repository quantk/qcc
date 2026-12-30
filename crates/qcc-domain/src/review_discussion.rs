//! What people say about a change on its code host. The code host has it and is asked again
//! and again, so it is kept as it was last read, apart from the journal: nothing here can
//! only be known from there but what the user has seen and when a thread was closed.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::prereview::{Finding, Severity};
use crate::review::CodePlace;
use crate::review_check::{CheckRun, ReviewChecked, SearchedCode, ThreadCheck};
use crate::review_comment::DiffLine;

/// All that was said, as the plugin read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewDiscussions {
    /// The latest commit of the change, if the code host told it along the way.
    pub head: Option<String>,
    /// The oldest first.
    pub discussions: Vec<ReviewDiscussion>,
    /// There are more than were read.
    pub cut: bool,
    /// Why the user cannot comment on the change, if the code host tells that they cannot.
    pub comments_blocked: Option<String>,
}

/// Something said about the change, and the answers to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewDiscussion {
    /// In the code host's terms, unique in the review.
    pub id: String,
    /// The oldest first; at least one.
    pub notes: Vec<DiscussionNote>,
    /// Absent: about the change as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<DiscussionPlace>,
    /// Absent: nobody can resolve it, it is a plain comment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<DiscussionResolution>,
    pub may_resolve: bool,
    pub may_reply: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DiscussionNote {
    /// `PostedComment::id` of the comment it was.
    pub id: String,
    pub author: String,
    /// The user wrote it.
    pub mine: bool,
    /// Markdown.
    pub text: String,
    /// Milliseconds since the Unix epoch, by the code host's clock.
    pub at: u64,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DiscussionPlace {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    /// The first and the last. Absent: the file as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<(DiffLine, DiffLine)>,
    /// The commit the lines are counted in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DiscussionResolution {
    pub resolved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// Milliseconds since the Unix epoch, by the code host's clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

/// What is known of the threads of a review besides its journal: the discussions as they
/// were last read, and what the user saw of all its threads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct KeptDiscussions {
    /// When they were last read, in milliseconds since the Unix epoch. Absent: never.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_at: Option<u64>,
    /// Why the latest try to read them came to nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The latest commit of the change then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
    /// What the user is called there, once they said something in a change on that server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub me: Option<String>,
    /// Why the code host takes no comments on the change from the user, in a sentence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments_blocked: Option<String>,
    /// `ReviewSummary::discussed` of the list they were last read along with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discussed: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discussions: Vec<KeptDiscussion>,
    /// Closed threads, by what they are about: `finding:1-2`, `question:thr_…`,
    /// `discussion:…`, `comment:c1`. One closed before qcc kept this is not here.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub closed: BTreeMap<String, ClosedThread>,
    /// The threads the user looked at, by what they are about.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub seen: BTreeMap<String, SeenThread>,
    /// What an agent last said of the threads it compared with the code, by what they are
    /// about. A thread may have gone by another name when it was checked.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub checks: BTreeMap<String, ThreadCheck>,
    /// How serious the user says threads are, by what they are about: under each name the
    /// thread had then, so that it holds when some of what makes up the thread goes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub severities: BTreeMap<String, OwnSeverity>,
    /// The checks under way, and those that came to nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub check_runs: Vec<CheckRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<ReviewChecked>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub searched: Option<SearchedCode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct KeptDiscussion {
    pub discussion: ReviewDiscussion,
    /// Its lines with their text, once a commit the review was at had them: found again by
    /// it when the code has moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<CodePlace>,
}

/// How a thread was closed, to tell whether it is worth another look.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ClosedThread {
    /// When it was closed, or first seen closed, in milliseconds since the Unix epoch.
    pub at: u64,
    /// The commit the review was at then.
    pub head: String,
    /// Its lines were in the code of that commit.
    pub stood: bool,
    /// They were, and are not in the code of the commit the review is at now.
    pub changed: bool,
}

/// The user's word on how serious a thread is, which stands over that of an agent. The code
/// host is never told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct OwnSeverity {
    /// Absent: it has none, whatever an agent says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    /// Milliseconds since the Unix epoch. Of the names of a thread the latest counts.
    pub at: u64,
    /// The finding it was said of, to be known again after a pre-review without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finding: Option<Box<Finding>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SeenThread {
    /// `DiscussionNote::at` of the latest note there was.
    #[serde(default)]
    pub until: u64,
    /// The commit the review was at.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub head: String,
    /// When the user looked, in milliseconds since the Unix epoch by the clock here. Zero:
    /// they did not, and what is in the thread was no news when it was first read.
    #[serde(default)]
    pub at: u64,
    /// When they last looked at the conversation with the agent, which may be out of sight
    /// while the discussion is read. Absent, as before qcc kept it: along with the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_at: Option<u64>,
}

impl ReviewDiscussion {
    pub fn is_resolved(&self) -> bool {
        self.resolution.as_ref().is_some_and(|resolution| resolution.resolved)
    }

    pub fn latest_at(&self) -> u64 {
        self.notes.iter().map(|note| note.at).max().unwrap_or_default()
    }

    /// The note a posted comment became.
    pub fn has_note(&self, id: &str) -> bool {
        self.notes.iter().any(|note| note.id == id)
    }
}

impl KeptDiscussions {
    pub fn discussion(&self, id: &str) -> Option<&KeptDiscussion> {
        self.discussions.iter().find(|kept| kept.discussion.id == id)
    }

    /// As whom the user is seen to speak in them.
    pub fn speaker(&self) -> Option<&str> {
        let mut notes = self.discussions.iter().flat_map(|kept| &kept.discussion.notes);
        notes.find(|note| note.mine).map(|note| note.author.as_str())
    }
}
