//! Threads of a review compared with its code by an agent. What the agent says of a thread is
//! a hint for the user: it closes nothing. Kept beside the journal with
//! [`crate::KeptDiscussions`], for a check replaces the one before it.

use serde::{Deserialize, Serialize};

use crate::ids::ThreadId;
use crate::review::CodePlace;

/// How a thread stands by the code, as an agent sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum CheckVerdict {
    /// The problem is there, or the question is not settled.
    Relevant,
    /// The code or the answers took care of it.
    LooksFixed,
    /// It is of no matter any more, or never was right.
    NotRelevant,
}

/// The latest word of an agent on a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadCheck {
    /// Absent: the agent could not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<CheckVerdict>,
    /// Why, in Markdown.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The lines it went by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<CodePlace>,
    /// The commit it looked at.
    pub head: String,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    /// When the thread last came to stand otherwise than it did: until the user looks, that
    /// is news. Absent: it stands as it always did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turned_at: Option<u64>,
}

impl ThreadCheck {
    /// Tells whether the thread stands otherwise than `before`. One nobody checked counts as
    /// relevant while it is open; once the user closed it, all that matters is whether they
    /// were right to.
    pub fn follow(&mut self, before: Option<&Self>, closed: bool) {
        let relevant = CheckVerdict::Relevant;
        let now = self.verdict;
        let then = before.and_then(|before| before.verdict);
        let same = if closed {
            (now == Some(relevant)) == (then == Some(relevant))
        } else {
            now.unwrap_or(relevant) == then.unwrap_or(relevant)
        };
        self.turned_at =
            if same { before.and_then(|before| before.turned_at) } else { Some(self.at) };
    }
}

/// Agents at work on a check, or what kept them from finishing it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CheckRun {
    /// Unique in the review.
    pub id: u64,
    /// Of every open thread, and of the commits nobody looked for problems in. Otherwise of
    /// one thread.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
    /// Milliseconds since the Unix epoch.
    pub started_at: u64,
    pub step: CheckStep,
    /// The threads it has no word on yet, by the names [`crate::KeptDiscussions`] calls them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threads: Vec<String>,
    /// How many it set out to check.
    #[serde(default)]
    pub total: u32,
    /// How many there was no room for.
    #[serde(default)]
    pub left_out: u32,
    /// The agents at it: hidden threads under the review's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<ThreadId>,
    /// The problems nobody had found before.
    #[serde(default)]
    pub found: u32,
    /// Why the new commits were not looked through, if they were not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsearched: Option<String>,
    /// What the agents say they did not look at.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unchecked: Vec<String>,
    /// What went wrong with an agent while others are still at work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CheckStep {
    /// The code host is asked for newer commits, or what there is to tell is gathered.
    Preparing,
    /// The review is taken on to its newest commit.
    Updating,
    /// The agents are at work.
    Reading,
    /// By the user. What was known by then is kept.
    Stopped,
    Failed {
        message: String,
    },
}

impl CheckRun {
    pub fn is_active(&self) -> bool {
        matches!(self.step, CheckStep::Preparing | CheckStep::Updating | CheckStep::Reading)
    }
}

/// The latest check of all threads that got to its end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewChecked {
    pub head: String,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    /// How many open threads it has no word on.
    #[serde(default)]
    pub left: u32,
    #[serde(default)]
    pub found: u32,
    /// Why the new commits were not looked through for problems.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsearched: Option<String>,
    /// What the agents say they did not look at.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unchecked: Vec<String>,
}

/// The commit up to which a check looked for new problems.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SearchedCode {
    pub head: String,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
}

/// What a hidden thread of a review checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CheckTask {
    /// [`CheckRun::id`].
    pub run: u64,
    /// The threads of the review as its agent was told them, `T1` the first.
    pub threads: Vec<String>,
    /// How many of them, from the first, are to be checked. The others are named only to be
    /// known again.
    pub asked: u32,
    /// The agent looks for new problems too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub searches: bool,
    /// Its answer could not be read, and it was asked for the same once more.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(verdict: Option<CheckVerdict>, at: u64) -> ThreadCheck {
        let (head, text) = ("a".into(), String::new());
        ThreadCheck { verdict, text, place: None, head, at, turned_at: None }
    }

    fn after(before: Option<&ThreadCheck>, verdict: Option<CheckVerdict>, closed: bool) -> bool {
        let mut now = check(verdict, 9);
        now.follow(before, closed);
        now.turned_at == Some(9)
    }

    #[test]
    fn a_thread_is_news_when_it_stands_otherwise_than_before() {
        use CheckVerdict::{LooksFixed, NotRelevant, Relevant};
        assert!(!after(None, Some(Relevant), false), "that is what an open thread is for");
        assert!(!after(None, None, false));
        assert!(after(None, Some(LooksFixed), false));
        assert!(after(Some(&check(Some(LooksFixed), 1)), Some(Relevant), false));
        assert!(after(Some(&check(Some(LooksFixed), 1)), Some(NotRelevant), false));
        assert!(!after(Some(&check(Some(LooksFixed), 1)), Some(LooksFixed), false));

        assert!(after(None, Some(Relevant), true), "the user closed it for no good reason");
        assert!(!after(None, Some(LooksFixed), true));
        assert!(!after(Some(&check(Some(LooksFixed), 1)), Some(NotRelevant), true));
        assert!(!after(Some(&check(Some(Relevant), 1)), Some(Relevant), true));
    }

    #[test]
    fn news_nobody_looked_at_stays_after_a_check_that_says_the_same() {
        let before = ThreadCheck { turned_at: Some(3), ..check(Some(CheckVerdict::LooksFixed), 3) };
        let mut now = check(Some(CheckVerdict::LooksFixed), 9);
        now.follow(Some(&before), false);
        assert_eq!(now.turned_at, Some(3));
    }
}
