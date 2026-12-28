//! Whose move a merge request is, from what GitLab tells a reviewer.
//!
//! GitLab keeps no "changed since you reviewed": it is read here from the discussions.
//! The reviewer's last word is their last comment or approval; commits that GitLab noted
//! after it, and answers in the discussions they took part in, are the author's move.

use qcc_plugin_sdk::types::{ReviewAnswers, ReviewStanding, ReviewVerdict};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub author: String,
    pub at: u64,
    pub body: String,
    /// Written by GitLab itself: "added 2 commits".
    pub system: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discussion {
    pub notes: Vec<Note>,
    pub resolvable: bool,
    /// By whom and when, as far as GitLab says.
    pub resolved: Option<(String, u64)>,
}

impl Discussion {
    /// Needs resolving and is not.
    pub fn is_open(&self) -> bool {
        self.resolvable && self.resolved.is_none()
    }

    fn said(&self) -> impl DoubleEndedIterator<Item = &Note> {
        self.notes.iter().filter(|note| !note.system)
    }

    /// Someone else had the last word in it, or resolved it.
    fn is_answered(&self, me: &str) -> bool {
        self.resolved.as_ref().is_some_and(|(by, _)| by != me)
            || self.said().next_back().is_some_and(|note| note.author != me)
    }
}

/// What GitLab keeps of a reviewer. Older servers keep nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attention {
    /// `unreviewed`, `review_started`, `reviewed`, `requested_changes`, `approved`,
    /// `unapproved`; empty when the server does not say.
    pub state: String,
    pub asked_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub standing: ReviewStanding,
    pub asked_at: Option<u64>,
    pub new_commits: Option<u32>,
    pub answers: Option<ReviewAnswers>,
    pub verdict: Option<ReviewVerdict>,
}

const APPROVED: &str = "approved this merge request";
const UNAPPROVED: &str = "unapproved this merge request";
const CHANGES_REQUESTED: &str = "requested changes";

/// `added 2 commits`, followed by their list.
fn commits_added(note: &Note) -> Option<u32> {
    let rest = note.body.strip_prefix("added ")?;
    let (count, rest) = rest.split_once(' ')?;
    if !rest.starts_with("commit") {
        return None;
    }
    count.parse().ok()
}

/// `requested review from @me and removed review request for @other`.
fn asks_for_review(note: &Note, me: &str) -> bool {
    let Some(rest) = note.body.strip_prefix("requested review from ") else {
        return false;
    };
    let asked = rest.split(" and removed ").next().unwrap_or(rest);
    asked
        .split([' ', ','])
        .filter_map(|word| word.strip_prefix('@'))
        .any(|name| name.trim_end_matches('.') == me)
}

/// `me` is asked to review it.
pub fn read(me: &str, attention: &Attention, discussions: &[Discussion]) -> Reading {
    let notes = || discussions.iter().flat_map(|discussion| &discussion.notes);
    let by_gitlab = || notes().filter(|note| note.system);
    let decision = by_gitlab()
        .filter(|note| note.author == me)
        .filter(|note| {
            [APPROVED, UNAPPROVED, CHANGES_REQUESTED].iter().any(|word| note.body.starts_with(word))
        })
        .max_by_key(|note| note.at);
    let commented = notes().filter(|note| !note.system && note.author == me).map(|note| note.at);
    let last_word = commented.clone().chain(decision.map(|note| note.at)).max();

    let verdict = match attention.state.as_str() {
        "approved" => Some(ReviewVerdict::Approved),
        "requested_changes" => Some(ReviewVerdict::ChangesRequested),
        _ => match decision {
            Some(note) if note.body.starts_with(APPROVED) => Some(ReviewVerdict::Approved),
            Some(note) if note.body.starts_with(CHANGES_REQUESTED) => {
                Some(ReviewVerdict::ChangesRequested)
            }
            _ => (commented.count() > 0 || attention.state == "reviewed")
                .then_some(ReviewVerdict::Commented),
        },
    };
    let asked_again = by_gitlab()
        .filter(|note| asks_for_review(note, me) && Some(note.at) > last_word)
        .map(|note| note.at)
        .max();
    let asked_at = asked_again.max(attention.asked_at);

    let waiting = |verdict| Reading {
        standing: ReviewStanding::WaitingForMe,
        asked_at,
        new_commits: None,
        answers: None,
        verdict,
    };
    if verdict.is_none() || (last_word.is_some() && asked_again.is_some()) {
        return waiting(verdict);
    }
    // Reviewed, but when is not among what was read: nothing can be counted from there.
    let Some(last_word) = last_word else {
        return Reading { standing: ReviewStanding::WaitingForAuthor, ..waiting(verdict) };
    };

    let new_commits: u32 = by_gitlab()
        .filter(|note| note.at > last_word && note.author != me)
        .filter_map(commits_added)
        .sum();
    let started = |discussion: &&Discussion| {
        discussion.resolvable && discussion.said().next().is_some_and(|note| note.author == me)
    };
    let mine: Vec<&Discussion> = discussions.iter().filter(started).collect();
    let answered = mine.iter().filter(|discussion| discussion.is_answered(me)).count();
    let heard = discussions
        .iter()
        .filter(|discussion| discussion.said().any(|note| note.author == me))
        .any(|discussion| {
            let resolved = discussion.resolved.as_ref();
            resolved.is_some_and(|(by, at)| by != me && *at > last_word)
                || discussion.said().any(|note| note.author != me && note.at > last_word)
        });
    let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
    Reading {
        standing: if new_commits > 0 || heard {
            ReviewStanding::ChangedSinceReview
        } else {
            ReviewStanding::WaitingForAuthor
        },
        new_commits: Some(new_commits),
        answers: (!mine.is_empty())
            .then(|| ReviewAnswers { answered: count(answered), total: count(mine.len()) }),
        ..waiting(verdict)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(author: &str, at: u64) -> Note {
        Note { author: author.into(), at, body: "Hm".into(), system: false }
    }

    fn noted(author: &str, at: u64, body: &str) -> Discussion {
        let note = Note { author: author.into(), at, body: body.into(), system: true };
        Discussion { notes: vec![note], resolvable: false, resolved: None }
    }

    fn thread(notes: Vec<Note>) -> Discussion {
        Discussion { notes, resolvable: true, resolved: None }
    }

    fn state(state: &str) -> Attention {
        Attention { state: state.into(), asked_at: Some(5) }
    }

    fn standing(attention: &Attention, discussions: &[Discussion]) -> ReviewStanding {
        read("me", attention, discussions).standing
    }

    #[test]
    fn never_reviewed_waits_for_me_whatever_others_say() {
        let others = [thread(vec![said("carol", 10)]), noted("alice", 20, "added 1 commit\n\n* x")];
        let reading = read("me", &state("unreviewed"), &others);
        assert_eq!(reading.standing, ReviewStanding::WaitingForMe);
        assert_eq!((reading.asked_at, reading.new_commits, reading.verdict), (Some(5), None, None));
        // A server that keeps no reviewer states.
        assert_eq!(standing(&Attention::default(), &others), ReviewStanding::WaitingForMe);
    }

    #[test]
    fn after_my_word_it_is_the_authors_move_until_they_push_or_answer() {
        let mut discussions = vec![
            noted("alice", 1, "added 9 commits"),
            thread(vec![said("me", 10)]),
            thread(vec![said("me", 11), said("alice", 9)]),
            thread(vec![said("carol", 30)]),
        ];
        let reading = read("me", &state("reviewed"), &discussions);
        assert_eq!(reading.standing, ReviewStanding::WaitingForAuthor);
        assert_eq!(reading.verdict, Some(ReviewVerdict::Commented));
        assert_eq!(reading.new_commits, Some(0));

        discussions[1].notes.push(said("alice", 20));
        discussions.push(noted("alice", 21, "added 2 commits\n\n<ul>…"));
        discussions.push(noted("alice", 22, "added 1 commit\n\n<ul>…"));
        discussions.push(noted("alice", 23, "added ~bug label"));
        let reading = read("me", &state("reviewed"), &discussions);
        assert_eq!(reading.standing, ReviewStanding::ChangedSinceReview);
        assert_eq!(reading.new_commits, Some(3));
        assert_eq!(reading.answers, Some(ReviewAnswers { answered: 2, total: 2 }));
    }

    #[test]
    fn a_discussion_resolved_by_the_author_is_an_answer() {
        let mut mine = thread(vec![said("me", 10)]);
        mine.resolved = Some(("alice".into(), 20));
        let reading = read("me", &state("requested_changes"), &[mine.clone()]);
        assert_eq!(reading.standing, ReviewStanding::ChangedSinceReview);
        assert_eq!(reading.answers, Some(ReviewAnswers { answered: 1, total: 1 }));
        assert_eq!(reading.verdict, Some(ReviewVerdict::ChangesRequested));
        mine.resolved = Some(("me".into(), 20));
        assert_eq!(standing(&state("reviewed"), &[mine]), ReviewStanding::WaitingForAuthor);
    }

    #[test]
    fn asked_again_it_waits_for_me_again() {
        let discussions = [
            thread(vec![said("me", 10)]),
            noted("alice", 20, "requested review from @carol and @me"),
        ];
        let reading = read("me", &state("unreviewed"), &discussions);
        assert_eq!(reading.standing, ReviewStanding::WaitingForMe);
        assert_eq!(reading.asked_at, Some(20));
        assert_eq!(reading.verdict, Some(ReviewVerdict::Commented));

        for other in [
            "requested review from @carol",
            "requested review from @carol and removed review request for @me",
            "requested review from @me-too",
        ] {
            let discussions = [thread(vec![said("me", 10)]), noted("alice", 20, other)];
            assert_eq!(
                standing(&state("reviewed"), &discussions),
                ReviewStanding::WaitingForAuthor
            );
        }
    }

    #[test]
    fn an_approval_is_a_word_too() {
        let approved = noted("me", 10, "approved this merge request");
        let reading = read("me", &Attention::default(), std::slice::from_ref(&approved));
        assert_eq!(reading.standing, ReviewStanding::WaitingForAuthor);
        assert_eq!(reading.verdict, Some(ReviewVerdict::Approved));
        let pushed = [approved, noted("alice", 12, "added 1 commit")];
        assert_eq!(standing(&state("approved"), &pushed), ReviewStanding::ChangedSinceReview);

        // The approval is not among the discussions read.
        let reading = read("me", &state("approved"), &[]);
        assert_eq!(reading.standing, ReviewStanding::WaitingForAuthor);
        assert_eq!(reading.new_commits, None);
    }
}
