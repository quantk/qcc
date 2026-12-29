//! What the reader of a change wants to say to its author. An agent writes the comment
//! for them, they make it theirs, and it goes to the code host as they see it. Whatever
//! happens to it is kept: a text is never lost, and one that may have been sent is not
//! sent again.

use serde::{Deserialize, Serialize};

use crate::ids::ThreadId;
use crate::prereview::Finding;
use crate::review::{CodePlace, ReviewState};

/// A comment to the author of the change a thread is a review of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewComment {
    /// Unique in the review.
    pub id: String,
    pub subject: CommentSubject,
    /// The user wants it said. One put aside keeps its text, to come back with it.
    pub wanted: bool,
    /// Markdown, as it is sent. Empty until the agent wrote it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The texts it had before, the latest last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<String>,
    /// The hidden thread whose agent writes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writer: Option<ThreadId>,
    /// The agent was asked for a text and has not given one: it is at it, or there is a
    /// `problem`. How far it is, and what is in its way, is its thread's to tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writing: Option<CommentWriting>,
    pub state: CommentState,
    /// Why the latest try to write or send it came to nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<CommentProblem>,
}

/// What a comment is about, as it read when the comment was begun: a later pre-review may
/// not have the finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommentSubject {
    Finding {
        finding: Box<Finding>,
    },
    /// A question about the change and its answer.
    Question {
        thread: ThreadId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<CodePlace>,
    },
    /// An answer in a discussion on the code host.
    Discussion {
        /// `ReviewDiscussion::id`.
        discussion: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<CodePlace>,
    },
    /// What the user has to say by themselves, prompted by nothing said before.
    Own {
        /// Absent: the change as a whole.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<CodePlace>,
        /// The commit the lines of `place` are numbered in.
        head: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommentWriting {
    /// Milliseconds since the Unix epoch.
    pub since: u64,
    /// How the user wants the text changed. Absent: it is the first one, written out from
    /// the words of the user if they typed some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub how: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommentState {
    Draft,
    /// It is on its way. Kept before the request goes out, so that a daemon that stops
    /// meanwhile knows of it.
    Sending {
        at: u64,
        target: CommentTarget,
    },
    /// It was sent, and nobody told whether it arrived.
    Unsure {
        at: u64,
        target: CommentTarget,
        message: String,
    },
    Sent {
        at: u64,
        target: CommentTarget,
        posted: PostedComment,
    },
}

/// A comment as the code host has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PostedComment {
    /// In the code host's terms.
    pub id: String,
    pub url: String,
    /// `ReviewDiscussion::id` of the one it is in, once that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discussion: Option<String>,
}

/// Where in the change a comment stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommentTarget {
    Lines {
        /// As the change leaves the file, or as it was named if the change deletes it.
        path: String,
        /// Where the file was before, if the change moves it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        old_path: Option<String>,
        first: DiffLine,
        last: DiffLine,
    },
    File {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        old_path: Option<String>,
    },
    /// The change as a whole.
    Change,
    /// An answer in this discussion.
    Discussion { discussion: String },
}

/// A line of a diff: a removed one has only an `old` number, an added one only a `new`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DiffLine {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CommentProblem {
    pub kind: CommentProblemKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum CommentProblemKind {
    /// The agent gave no text.
    Unwritten,
    /// The change has newer commits than the review.
    Behind,
    /// The change is merged or closed.
    Over,
    /// The code host has no such lines or file in the change.
    Misplaced,
    /// It was not sent for any other reason.
    Unsent,
}

/// What came of sending a comment, as the plugin that sent it tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentOutcome {
    Posted(PostedComment),
    /// Not sent: the change has newer commits.
    Behind,
    /// Not sent: the change is no longer open.
    Over(ReviewState),
    /// Not sent: the code host has no such place in the change, in its words.
    Misplaced(String),
    /// Why nobody knows whether it arrived.
    Unsure(String),
    /// Of one among several: not sent for this reason.
    Refused(String),
    /// Of one among several: not sent because of what became of the others.
    Held,
}

impl CommentTarget {
    /// Why nothing can stand there.
    pub fn problem(&self) -> Option<&'static str> {
        let (path, lines) = match self {
            Self::Change => return None,
            Self::Discussion { discussion } => {
                return discussion.is_empty().then_some("an answer needs its discussion");
            }
            Self::File { path, .. } => (path, [None, None]),
            Self::Lines { path, first, last, .. } => (path, [Some(first), Some(last)]),
        };
        if path.trim().is_empty() {
            return Some("a place in the change needs a file");
        }
        let unnumbered = |line: &DiffLine| line.old.or(line.new).is_none_or(|number| number == 0);
        lines
            .into_iter()
            .flatten()
            .any(unnumbered)
            .then_some("a place in the change needs its lines, with their numbers from 1")
    }
}

impl ReviewComment {
    /// How many earlier texts are kept.
    const MAX_EARLIER: usize = 20;

    /// The agent is at it, as far as qcc knows.
    pub fn is_being_written(&self) -> bool {
        self.writing.is_some() && self.problem.is_none()
    }

    pub fn is_draft(&self) -> bool {
        self.state == CommentState::Draft
    }

    /// The user decided to say it, or said it already.
    pub fn is_decided(&self) -> bool {
        self.wanted || !self.is_draft()
    }

    pub fn is_about_finding(&self, id: &str) -> bool {
        matches!(&self.subject, CommentSubject::Finding { finding } if finding.id == id)
    }

    pub fn finding(&self) -> Option<&Finding> {
        match &self.subject {
            CommentSubject::Finding { finding } => Some(finding),
            CommentSubject::Question { .. }
            | CommentSubject::Discussion { .. }
            | CommentSubject::Own { .. } => None,
        }
    }

    pub fn is_about_question(&self, id: &ThreadId) -> bool {
        matches!(&self.subject, CommentSubject::Question { thread, .. } if thread == id)
    }

    /// The user began it by themselves, so it is a thread of its own.
    pub fn is_own(&self) -> bool {
        matches!(self.subject, CommentSubject::Own { .. })
    }

    /// The discussion it is an answer in.
    pub fn answers_in(&self) -> Option<&str> {
        match &self.subject {
            CommentSubject::Discussion { discussion, .. } => Some(discussion),
            _ => None,
        }
    }

    /// The code host has it.
    pub fn posted(&self) -> Option<&PostedComment> {
        match &self.state {
            CommentState::Sent { posted, .. } => Some(posted),
            _ => None,
        }
    }

    pub fn place(&self) -> Option<&CodePlace> {
        match &self.subject {
            CommentSubject::Finding { finding } => finding.place.as_ref(),
            CommentSubject::Question { place, .. }
            | CommentSubject::Discussion { place, .. }
            | CommentSubject::Own { place, .. } => place.as_ref(),
        }
    }

    /// Give it another text; the one it had can be taken back.
    pub fn rewrite(&mut self, text: String) {
        if text == self.text {
            return;
        }
        let earlier = std::mem::replace(&mut self.text, text);
        if !earlier.is_empty() {
            self.earlier.push(earlier);
        }
        let over = self.earlier.len().saturating_sub(Self::MAX_EARLIER);
        self.earlier.drain(..over);
    }

    /// Take back the text it had before. The one it has now becomes the oldest, so taking
    /// back again and again comes round to it, and none is lost.
    pub fn restore(&mut self) {
        if let Some(earlier) = self.earlier.pop() {
            let now = std::mem::replace(&mut self.text, earlier);
            self.earlier.insert(0, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment() -> ReviewComment {
        let thread = ThreadId::from("thr_1".to_owned());
        ReviewComment {
            id: "c1".into(),
            subject: CommentSubject::Question { thread, place: None },
            wanted: true,
            text: String::new(),
            earlier: Vec::new(),
            writer: None,
            writing: None,
            state: CommentState::Draft,
            problem: None,
        }
    }

    #[test]
    fn no_text_is_lost_by_writing_another_or_taking_one_back() {
        let mut comment = comment();
        comment.rewrite("a".into());
        assert!(comment.earlier.is_empty(), "there was no text before the first");
        comment.rewrite("b".into());
        comment.rewrite("b".into());
        comment.rewrite("c".into());
        let mut seen = Vec::new();
        for _ in 0..3 {
            comment.restore();
            seen.push(comment.text.clone());
        }
        assert_eq!(seen, ["b", "a", "c"]);
    }

    #[test]
    fn a_comment_that_may_have_been_sent_is_decided_whatever_the_user_wants() {
        let at = CommentTarget::Change;
        let mut comment = ReviewComment { wanted: false, ..comment() };
        assert!(!comment.is_decided());
        comment.state = CommentState::Unsure { at: 1, target: at, message: "?".into() };
        assert!(comment.is_decided());
    }

    #[test]
    fn a_target_needs_a_file_and_numbered_lines() {
        let line = |old, new| DiffLine { old, new };
        let lines =
            |first, last| CommentTarget::Lines { path: "a.rs".into(), old_path: None, first, last };
        assert_eq!(lines(line(Some(1), None), line(None, Some(2))).problem(), None);
        assert!(lines(line(Some(1), None), line(None, None)).problem().is_some());
        assert!(lines(line(Some(0), None), line(None, Some(2))).problem().is_some());
        let file = CommentTarget::File { path: " ".into(), old_path: None };
        assert!(file.problem().is_some());
        assert_eq!(CommentTarget::Change.problem(), None);
    }
}
