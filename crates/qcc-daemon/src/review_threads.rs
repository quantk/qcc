//! The threads of a review as the user has them before their eyes: what the pre-review
//! found, what the user asked or wrote and what people say on the code host, where all that
//! is about one matter is one thread. The desktop app puts them together by the same rules in
//! `state/reviewThreads.ts`.

use std::collections::{BTreeMap, HashMap, HashSet};

use qcc_domain::{
    AskedFinding, CodePlace, CommentSubject, Finding, KeptDiscussion, KeptDiscussions, OwnSeverity,
    ReviewComment, Severity, Thread, ThreadStatus,
};

/// The code host lists a new comment some moments after it took it.
const LISTED_MS: u64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    Open,
    Closed,
    /// A plain comment on the code host, which nobody can resolve.
    Note,
    /// Put aside by the user in an earlier pre-review, and shown no more.
    Gone,
}

#[derive(Debug)]
pub(crate) struct ReviewThread<'a> {
    /// The first of `names`, by which what is known of it is kept.
    pub key: String,
    /// All [`KeptDiscussions`] may call it.
    pub names: Vec<String>,
    pub finding: Option<&'a Finding>,
    /// The finding a later pre-review does not have, of which nothing but this is left.
    pub asked: Option<&'a AskedFinding>,
    pub questions: Vec<&'a Thread>,
    pub comments: Vec<&'a ReviewComment>,
    pub discussion: Option<&'a KeptDiscussion>,
    pub standing: Standing,
}

#[derive(Default)]
struct Group<'a> {
    finding: Option<&'a Finding>,
    asked: Option<&'a AskedFinding>,
    own: Option<&'a ReviewComment>,
    gone: bool,
    /// By the user, who does not lose it when the agent has it no more.
    rated: bool,
    questions: Vec<&'a Thread>,
    comments: Vec<&'a ReviewComment>,
    discussion: Option<&'a KeptDiscussion>,
}

#[derive(Default)]
struct Groups<'a> {
    order: Vec<String>,
    by_key: HashMap<String, Group<'a>>,
    /// The discussions that are in a group, and in which.
    owners: HashMap<&'a str, String>,
}

pub(crate) fn finding_key(id: &str) -> String {
    format!("finding:{id}")
}

pub(crate) fn discussion_key(id: &str) -> String {
    format!("discussion:{id}")
}

fn comment_key(id: &str) -> String {
    format!("comment:{id}")
}

fn posted_in(comment: &ReviewComment) -> Option<&str> {
    comment.posted()?.discussion.as_deref()
}

/// Not where it was put, by a reading long enough after.
fn is_deleted(comment: &ReviewComment, kept: &KeptDiscussions) -> bool {
    let qcc_domain::CommentState::Sent { at, .. } = &comment.state else { return false };
    let Some((posted, read_at)) = posted_in(comment).zip(kept.read_at) else { return false };
    !kept.cut && read_at > at + LISTED_MS && kept.discussion(posted).is_none()
}

impl<'a> Groups<'a> {
    fn at(&mut self, key: &str) -> &mut Group<'a> {
        if !self.by_key.contains_key(key) {
            self.order.push(key.to_owned());
        }
        self.by_key.entry(key.to_owned()).or_default()
    }

    fn of_finding(
        &mut self,
        id: &str,
        asked: Option<&'a AskedFinding>,
        finding: Option<&'a Finding>,
    ) -> String {
        let key = finding_key(id);
        let group = self.at(&key);
        if group.finding.is_none() {
            group.gone = true;
            group.asked = group.asked.or(asked);
            group.finding = finding;
        }
        key
    }

    /// A discussion is in one thread: with what the user sent it from, else with the finding
    /// the agent says it is about, else by itself.
    fn take(&mut self, discussion: Option<&str>, key: &str, kept: &'a KeptDiscussions) {
        let Some(found) = discussion.and_then(|id| kept.discussion(id)) else { return };
        let id = found.discussion.id.as_str();
        if self.owners.contains_key(id) || self.at(key).discussion.is_some() {
            return;
        }
        self.at(key).discussion = Some(found);
        self.owners.insert(id, key.to_owned());
    }

    fn of_discussion(&mut self, id: &str, kept: &'a KeptDiscussions) -> &mut Group<'a> {
        let key = self.owners.get(id).cloned().unwrap_or_else(|| discussion_key(id));
        let group = self.at(&key);
        if group.discussion.is_none() {
            group.discussion = kept.discussion(id);
        }
        group
    }
}

/// `questions`: those the user asked about the review and did not delete.
pub(crate) fn review_threads<'a>(
    review: &'a Thread,
    questions: &[&'a Thread],
    kept: &'a KeptDiscussions,
) -> Vec<ReviewThread<'a>> {
    let prereview = review.prereview.as_ref();
    let found = || prereview.into_iter().flat_map(|prereview| prereview.findings());
    let mut groups = Groups::default();
    for finding in found() {
        groups.at(&finding_key(&finding.id)).finding = Some(finding);
    }

    let comments = &review.review_comments;
    let begun: HashSet<&str> =
        comments.iter().filter(|c| c.is_own()).map(|c| c.id.as_str()).collect();
    let mut asked = HashMap::new();
    let of_host = |question: &qcc_domain::ThreadQuestion| {
        let there = question.discussion.as_deref().and_then(|id| kept.discussion(id));
        there.filter(|_| question.finding.is_none()).map(|kept| kept.discussion.id.as_str())
    };
    for thread in questions {
        let Some(question) = &thread.question else { continue };
        if of_host(question).is_some() {
            continue;
        }
        let key = match (&question.finding, question.about_comment.as_deref()) {
            (Some(finding), _) => groups.of_finding(&finding.id, Some(finding), None),
            (None, Some(comment)) if begun.contains(comment) => comment_key(comment),
            (None, _) => format!("question:{}", thread.id),
        };
        groups.at(&key).questions.push(thread);
        asked.insert(&thread.id, key);
    }
    for comment in comments {
        let key = match &comment.subject {
            CommentSubject::Discussion { .. } => continue,
            CommentSubject::Own { .. } => {
                let key = comment_key(&comment.id);
                let is_there = comment.is_decided() && !is_deleted(comment, kept);
                if !groups.by_key.contains_key(&key) && !is_there {
                    continue;
                }
                groups.at(&key).own = Some(comment);
                key
            }
            _ if !comment.is_decided() => continue,
            CommentSubject::Finding { finding } => {
                groups.of_finding(&finding.id, None, Some(finding))
            }
            CommentSubject::Question { thread, .. } => {
                asked.get(thread).cloned().unwrap_or_else(|| format!("question:{thread}"))
            }
        };
        if comment.is_decided() {
            groups.at(&key).comments.push(comment);
        }
        groups.take(posted_in(comment), &key, kept);
    }
    for finding in kept.severities.values().filter_map(|own| own.finding.as_deref()) {
        // Where it is about a discussion, that is what stays, and it has the severity too.
        if finding.discussion.as_deref().is_none_or(|id| kept.discussion(id).is_none()) {
            let key = groups.of_finding(&finding.id, None, Some(finding));
            groups.at(&key).rated = true;
        }
    }
    for finding in found() {
        groups.take(finding.discussion.as_deref(), &finding_key(&finding.id), kept);
    }
    for one in &kept.discussions {
        groups.of_discussion(&one.discussion.id, kept);
    }
    for thread in questions {
        if let Some(id) = thread.question.as_ref().and_then(of_host) {
            groups.of_discussion(id, kept).questions.push(thread);
        }
    }
    for comment in comments.iter().filter(|comment| comment.is_decided()) {
        if let Some(id) = comment.answers_in()
            && (kept.discussion(id).is_some() || comment.posted().is_none())
        {
            groups.of_discussion(id, kept).comments.push(comment);
        }
    }

    let Groups { order, mut by_key, .. } = groups;
    let shown: HashSet<String> = order.iter().cloned().collect();
    let threads = order.into_iter().filter_map(|key| {
        let group = by_key.remove(&key)?;
        thread_of(key, group, review)
    });
    let dismissed = prereview.into_iter().flat_map(|prereview| &prereview.dismissed);
    let gone = dismissed.filter(|finding| !shown.contains(&finding_key(&finding.id)));
    let gone = gone.map(|finding| {
        let key = finding_key(&finding.id);
        ReviewThread {
            names: vec![key.clone()],
            key,
            finding: Some(finding),
            asked: None,
            questions: Vec::new(),
            comments: Vec::new(),
            discussion: None,
            standing: Standing::Gone,
        }
    });
    threads.chain(gone).collect()
}

fn thread_of<'a>(key: String, group: Group<'a>, review: &Thread) -> Option<ReviewThread<'a>> {
    let Group { finding, asked, own, gone, rated, questions, mut comments, discussion } = group;
    if comments.is_empty() {
        comments.extend(own);
    }
    let of_finding = finding.map(|finding| &finding.id).or(asked.map(|asked| &asked.id));
    let is_dismissed = of_finding.is_some_and(|id| {
        review.prereview.as_ref().is_some_and(|prereview| prereview.is_dismissed(id))
    });
    let talked_out = !questions.is_empty()
        && questions.iter().all(|thread| {
            thread.status != ThreadStatus::Active
                && thread.question.as_ref().is_some_and(|question| question.done)
        });
    // The user was through with a finding that is no more.
    let is_left_over = gone && !rated && comments.is_empty() && discussion.is_none();
    if is_left_over && (questions.is_empty() || (is_dismissed && talked_out)) {
        return None;
    }
    let foreign = key.starts_with("discussion:");
    let standing = match discussion.map(|kept| &kept.discussion) {
        Some(said) if said.resolution.is_some() && said.is_resolved() => Standing::Closed,
        Some(said) if said.resolution.is_some() => Standing::Open,
        _ if of_finding.is_some() && is_dismissed => Standing::Closed,
        _ if of_finding.is_none() && !foreign && talked_out => Standing::Closed,
        Some(_) if foreign => Standing::Note,
        _ => Standing::Open,
    };
    let mut names = vec![key.clone()];
    names.extend(questions.iter().map(|thread| format!("question:{}", thread.id)));
    names.extend(discussion.map(|kept| discussion_key(&kept.discussion.id)));
    let mut known = HashSet::new();
    names.retain(|name| known.insert(name.clone()));
    Some(ReviewThread { key, names, finding, asked, questions, comments, discussion, standing })
}

impl<'a> ReviewThread<'a> {
    pub fn place(&self) -> Option<&'a CodePlace> {
        let asked = || self.questions.iter().find_map(|t| t.question.as_ref()?.place.as_ref());
        let written = || self.comments.iter().find_map(|comment| comment.place());
        let finding = self.finding.and_then(|finding| finding.place.as_ref());
        finding.or_else(asked).or_else(written).or_else(|| self.discussion?.code.as_ref())
    }

    /// In a line.
    pub fn title(&self) -> &'a str {
        if let Some(finding) = self.finding {
            return &finding.title;
        }
        if let Some(asked) = self.asked {
            return &asked.title;
        }
        let said = self.discussion.and_then(|kept| kept.discussion.notes.first());
        let said = said.map(|note| note.text.as_str());
        let asked = || self.questions.first().and_then(|thread| thread.title.as_deref());
        let written = || self.comments.first().map(|comment| comment.text.as_str());
        let text = said.or_else(asked).or_else(written).unwrap_or_default();
        text.lines().find(|line| line.chars().any(char::is_alphanumeric)).unwrap_or_default()
    }

    /// How serious the user says it is, if they do.
    pub fn own_severity<'k>(&self, kept: &'k KeptDiscussions) -> Option<&'k OwnSeverity> {
        self.latest(&kept.severities, |own| own.at)
    }

    pub fn severity(&self, kept: &KeptDiscussions) -> Option<Severity> {
        match self.own_severity(kept) {
            Some(own) => own.severity,
            None => self.finding.map(|finding| finding.severity),
        }
    }

    /// What was written to the author and is not on the code host yet.
    pub fn drafts(&self) -> impl Iterator<Item = &'a str> {
        let unsent = self.comments.iter().filter(|comment| comment.posted().is_none());
        unsent.map(|comment| comment.text.as_str()).filter(|text| !text.is_empty())
    }

    /// Of the values kept by the names of threads, the latest of this one.
    pub fn latest<'k, T>(
        &self,
        kept: &'k BTreeMap<String, T>,
        at: impl Fn(&T) -> u64,
    ) -> Option<&'k T> {
        self.names.iter().filter_map(|name| kept.get(name)).max_by_key(|one| at(one))
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Fixture {
        review: Thread,
        questions: Vec<Thread>,
        kept: KeptDiscussions,
        threads: Vec<Expected>,
    }

    #[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
    struct Expected {
        names: Vec<String>,
        status: String,
    }

    #[test]
    fn threads_are_put_together_as_the_app_does_it() {
        let text = include_str!("../fixtures/review-threads.json");
        let Fixture { review, questions, kept, mut threads } =
            serde_json::from_str(text).expect("a fixture");
        let questions: Vec<&Thread> = questions.iter().collect();
        let here = review_threads(&review, &questions, &kept);
        let mut here: Vec<Expected> = here
            .into_iter()
            .filter_map(|thread| {
                let status = match thread.standing {
                    Standing::Open => "open",
                    Standing::Closed => "closed",
                    Standing::Note => "note",
                    Standing::Gone => return None,
                };
                Some(Expected { names: thread.names, status: status.into() })
            })
            .collect();
        here.sort();
        threads.sort();
        assert_eq!(here, threads);
    }
}
