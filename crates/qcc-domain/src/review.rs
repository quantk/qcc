//! Changes that wait for someone's review on a code host: merge requests, pull
//! requests. Which host it is stays with the plugin that lists them; here a review is
//! an opaque id with what a person needs to pick one, and what an environment needs to
//! fetch it.

use serde::{Deserialize, Serialize};

use crate::provider::ChangeKind;
use crate::review_check::CheckTask;

/// What a plugin that lists reviews says of itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewSourceInfo {
    /// The service: `GitLab`.
    pub name: String,
    /// One or two letters its entries are marked with: `GL`.
    pub mark: String,
    /// What the service calls a change under review: `merge request`.
    pub noun: String,
    /// It sends comments to the author all at once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub submits: bool,
    /// The user can approve of a change through it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub approves: bool,
    /// It has the discussions of a change, takes answers in them and resolves them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub discusses: bool,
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
    /// Absent when the server does not say, which is not the same as none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approvals: Option<ReviewApprovals>,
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
    /// Another one once there may be something new in the discussions.
    #[serde(skip)]
    pub discussed: Option<String>,
}

/// The people who approve of the change as it is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewApprovals {
    pub given: u32,
    /// Absent when the server sets no number or does not tell it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<u32>,
    /// Whether the change counts as approved, by the server's own rules; without rules one
    /// approval is enough.
    pub enough: bool,
    /// Whether the user is one of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_me: Option<bool>,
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
    pub open_discussions: Option<u32>,
    pub files: Vec<ReviewFile>,
    /// The server listed only some of the files.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub files_cut: bool,
    /// How to get the commits.
    pub fetch: EnvironmentFetch,
    /// Where the repository can be cloned from, as the server says. Checked before use
    /// ([`crate::remote::clone_address`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<String>,
    /// `host` or `host:port` of the server when the user's settings name it with `http://`:
    /// the only one cloned from over plain http.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_server: Option<String>,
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
    /// How much alike, in percent, the server wants two files to be to show them as one
    /// that moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rename_similarity: Option<u32>,
}

/// A description longer than this is cut: it is kept with the thread, and every
/// question to an agent carries it.
const DESCRIPTION_MAX_CHARS: usize = 12_000;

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
    /// The author's words, in Markdown.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The commit in the thread's directory.
    pub head: String,
    /// The commit the change is measured from, as the environment said when it took the
    /// directory on to `head`. Absent in a review still at its first commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// The commit the user began to read the change at, once `head` is another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<String>,
    /// The commit the review was at when the user last sent a comment to the author or
    /// approved of the change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<String>,
    /// Files the user marked as viewed, by path, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub viewed: Vec<String>,
    /// The change is merged or closed: the review is archived some time after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<ReviewEnded>,
}

/// A change seen to be over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReviewEnded {
    pub state: ReviewState,
    /// When qcc first saw it over, in milliseconds since the Unix epoch.
    pub seen_at: u64,
    /// Why the review was not archived when that was last tried: work in its directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<String>,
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
            description: clipped(&detail.description),
            head: detail.head.clone(),
            base: None,
            started: None,
            reviewed: None,
            viewed: Vec::new(),
            ended: None,
        }
    }

    /// Takes over from the review as it was at another commit what the change itself does not
    /// tell. `read`: its files were there for the user to read.
    pub fn follow(&mut self, before: Self, read: bool) {
        let started = before.started.or_else(|| read.then_some(before.head));
        self.started = started.filter(|started| *started != self.head);
        self.reviewed = before.reviewed;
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

fn clipped(text: &str) -> String {
    match text.char_indices().nth(DESCRIPTION_MAX_CHARS) {
        Some((at, _)) => format!("{}\n[… cut …]", &text[..at]),
        None => text.to_owned(),
    }
}

/// A line of a change as its diff shows it: with `old` alone it was removed, with
/// `new` alone added, with both it stands around the changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct QuotedLine {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new: Option<u32>,
    pub text: String,
}

/// Lines of a change something is said about. The text finds them again once the code
/// moved, and tells what they were once it is gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CodePlace {
    /// As `thread.changes` names it.
    pub path: String,
    /// Where the file was before the change, if the change moves it. Removed lines are
    /// from there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    /// In the order of the diff, one after another.
    pub lines: Vec<QuotedLine>,
    /// The few lines above and below them in the diff, which tell apart lines that
    /// read the same.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<String>,
    /// The part of the only line that was selected, such as a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
}

impl CodePlace {
    pub const MAX_LINES: usize = 500;
    const MAX_BYTES: usize = 100_000;

    /// Both are in one file, though the change moved it between the two.
    pub fn same_file(&self, other: &Self) -> bool {
        let was = |a: &Self, b: &Self| a.old_path.as_ref() == Some(&b.path);
        self.path == other.path
            || was(self, other)
            || was(other, self)
            || (self.old_path.is_some() && self.old_path == other.old_path)
    }

    /// Why it cannot stand for a place in a change.
    pub fn problem(&self) -> Option<&'static str> {
        let texts = self.lines.iter().map(|line| &line.text).chain(&self.before);
        let bytes: usize = texts.chain(&self.after).chain(&self.selected).map(String::len).sum();
        if self.path.trim().is_empty() {
            Some("a place in the change needs a file")
        } else if self.lines.is_empty()
            || self.lines.iter().any(|line| line.old.or(line.new).is_none_or(|number| number == 0))
        {
            Some("a place in the change needs its lines, with their numbers from 1")
        } else if self.lines.len() > Self::MAX_LINES || bytes > Self::MAX_BYTES {
            Some("too much code is selected: pick at most 500 lines")
        } else {
            None
        }
    }
}

/// The question a thread was started with, by someone who reads the change its parent
/// is a review of. The answer is the thread's conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadQuestion {
    /// Absent: about the whole change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<CodePlace>,
    /// Asked of what the pre-review found there. The answer belongs to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finding: Option<AskedFinding>,
    /// Asked of this discussion on the code host ([`crate::ReviewDiscussion::id`]). The answer
    /// belongs to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discussion: Option<String>,
    /// Asked of this comment the user began by themselves ([`crate::ReviewComment::id`]). The
    /// answer belongs to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about_comment: Option<String>,
    /// Its agent writes this comment of the review ([`crate::ReviewComment::id`]) rather
    /// than answers the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// Its agent compares threads of the review with the code rather than answers the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<CheckTask>,
    /// The commit the agent was last told is in the directory.
    pub head: String,
    /// The user has what they wanted to know.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub done: bool,
    /// The user threw it away. The others are archived too once their review is, and stay
    /// to be read with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

impl ThreadQuestion {
    /// It is the user's, and the answer is for them. The others work for the review.
    pub fn is_asked(&self) -> bool {
        self.comment.is_none() && self.check.is_none()
    }
}

/// The finding of a pre-review a question is about, as it read then: a later result may
/// not have it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AskedFinding {
    /// [`crate::prereview::Finding::id`].
    pub id: String,
    pub title: String,
    /// Its lines are in a file the change does not edit ([`crate::prereview::Finding::outside`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(lines: Vec<QuotedLine>) -> CodePlace {
        let (before, after) = (Vec::new(), Vec::new());
        CodePlace { path: "a.rs".into(), old_path: None, lines, before, after, selected: None }
    }

    #[test]
    fn a_file_is_the_same_wherever_the_change_moved_it() {
        let at = |path: &str, old: Option<&str>| CodePlace {
            path: path.into(),
            old_path: old.map(str::to_owned),
            ..place(Vec::new())
        };
        let moved = at("new.rs", Some("old.rs"));
        for same in [&moved, &at("new.rs", None), &at("old.rs", None), &at("x.rs", Some("old.rs"))]
        {
            assert!(moved.same_file(same) && same.same_file(&moved), "{same:?}");
        }
        assert!(!moved.same_file(&at("other.rs", Some("new.rs.bak"))));
        assert!(!at("a.rs", None).same_file(&at("b.rs", None)));
    }

    #[test]
    fn a_place_needs_a_file_and_numbered_lines_within_reason() {
        let line = |old, new| QuotedLine { old, new, text: "x".into() };
        assert_eq!(place(vec![line(Some(3), None), line(None, Some(3))]).problem(), None);
        assert!(place(Vec::new()).problem().is_some());
        assert!(place(vec![line(None, None)]).problem().is_some());
        assert!(place(vec![line(None, Some(0))]).problem().is_some());
        assert!(place(vec![line(None, Some(1)); 501]).problem().is_some());
        let nowhere = CodePlace { path: " ".into(), ..place(vec![line(None, Some(1))]) };
        assert!(nowhere.problem().is_some());
    }

    #[test]
    fn a_long_description_is_cut_at_a_character() {
        assert_eq!(clipped("short"), "short");
        let cut = clipped(&"é".repeat(DESCRIPTION_MAX_CHARS + 5));
        assert_eq!(cut.matches('é').count(), DESCRIPTION_MAX_CHARS);
        assert!(cut.ends_with("[… cut …]"));
    }
}
