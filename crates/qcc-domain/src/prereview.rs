//! What an agent found in a change before the user reads it: the pre-review of a review
//! thread. The agent's words are kept as it gave them; which lines they stand under, qcc
//! looked up in the change itself.

use serde::{Deserialize, Serialize};

use crate::review::CodePlace;

/// Everything about the pre-review of a review, for as long as the review is there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ThreadPrereview {
    /// The latest one asked for. Absent once the user took the wish for it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<PrereviewRun>,
    /// How many were asked for: what the next one is numbered after.
    #[serde(default)]
    pub runs: u32,
    /// The latest result there is. It stays while another run goes, and when that one
    /// comes to nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<PrereviewReport>,
    /// What was found in the commits after it, which are checked by themselves, or without
    /// any pre-review. The next result is of the whole change and takes the place of both.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<Finding>,
    /// How many times something was added: the ids of the next are made after it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub additions: u32,
    /// What the user put aside, in this result or an earlier one, by [`Finding::id`]: a
    /// later run that finds the same leaves it aside.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dismissed: Vec<Finding>,
    /// No thread with a severity is shown but for those something goes on in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Those as serious as these are not shown either. Kept while all are `hidden`, to go
    /// back to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_severities: Vec<Severity>,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

impl ThreadPrereview {
    pub fn set_run(&mut self, run: Option<&PrereviewRun>) {
        self.runs = self.runs.max(run.map_or(0, |run| run.number));
        self.run = run.cloned();
    }

    pub fn set_report(&mut self, report: &PrereviewReport) {
        self.report = Some(report.clone());
        self.added.clear();
        if let Some(run) = &mut self.run {
            run.state = PrereviewState::Reported;
        }
    }

    pub fn add(&mut self, findings: &[Finding]) {
        self.additions += 1;
        for finding in findings {
            self.added.retain(|known| known.id != finding.id);
            self.added.push(finding.clone());
        }
    }

    /// What the change is found to have as it is now, skipped or not.
    pub fn findings(&self) -> impl Iterator<Item = &Finding> {
        self.report.iter().flat_map(|report| &report.findings).chain(&self.added)
    }

    pub fn set_dismissed(&mut self, finding: &Finding, dismissed: bool) {
        self.dismissed.retain(|known| known.id != finding.id);
        if dismissed {
            self.dismissed.push(finding.clone());
        }
    }

    /// The finding `id`, of the result there is or put aside before it.
    pub fn finding(&self, id: &str) -> Option<&Finding> {
        self.findings().chain(&self.dismissed).find(|finding| finding.id == id)
    }

    pub fn is_dismissed(&self, id: &str) -> bool {
        self.dismissed.iter().any(|finding| finding.id == id)
    }

    /// The agent is at it, or was when qcc last heard: whether its turn failed, was
    /// stopped or waits for the user is the thread's to tell.
    pub fn is_running(&self) -> bool {
        self.run.as_ref().is_some_and(|run| run.state == PrereviewState::Running)
    }

    pub fn is_waiting(&self) -> bool {
        self.run.as_ref().is_some_and(|run| run.state == PrereviewState::Waiting)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PrereviewRun {
    /// From 1, among those of the review.
    pub number: u32,
    /// The commit it reads.
    pub head: String,
    /// Milliseconds since the Unix epoch.
    pub started_at: u64,
    pub state: PrereviewState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PrereviewState {
    /// For the directory with the change.
    Waiting,
    Running,
    Reported,
    /// The agent answered, but not with a report qcc can read.
    Unread {
        /// What is wrong with it, in a sentence.
        problem: String,
        /// All it said last, as it said it.
        answer: String,
    },
    /// It could not be started.
    Refused {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PrereviewReport {
    /// The commit it is about.
    pub head: String,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    /// What the change does, in Markdown.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub touches: Vec<Touched>,
    /// The most serious first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
    /// What was looked at and is as it should be.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fine: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unchecked: Vec<String>,
}

/// Code the change is felt in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Touched {
    /// From the directory of the review, or what the agent called it.
    pub path: String,
    /// How.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub what: String,
    /// The change itself edits it.
    pub changed: bool,
    /// There is such a file.
    pub found: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Finding {
    /// Unique in the review, and the same in a later result that has it again.
    pub id: String,
    pub title: String,
    /// Markdown.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    pub severity: Severity,
    /// `bug`, `architecture`, `tests`, `security`, `question`, or a word of the agent's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// The agent saw it in the code. Otherwise it is a guess.
    pub seen: bool,
    /// Absent: it is about no lines, or about lines that are not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<CodePlace>,
    /// `place` is in a file the change does not edit, so the diff does not have it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside: bool,
    /// Where the agent said it is, when there are no such lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// `ReviewDiscussion::id` of the one where people talk of the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discussion: Option<String>,
}

/// The most serious first.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    High,
    Medium,
    Low,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(id: &str) -> Finding {
        Finding {
            id: id.into(),
            title: "t".into(),
            text: String::new(),
            severity: Severity::High,
            kind: "bug".into(),
            seen: true,
            place: None,
            outside: false,
            said: None,
            discussion: None,
        }
    }

    fn report(findings: Vec<Finding>) -> PrereviewReport {
        PrereviewReport {
            head: "a".into(),
            at: 1,
            summary: String::new(),
            touches: Vec::new(),
            findings,
            fine: Vec::new(),
            unchecked: Vec::new(),
        }
    }

    #[test]
    fn a_review_from_before_severities_were_hidden_reads_as_it_was() {
        let kept = r#"{"runs":1,"hidden":true}"#;
        let prereview: ThreadPrereview = serde_json::from_str(kept).unwrap();
        assert!(prereview.hidden && prereview.hidden_severities.is_empty());
        assert_eq!(serde_json::to_string(&prereview).unwrap(), kept);
        let event = r#"{"type":"review/findings_hidden","hidden":true}"#;
        let payload: crate::EventPayload = serde_json::from_str(event).unwrap();
        assert_eq!(serde_json::to_string(&payload).unwrap(), event);
    }

    #[test]
    fn what_was_dismissed_is_known_after_a_result_without_it() {
        let mut prereview = ThreadPrereview::default();
        prereview.set_report(&report(vec![finding("1-1"), finding("1-2")]));
        prereview.set_dismissed(&finding("1-1"), true);
        prereview.set_dismissed(&finding("1-1"), true);
        assert_eq!(prereview.dismissed.len(), 1);

        prereview.set_report(&report(vec![finding("1-2")]));
        assert!(prereview.is_dismissed("1-1") && !prereview.is_dismissed("1-2"));
        assert!(prereview.finding("1-1").is_some());
        prereview.set_dismissed(&finding("1-1"), false);
        assert!(prereview.finding("1-1").is_none());
    }

    #[test]
    fn what_was_added_goes_with_the_next_result() {
        let mut prereview = ThreadPrereview::default();
        prereview.set_report(&report(vec![finding("1-1")]));
        prereview.add(&[finding("c1-1")]);
        prereview.add(&[finding("c2-1")]);
        let ids = |prereview: &ThreadPrereview| -> Vec<String> {
            prereview.findings().map(|finding| finding.id.clone()).collect()
        };
        assert_eq!(ids(&prereview), ["1-1", "c1-1", "c2-1"]);
        assert!(prereview.finding("c1-1").is_some());
        prereview.set_report(&report(vec![finding("c1-1")]));
        assert_eq!((ids(&prereview), prereview.additions), (vec!["c1-1".to_owned()], 2));
    }

    #[test]
    fn runs_are_counted_past_one_taken_back() {
        let run = PrereviewRun {
            number: 2,
            head: "a".into(),
            started_at: 0,
            state: PrereviewState::Waiting,
        };
        let mut prereview = ThreadPrereview::default();
        prereview.set_run(Some(&run));
        assert!(prereview.is_waiting() && !prereview.is_running());
        prereview.set_run(None);
        assert_eq!((prereview.runs, &prereview.run), (2, &None));
    }
}
