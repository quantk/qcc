//! The comments of a review sent to the author together, and the user's approval of the
//! change. Both are the plugin's to carry out; here is what is kept of them.
//!
//! What goes out is in the journal before the plugin is asked, each comment by itself, so
//! one that nobody saw arrive is looked for like any other. Of an approval
//! only the commit is kept: whether it stands is asked of the code host.

use std::time::Duration;

use qcc_domain::{
    ApprovalOutcome, CommentOutcome, EventPayload, ReviewApproval, ReviewSubmission,
    SubmissionOutcome, SubmissionProblem, SubmissionProblemKind, SubmissionState, Submitted,
    SubmittedComment, ThreadId, ThreadReview,
};
use qcc_plugin_host::{Outcome, PluginError, PluginHandle, PluginRequest, ReviewRequest};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, ReviewApproveParams, ReviewApproveResult, ReviewBegunResult, ReviewCommentRef,
    ReviewSubmitParams, ReviewThread, ThreadResult,
};

use super::review_comments::{invalid, over};
use super::reviews::{ONE_TIMEOUT, ask, wrong_answer};
use super::{Command, Core, Responder, now_ms, thread_not_found};

/// A plugin may upload the comments one by one before it publishes them.
const SUBMIT_TIMEOUT: Duration = Duration::from_secs(300);
/// The plugin approves, and looks how it stands if it got no answer.
const APPROVE_TIMEOUT: Duration = Duration::from_secs(90);
const MAX_COMMENTS: usize = 100;

fn plugin_failed(message: String) -> RpcError {
    RpcError::new(codes::PLUGIN_ERROR, message)
}

fn nothing_sent(kind: SubmissionProblemKind, message: String) -> SubmissionState {
    SubmissionState::Stopped { problem: SubmissionProblem { kind, message } }
}

impl Core {
    fn reviewed_by(&self, id: &ThreadId) -> Result<(ThreadReview, PluginHandle), RpcError> {
        self.check_open(id)?;
        let thread = self.supervisor.thread(id).ok_or_else(|| thread_not_found(id))?;
        let review = thread.review.clone();
        let review = review.ok_or_else(|| invalid(format!("thread {id} is not a review")))?;
        let plugin = self.review_source(&review.plugin)?;
        Ok((review, plugin))
    }

    fn record_submission(&mut self, id: &ThreadId, submission: Option<ReviewSubmission>) {
        if let Ok(engine) = self.supervisor.engine(id) {
            let payload = EventPayload::ReviewSubmissionChanged { submission };
            let events = engine.record(payload, now_ms());
            self.commit(events);
        }
    }

    fn submission(&self, id: &ThreadId) -> Option<&ReviewSubmission> {
        self.supervisor.thread(id)?.review_submission.as_ref()
    }

    pub(super) fn review_begun(&self, p: ReviewThread, responder: Responder) {
        let (review, plugin) = match self.reviewed_by(&p.thread_id) {
            Ok(found) => found,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        tokio::spawn(async move {
            let request = ReviewRequest::Begun { id: review.id };
            responder.reply(match ask(&plugin, request, ONE_TIMEOUT).await {
                Ok(Outcome::ReviewBegun(comments)) => Ok(ReviewBegunResult { comments }),
                Ok(other) => Err(plugin_failed(wrong_answer(&plugin, &other))),
                Err(error) => Err(plugin_failed(error)),
            });
        });
    }

    pub(super) fn review_submit(
        &mut self,
        p: ReviewSubmitParams,
    ) -> Result<ThreadResult, RpcError> {
        let ReviewSubmitParams { thread_id: id, head, comments, begun, approve } = p;
        self.check_open(&id)?;
        if let Some(under_way) = self.submission(&id).filter(|known| known.is_sending()) {
            let same = under_way.approve == approve
                && under_way.comments.iter().eq(comments.iter().map(|one| &one.comment));
            if same {
                return self.thread_result(&id);
            }
            let message = "other comments are being sent; wait until they are through";
            return Err(RpcError::new(codes::THREAD_BUSY, message));
        }
        if comments.is_empty() {
            return Err(invalid("there are no comments to send"));
        }
        if comments.len() > MAX_COMMENTS {
            return Err(invalid(format!("at most {MAX_COMMENTS} comments are sent together")));
        }
        let review = self.review_seen_at(&id, &head)?;
        let plugin = self.review_source(&review.plugin)?;
        let mut leaving = Vec::new();
        for one in &comments {
            let name = ReviewCommentRef { thread_id: id.clone(), comment: one.comment.clone() };
            leaving.push(self.comment_to_send(&name, &one.text, &one.target)?);
        }
        let names: Vec<String> = comments.iter().map(|one| one.comment.clone()).collect();
        if (1..names.len()).any(|at| names[..at].contains(&names[at])) {
            return Err(invalid("a comment is named twice"));
        }

        let at = now_ms();
        let submission = ReviewSubmission {
            at,
            comments: names.clone(),
            begun: u32::try_from(begun.len()).unwrap_or(u32::MAX),
            approve,
            state: SubmissionState::Sending,
        };
        self.record_submission(&id, Some(submission));
        for (comment, one) in leaving.into_iter().zip(&comments) {
            self.comment_leaves(&id, comment, at, one.target.clone());
        }
        let submitted = |one: qcc_protocol::methods::ReviewSubmitComment| SubmittedComment {
            text: one.text,
            target: one.target,
        };
        let request = ReviewRequest::Submit {
            id: review.id,
            head,
            comments: comments.into_iter().map(submitted).collect(),
            begun,
            approve,
        };
        let result = self.thread_result(&id);

        let commands = self.commands.clone();
        tokio::spawn(async move {
            let outcome = submit(&plugin, request, names.len(), approve).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.submitted(&id, at, outcome);
            })));
        });
        result
    }

    /// `outcome`: an error means that nothing was sent.
    fn submitted(&mut self, id: &ThreadId, at: u64, outcome: Result<SubmissionOutcome, String>) {
        let known = self.submission(id).filter(|known| known.at == at && known.is_sending());
        let Some(mut submission) = known.cloned() else { return };
        let Some(review) = self.supervisor.thread(id).and_then(|thread| thread.review.clone())
        else {
            return;
        };
        let mut comments = Vec::new();
        submission.state = match outcome {
            Ok(SubmissionOutcome::Sent(sent)) => {
                comments = sent.comments;
                comments.resize_with(submission.comments.len(), || {
                    CommentOutcome::Unsure(format!(
                        "{} did not say what became of it.",
                        review.plugin
                    ))
                });
                SubmissionState::Done { begun_left: sent.begun_left, approval: sent.approval }
            }
            Ok(SubmissionOutcome::Behind) => nothing_sent(
                SubmissionProblemKind::Behind,
                format!(
                    "{} has newer commits than the review, so nothing was sent. Update, and see \
                     whether the comments still hold.",
                    review.label
                ),
            ),
            Ok(SubmissionOutcome::Over(state)) => {
                self.review_state_seen(&review.plugin, &review.id, state);
                nothing_sent(SubmissionProblemKind::Over, over(&review, state, "the comments were"))
            }
            Ok(SubmissionOutcome::BegunChanged) => nothing_sent(
                SubmissionProblemKind::BegunChanged,
                "The drafts you began on the site are not those you saw here, so nothing was \
                 sent. Look at them and send again."
                    .to_owned(),
            ),
            Err(message) => nothing_sent(SubmissionProblemKind::Unsent, message),
        };
        comments.resize(submission.comments.len(), CommentOutcome::Held);
        for (name, outcome) in submission.comments.iter().zip(comments) {
            self.comment_sent(id, name, at, Ok(outcome));
        }
        self.record_submission(id, Some(submission));
        self.discussions_outdated(id);
    }

    /// The review went on: what came of the last time is no news any more.
    pub(super) fn forget_submission(&mut self, id: &ThreadId) {
        if self.submission(id).is_some_and(|known| !known.is_sending()) {
            self.record_submission(id, None);
        }
    }

    /// Those the last run of the daemon left on their way. Their comments are looked for by
    /// themselves.
    pub(super) fn settle_left_submissions(&mut self) {
        let left = self.supervisor.threads().filter_map(|thread| {
            let submission = thread.review_submission.clone();
            Some((thread.id.clone(), submission.filter(ReviewSubmission::is_sending)?))
        });
        for (id, mut submission) in left.collect::<Vec<_>>() {
            let approval = submission.approve.then(|| ApprovalOutcome::Unsure {
                message: "qcc was stopped before it knew".to_owned(),
            });
            submission.state = SubmissionState::Done { begun_left: 0, approval };
            self.record_submission(&id, Some(submission));
        }
    }

    pub(super) fn review_approval(&self, p: ReviewThread, responder: Responder) {
        let (review, plugin) = match self.reviewed_by(&p.thread_id) {
            Ok(found) => found,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let approval = approval(&plugin, &review.id).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                if let Ok(approval) = &approval {
                    core.review_state_seen(&review.plugin, &review.id, approval.state);
                }
                responder.reply(approval.map_err(plugin_failed));
            })));
        });
    }

    pub(super) fn review_approve(&self, p: ReviewApproveParams, responder: Responder) {
        let asked = self
            .review_seen_at(&p.thread_id, &p.head)
            .and_then(|review| Ok((self.review_source(&review.plugin)?, review.id)));
        match asked {
            Ok((plugin, id)) => {
                let (thread, head, commands) = (p.thread_id, p.head.clone(), self.commands.clone());
                decide(plugin, id, Some(p.head), responder, move || {
                    let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                        if let Ok(engine) = core.supervisor.engine(&thread) {
                            let approved = EventPayload::ReviewApproved { head };
                            let events = engine.record(approved, now_ms());
                            core.commit(events);
                        }
                    })));
                });
            }
            Err(error) => responder.reply::<Empty>(Err(error)),
        }
    }

    pub(super) fn review_take_back_approval(&self, p: ReviewThread, responder: Responder) {
        match self.reviewed_by(&p.thread_id) {
            Ok((review, plugin)) => decide(plugin, review.id, None, responder, || {}),
            Err(error) => responder.reply::<Empty>(Err(error)),
        }
    }
}

/// An error means that nothing was sent; a plugin that is silent or gone says nothing of
/// the kind.
async fn submit(
    plugin: &PluginHandle,
    request: ReviewRequest,
    count: usize,
    approve: bool,
) -> Result<SubmissionOutcome, String> {
    let call = plugin.call(PluginRequest::Review(request));
    let message = match tokio::time::timeout(SUBMIT_TIMEOUT, call).await {
        Ok(Ok(Outcome::ReviewSubmitted(outcome))) => return Ok(outcome),
        Ok(Ok(other)) => wrong_answer(plugin, &other),
        Ok(Err(PluginError::Rejected(message))) => return Err(message),
        Ok(Err(error)) => error.to_string(),
        Err(_) => silent(plugin, SUBMIT_TIMEOUT),
    };
    Ok(SubmissionOutcome::Sent(Submitted {
        comments: vec![CommentOutcome::Unsure(message.clone()); count],
        begun_left: 0,
        approval: approve.then_some(ApprovalOutcome::Unsure { message }),
    }))
}

fn silent(plugin: &PluginHandle, waited: Duration) -> String {
    format!("{} did not answer within {} s", plugin.id(), waited.as_secs())
}

async fn approval(plugin: &PluginHandle, id: &str) -> Result<ReviewApproval, String> {
    match ask(plugin, ReviewRequest::Approval { id: id.to_owned() }, ONE_TIMEOUT).await? {
        Outcome::ReviewApproval(approval) => Ok(approval),
        other => Err(wrong_answer(plugin, &other)),
    }
}

/// Approve of `head`, or take the approval back without one, and tell how it stands then.
fn decide(
    plugin: PluginHandle,
    id: String,
    head: Option<String>,
    responder: Responder,
    done: impl FnOnce() + Send + 'static,
) {
    tokio::spawn(async move {
        let approves = head.is_some();
        let request = match head {
            Some(head) => ReviewRequest::Approve { id: id.clone(), head },
            None => ReviewRequest::TakeBackApproval { id: id.clone() },
        };
        let call = plugin.call(PluginRequest::Review(request));
        let outcome = match tokio::time::timeout(APPROVE_TIMEOUT, call).await {
            Ok(Ok(Outcome::ReviewApproved(outcome))) => outcome,
            Ok(Ok(other)) => ApprovalOutcome::Unsure { message: wrong_answer(&plugin, &other) },
            Ok(Err(PluginError::Rejected(message))) => ApprovalOutcome::Refused { message },
            Ok(Err(error)) => ApprovalOutcome::Unsure { message: error.to_string() },
            Err(_) => ApprovalOutcome::Unsure { message: silent(&plugin, APPROVE_TIMEOUT) },
        };
        let approval = approval(&plugin, &id).await.ok();
        let outcome = match (outcome, &approval) {
            (ApprovalOutcome::Unsure { message }, Some(now)) if now.by_me != approves => {
                ApprovalOutcome::Refused { message }
            }
            (ApprovalOutcome::Unsure { .. }, Some(_)) => ApprovalOutcome::Done,
            (outcome, _) => outcome,
        };
        if outcome == ApprovalOutcome::Done {
            done();
        }
        responder.reply(Ok(ReviewApproveResult { outcome, approval }));
    });
}
