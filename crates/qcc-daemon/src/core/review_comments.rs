//! What the reader of a change says to its author. The draft is written by an agent in a
//! hidden thread, as the answer to a question is; the text and what became of it are the
//! review's own, kept in its journal. Sending is the plugin's part: which server the change
//! is on and how it takes a comment is not known here.
//!
//! A comment is sent at most once. That it goes out is in the journal before the plugin is
//! asked, and one that nobody saw arrive is looked for on the server, never sent again by
//! itself.

use std::time::Duration;

use qcc_domain::{
    AskedFinding, CodePlace, CommentLink, CommentOutcome, CommentProblem, CommentProblemKind,
    CommentState, CommentSubject, CommentTarget, CommentWriting, EnvironmentChanges, EventPayload,
    Finding, ItemShape, PostedComment, ReviewComment, ReviewState, Thread, ThreadEvent, ThreadId,
    ThreadPrereview, ThreadQuestion, ThreadReview, ThreadState, TurnStatus, UserInput,
};
use qcc_plugin_host::{Outcome, PluginError, PluginHandle, PluginRequest, ReviewRequest};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, ReviewBeginCommentParams, ReviewBeginCommentResult, ReviewCommentAbout,
    ReviewCommentRef, ReviewDraftCommentParams, ReviewEditCommentParams, ReviewLinesUrlParams,
    ReviewLinesUrlResult, ReviewLinkCommentParams, ReviewRestoreCommentParams,
    ReviewRewriteCommentParams, ReviewSendCommentParams, SendMode, ThreadResult,
};

use super::questions::{DELETE_PATIENCE, NEVER_BEGAN, NewQuestion};
use super::reviews::{ONE_TIMEOUT, ask, wrong_answer};
use super::thread_events::clip;
use super::{Command, Core, Responder, now_ms, thread_not_found};
use crate::comment_draft::{self, Home, Said};
use crate::review_note;

/// The plugin reads the change, sends the comment and may have to place it anew.
const SEND_TIMEOUT: Duration = Duration::from_secs(100);
/// A server may still be at a request it did not answer: a comment that is not there this
/// long after is not coming.
const LOST_AFTER_MS: u64 = 60_000;
const TEXT_MAX_BYTES: usize = 100_000;
/// Of each thing said about a finding, and of the agent's words when it wrote no comment.
const SAID_MAX_CHARS: usize = 6_000;
/// The latest things said that go to the writer.
const SAID_MAX: usize = 20;

pub(super) fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(codes::INVALID_PARAMS, message)
}

fn not_as_seen() -> RpcError {
    invalid("the comment or the change is not what you saw any more; look at it and send again")
}

fn writer_busy() -> RpcError {
    RpcError::new(
        codes::THREAD_BUSY,
        "the agent is at the comment already; stop it, or wait until it is done",
    )
}

/// `text` as it is kept, if it can be a comment.
fn kept_text(text: &str) -> Result<&str, RpcError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(invalid("the comment is empty"));
    }
    if text.len() > TEXT_MAX_BYTES {
        return Err(invalid("the comment is too long"));
    }
    Ok(text)
}

fn begun(id: String, subject: CommentSubject) -> ReviewComment {
    ReviewComment {
        id,
        subject,
        wanted: false,
        text: String::new(),
        earlier: Vec::new(),
        written: false,
        yours: None,
        unlinked: false,
        link: None,
        writer: None,
        writing: None,
        state: CommentState::Draft,
        problem: None,
    }
}

/// None is ever deleted, so their number names the next one.
fn next_id(review: &Thread) -> String {
    format!("c{}", review.review_comments.len() + 1)
}

fn asked_for(how: Option<String>, answer: Option<ThreadId>) -> CommentWriting {
    CommentWriting { since: now_ms(), how, answer }
}

fn unwritten(message: impl Into<String>) -> Option<CommentProblem> {
    Some(CommentProblem { kind: CommentProblemKind::Unwritten, message: message.into() })
}

/// What the user asked in a thread, and the last word of each answer.
fn talk(events: Vec<ThreadEvent>) -> Vec<Said> {
    let mut talk: Vec<Said> = Vec::new();
    for event in events {
        let (by_user, text) = match event.payload {
            EventPayload::InputSubmitted { text, .. } => (true, text),
            EventPayload::ItemCompleted { item, .. } if item.parent.is_none() => match item.shape {
                ItemShape::AgentMessage { text } => (false, text),
                _ => continue,
            },
            _ => continue,
        };
        // Before its last message an agent tells what it is about to look at.
        if !by_user && talk.last().is_some_and(|last| !last.by_user) {
            talk.pop();
        }
        talk.push(Said { by_user, text: clip(text, SAID_MAX_CHARS) });
    }
    talk
}

/// What the agent said since then, the latest first.
fn said_since(events: Vec<ThreadEvent>, since: u64) -> Vec<String> {
    let texts = events.into_iter().rev().take_while(|event| event.ts >= since);
    let texts = texts.filter_map(|event| match event.payload {
        EventPayload::ItemCompleted { item, .. } if item.parent.is_none() => match item.shape {
            ItemShape::AgentMessage { text } => Some(text),
            _ => None,
        },
        _ => None,
    });
    texts.collect()
}

/// `what` was not sent.
pub(super) fn over(review: &ThreadReview, state: ReviewState, what: &str) -> String {
    let state = match state {
        ReviewState::Merged => "merged",
        ReviewState::Closed => "closed",
        ReviewState::Open => "open again",
    };
    format!("{} is {state}, so {what} not sent.", review.label)
}

impl Core {
    fn comment_of(&self, p: &ReviewCommentRef) -> Result<&ReviewComment, RpcError> {
        self.check_open(&p.thread_id)?;
        self.known_comment(&p.thread_id, &p.comment).ok_or_else(|| {
            invalid(format!("the review {} has no comment {:?}", p.thread_id, p.comment))
        })
    }

    pub(super) fn known_comment(&self, id: &ThreadId, comment: &str) -> Option<&ReviewComment> {
        let mut comments = self.supervisor.thread(id)?.review_comments.iter();
        comments.find(|known| known.id == comment)
    }

    /// The comment while it is still the user's to change.
    fn draft(&self, p: &ReviewCommentRef) -> Result<ReviewComment, RpcError> {
        let comment = self.comment_of(p)?;
        if !comment.is_draft() {
            return Err(invalid("the comment is sent, or on its way: it cannot change any more"));
        }
        Ok(comment.clone())
    }

    /// The agent may still come to a text by itself. One whose turn failed does not.
    pub(super) fn at_comment(&self, comment: &ReviewComment) -> bool {
        let failed = |writer| self.thread_state(writer) == Some(ThreadState::Failed);
        comment.is_being_written() && !comment.writer.as_ref().is_some_and(failed)
    }

    pub(super) fn record_comment(&mut self, id: &ThreadId, comment: ReviewComment) {
        if let Ok(engine) = self.supervisor.engine(id) {
            let comment = Box::new(comment);
            let events = engine.record(EventPayload::ReviewCommentChanged { comment }, now_ms());
            self.commit(events);
        }
    }

    pub(super) fn review_draft_comment(
        &mut self,
        p: ReviewDraftCommentParams,
    ) -> Result<ThreadResult, RpcError> {
        let ReviewDraftCommentParams { thread_id: id, about, text, write, answer } = p;
        let id = &id;
        self.check_open(id)?;
        let text = match text.trim() {
            "" => None,
            _ => Some(kept_text(&text)?.to_owned()),
        };
        let write = write || answer.is_some();
        let thread = self.supervisor.thread(id).ok_or_else(|| thread_not_found(id))?;
        let mut comment = match about {
            ReviewCommentAbout::Comment(name) => self.own_comment(id, &name)?.clone(),
            about => {
                let subject = self.comment_subject(id, about)?;
                let known = thread.review_comments.iter().find(|known| match &subject {
                    CommentSubject::Finding { finding } => known.is_about_finding(&finding.id),
                    CommentSubject::Question { thread, .. } => known.is_about_question(thread),
                    // What is said there already does not keep the user from saying more.
                    CommentSubject::Discussion { discussion, .. } => {
                        known.answers_in() == Some(discussion) && known.posted().is_none()
                    }
                    CommentSubject::Own { .. } => false,
                });
                known.cloned().unwrap_or_else(|| begun(next_id(thread), subject))
            }
        };
        if !comment.is_draft() {
            if text.is_none() && !write {
                return self.thread_result(id);
            }
            return Err(invalid("what you said last is sent, or still on its way"));
        }
        if text.is_none() && !write && comment.text.is_empty() && comment.writing.is_none() {
            return Err(invalid("there is no text yet, and the agent is not to write one"));
        }
        if write {
            self.review_in_use(id)?;
            self.check_answer(id, answer.as_ref())?;
            if self.at_comment(&comment) {
                return Err(writer_busy());
            }
        }
        let before = comment.clone();
        comment.wanted = true;
        if let Some(text) = text {
            self.type_comment(&mut comment, text);
        }
        let (name, subject) = (comment.id.clone(), comment.subject.clone());
        if write {
            self.discard_writer(&mut comment);
            self.begin_writing(id, comment, asked_for(None, answer));
        } else if comment != before {
            self.record_comment(id, comment);
        }
        self.take_up(id, &name, &subject);
        self.thread_result(id)
    }

    /// The comment, if the user began it by themselves.
    pub(super) fn own_comment(
        &self,
        id: &ThreadId,
        name: &str,
    ) -> Result<&ReviewComment, RpcError> {
        self.known_comment(id, name)
            .filter(|comment| comment.is_own())
            .ok_or_else(|| invalid(format!("the review {id} has no comment {name:?} of its own")))
    }

    pub(super) fn review_begin_comment(
        &mut self,
        p: ReviewBeginCommentParams,
    ) -> Result<ReviewBeginCommentResult, RpcError> {
        let ReviewBeginCommentParams { thread_id: id, place, text, write, severity } = p;
        if let Some(problem) = place.as_ref().and_then(CodePlace::problem) {
            return Err(invalid(problem));
        }
        let text = if write && text.trim().is_empty() { "" } else { kept_text(&text)? };
        let (thread, review) = self.review_in_use(&id)?;
        let subject = CommentSubject::Own { place, head: review.head.clone() };
        let name = next_id(thread);
        let comment =
            ReviewComment { wanted: true, text: text.to_owned(), ..begun(name.clone(), subject) };
        if write {
            self.begin_writing(&id, comment, asked_for(None, None));
        } else {
            self.record_comment(&id, comment);
        }
        if severity.is_some() {
            self.set_severity(&id, &ReviewCommentAbout::Comment(name.clone()).key(), severity)?;
        }
        Ok(ReviewBeginCommentResult { thread: self.thread_result(&id)?.thread, comment: name })
    }

    fn comment_subject(
        &self,
        id: &ThreadId,
        about: ReviewCommentAbout,
    ) -> Result<CommentSubject, RpcError> {
        let asked = match about {
            ReviewCommentAbout::Finding(finding) => {
                let finding = Box::new(self.finding(id, &finding)?);
                return Ok(CommentSubject::Finding { finding });
            }
            ReviewCommentAbout::Question(asked) => asked,
            ReviewCommentAbout::Comment(name) => {
                return Ok(self.own_comment(id, &name)?.subject.clone());
            }
            ReviewCommentAbout::Discussion(discussion) => {
                let kept = self.discussions_of(id);
                let known = kept.discussion(&discussion);
                let known = known.ok_or_else(|| invalid("the discussion is not there any more"))?;
                if !known.discussion.may_reply {
                    return Err(invalid("the code host does not let you answer there"));
                }
                return Ok(CommentSubject::Discussion { discussion, place: known.code.clone() });
            }
        };
        let question = self.question(&asked)?;
        let parent = self.supervisor.thread(&asked).and_then(|thread| thread.parent.as_ref());
        if parent != Some(id) || !question.is_asked() {
            return Err(invalid(format!("thread {asked} is not a question of the review {id}")));
        }
        // The answer belongs to the finding, and so does what is said of it, unless a later
        // pre-review dropped the finding.
        let finding = question.finding.as_ref();
        if let Some(finding) = finding.and_then(|asked| self.finding(id, &asked.id).ok()) {
            return Ok(CommentSubject::Finding { finding: Box::new(finding) });
        }
        Ok(CommentSubject::Question { thread: asked, place: question.place.clone() })
    }

    /// What is commented on is no longer passed over.
    fn take_up(&mut self, id: &ThreadId, comment: &str, subject: &CommentSubject) {
        match subject {
            CommentSubject::Finding { finding } => {
                let prereview = self.supervisor.thread(id).and_then(|t| t.prereview.as_ref());
                if prereview.is_some_and(|prereview| prereview.is_dismissed(&finding.id)) {
                    let finding = finding.as_ref().clone();
                    let payload = EventPayload::FindingDismissed { finding, dismissed: false };
                    if let Ok(engine) = self.supervisor.engine(id) {
                        let events = engine.record(payload, now_ms());
                        self.commit(events);
                    }
                }
            }
            CommentSubject::Question { thread, .. } => {
                self.reopen_question(thread);
            }
            CommentSubject::Own { .. } => {
                let asked = self.questions_of(id).filter(|thread| {
                    let question = thread.question.as_ref();
                    question.is_some_and(|q| q.about_comment.as_deref() == Some(comment))
                });
                for question in asked.map(|thread| thread.id.clone()).collect::<Vec<_>>() {
                    self.reopen_question(&question);
                }
            }
            // Whether it is resolved is the code host's to tell.
            CommentSubject::Discussion { .. } => return,
        }
        self.look_at_code(id);
    }

    fn reopen_question(&mut self, id: &ThreadId) {
        if let Ok(question) = self.question(id).cloned()
            && question.done
        {
            self.record_question(id, ThreadQuestion { done: false, ..question });
        }
    }

    /// The user passed over what a draft is about, which takes back the wish to send it.
    pub(super) fn pass_over(&mut self, id: &ThreadId, about: impl Fn(&ReviewComment) -> bool) {
        let comments = self.supervisor.thread(id).map(|thread| &thread.review_comments);
        let found = comments.into_iter().flatten().find(|comment| about(comment));
        if let Some(comment) = found.filter(|comment| comment.is_draft() && comment.wanted) {
            self.put_aside(id, comment.clone());
        }
    }

    pub(super) fn pass_over_question(&mut self, question: &ThreadId) {
        let review = self.supervisor.thread(question).and_then(|thread| thread.parent.clone());
        if let Some(review) = review {
            self.pass_over(&review, |comment| comment.is_about_question(question));
        }
    }

    /// The thread the question is in is closed, with the comment the user began it by.
    pub(super) fn pass_over_asked_of(&mut self, question: &ThreadId) {
        let thread = self.supervisor.thread(question);
        let asked = thread.and_then(|thread| {
            let comment = thread.question.as_ref()?.about_comment.clone()?;
            Some((thread.parent.clone()?, comment))
        });
        if let Some((review, asked)) = asked {
            self.pass_over(&review, |comment| comment.id == asked);
        }
    }

    pub(super) fn review_put_comment_aside(
        &mut self,
        p: ReviewCommentRef,
    ) -> Result<ThreadResult, RpcError> {
        let comment = self.draft(&p)?;
        if comment.wanted {
            self.put_aside(&p.thread_id, comment);
        }
        self.thread_result(&p.thread_id)
    }

    fn put_aside(&mut self, id: &ThreadId, mut comment: ReviewComment) {
        self.call_off_writing(&mut comment);
        comment.wanted = false;
        self.record_comment(id, comment);
    }

    /// What the agent would still write is not wanted. Its thread goes with it: what is
    /// left of its turn cannot be taken for the answer to the next wish then.
    pub(super) fn call_off_writing(&mut self, comment: &mut ReviewComment) {
        if comment.is_being_written() {
            self.discard_writer(comment);
        }
        comment.writing = None;
        if comment.problem.as_ref().is_some_and(|p| p.kind == CommentProblemKind::Unwritten) {
            comment.problem = None;
        }
    }

    fn discard_writer(&mut self, comment: &mut ReviewComment) {
        if let Some(writer) = comment.writer.take() {
            let (nobody, _) = Responder::internal();
            self.delete_question(writer, DELETE_PATIENCE, nobody);
        }
    }

    pub(super) fn review_stop_comment(
        &mut self,
        p: ReviewCommentRef,
    ) -> Result<ThreadResult, RpcError> {
        let mut comment = self.draft(&p)?;
        if comment.writing.is_some() {
            self.call_off_writing(&mut comment);
            // Without a text there was only the wish to have one written.
            comment.wanted &= !comment.text.is_empty();
            self.record_comment(&p.thread_id, comment);
        }
        self.thread_result(&p.thread_id)
    }

    pub(super) fn review_edit_comment(
        &mut self,
        p: ReviewEditCommentParams,
    ) -> Result<ThreadResult, RpcError> {
        let ReviewEditCommentParams { thread_id, comment, text } = p;
        let mut comment =
            self.draft(&ReviewCommentRef { thread_id: thread_id.clone(), comment })?;
        let text = kept_text(&text)?.to_owned();
        self.type_comment(&mut comment, text);
        self.record_comment(&thread_id, comment);
        self.thread_result(&thread_id)
    }

    /// The words of the user win over what the agent is writing.
    fn type_comment(&mut self, comment: &mut ReviewComment, text: String) {
        self.call_off_writing(comment);
        comment.type_text(text);
        comment.problem.take_if(|problem| problem.kind == CommentProblemKind::Unsent);
    }

    pub(super) fn review_link_comment(
        &mut self,
        p: ReviewLinkCommentParams,
    ) -> Result<ThreadResult, RpcError> {
        let ReviewLinkCommentParams { thread_id, comment, linked } = p;
        let mut comment =
            self.draft(&ReviewCommentRef { thread_id: thread_id.clone(), comment })?;
        if comment.unlinked == linked {
            comment.unlinked = !linked;
            self.record_comment(&thread_id, comment);
        }
        self.thread_result(&thread_id)
    }

    pub(super) fn review_lines_url(&self, p: ReviewLinesUrlParams, responder: Responder) {
        let asked = self.a_review(&p.thread_id).and_then(|thread| {
            let review = thread.review.as_ref();
            let review = review.ok_or_else(|| thread_not_found(&p.thread_id))?;
            Ok((review.id.clone(), self.review_source(&review.plugin)?))
        });
        let (id, plugin) = match asked {
            Ok(asked) => asked,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let ReviewLinesUrlParams { commit, path, first, last, .. } = p;
        tokio::spawn(async move {
            let request = ReviewRequest::LinesUrl { id, commit, path, first, last };
            responder.reply(match ask(&plugin, request, ONE_TIMEOUT).await {
                Ok(Outcome::ReviewLinesUrl(url)) => Ok(ReviewLinesUrlResult { url }),
                Ok(other) => Err(RpcError::new(codes::PLUGIN_ERROR, wrong_answer(&plugin, &other))),
                Err(error) => Err(RpcError::new(codes::PLUGIN_ERROR, error)),
            });
        });
    }

    pub(super) fn review_restore_comment(
        &mut self,
        p: ReviewRestoreCommentParams,
    ) -> Result<ThreadResult, RpcError> {
        let ReviewRestoreCommentParams { thread_id, comment, yours } = p;
        let p = ReviewCommentRef { thread_id, comment };
        let mut comment = self.draft(&p)?;
        if self.at_comment(&comment) {
            return Err(RpcError::new(codes::THREAD_BUSY, "the agent is changing the comment"));
        }
        let before = comment.text.clone();
        if yours {
            comment.restore_yours();
        } else {
            comment.restore();
        }
        if comment.text != before {
            self.call_off_writing(&mut comment);
            self.record_comment(&p.thread_id, comment);
        }
        self.thread_result(&p.thread_id)
    }

    pub(super) fn review_rewrite_comment(
        &mut self,
        p: ReviewRewriteCommentParams,
    ) -> Result<ThreadResult, RpcError> {
        let ReviewRewriteCommentParams { thread_id, comment, how, answer } = p;
        let mut comment =
            self.draft(&ReviewCommentRef { thread_id: thread_id.clone(), comment })?;
        if self.at_comment(&comment) {
            return Err(writer_busy());
        }
        self.review_in_use(&thread_id)?;
        self.check_answer(&thread_id, answer.as_ref())?;
        let how = how.map(|how| how.trim().to_owned()).filter(|how| !how.is_empty());
        comment.wanted = true;
        let writer = comment.writer.clone().filter(|writer| self.check_open(writer).is_ok());
        match (writer, how) {
            (Some(writer), Some(how)) => {
                let asked = asked_for(Some(how.clone()), None);
                let input = UserInput {
                    text: how,
                    notes: vec![review_note::rewrite(&comment.text)],
                    ..UserInput::default()
                };
                self.send_input(writer, input, SendMode::Queue)?;
                comment.writing = Some(asked);
                comment.problem = None;
                self.record_comment(&thread_id, comment);
            }
            (_, how) => {
                self.discard_writer(&mut comment);
                self.begin_writing(&thread_id, comment, asked_for(how, answer));
            }
        }
        self.thread_result(&thread_id)
    }

    /// Have a new agent write the comment, once it is known what the change has.
    fn begin_writing(&mut self, id: &ThreadId, mut comment: ReviewComment, asked: CommentWriting) {
        let since = asked.since;
        let name = comment.id.clone();
        comment.writing = Some(asked);
        comment.problem = None;
        self.record_comment(id, comment);
        let changes = self.change_under_review(id, Vec::new());
        let (id, commands) = (id.clone(), self.commands.clone());
        tokio::spawn(async move {
            let changes = changes.await.map(|(changes, _)| changes);
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                let known = core.known_comment(&id, &name).cloned();
                // It may have been called off, and asked for again, meanwhile.
                let Some(mut comment) = known.filter(|comment| {
                    comment.writing.as_ref().is_some_and(|writing| writing.since == since)
                }) else {
                    return;
                };
                match changes.and_then(|changes| core.start_writer(&id, &comment, &changes)) {
                    Ok(writer) => comment.writer = Some(writer),
                    Err(error) => comment.problem = unwritten(error.message),
                }
                core.record_comment(&id, comment);
            })));
        });
    }

    /// The question whose answer the comment is to be made of, if it is one of the review.
    fn check_answer(&self, id: &ThreadId, answer: Option<&ThreadId>) -> Result<(), RpcError> {
        let Some(answer) = answer else { return Ok(()) };
        let asked = self.questions_of(id).find(|thread| thread.id == *answer);
        let is_asked = |thread: &Thread| thread.question.as_ref().is_some_and(|q| q.is_asked());
        if !asked.is_some_and(is_asked) {
            return Err(invalid(format!("thread {answer} is not a question of the review {id}")));
        }
        Ok(())
    }

    /// The last word of the agent on a question.
    fn answer_of(&self, question: &ThreadId) -> Result<String, RpcError> {
        let thread = self.supervisor.thread(question);
        let said = thread.map(|thread| self.talk_of(&[thread])).unwrap_or_default();
        let answer = said.into_iter().rfind(|said| !said.by_user).map(|said| said.text);
        answer.ok_or_else(|| invalid("the agent has not answered that"))
    }

    fn start_writer(
        &mut self,
        id: &ThreadId,
        comment: &ReviewComment,
        changes: &EnvironmentChanges,
    ) -> Result<ThreadId, RpcError> {
        let (thread, review) = self.review_in_use(id)?;
        let answers_in = comment.answers_in();
        let finding = match answers_in {
            Some(discussion) => self.finding_with(thread, discussion),
            None => comment.finding(),
        };
        let place = comment.place().or_else(|| finding.and_then(|finding| finding.place.as_ref()));
        let outside = finding.is_some_and(|finding| finding.outside);
        let kept = self.discussions_of(id);
        let talk = self.talk_about(thread, comment);
        let draft = review_note::Draft {
            finding,
            place,
            talk: &talk,
            home: &match answers_in {
                Some(_) => Home::Discussion,
                None => Home::of(place, outside, changes),
            },
            discussions: review_note::Discussions { all: &kept.discussions, own: answers_in },
            own: comment.is_own(),
            prompt: self.settings.reviews.prompt(),
        };
        let mut note = review_note::comment(review, changes, &draft);
        let asked = comment.writing.as_ref();
        let how = asked.and_then(|writing| writing.how.as_deref());
        match (how, asked.and_then(|writing| writing.answer.as_ref())) {
            (Some(how), _) => note.push_str(&review_note::rewrite_of(&comment.text, how)),
            (None, Some(answer)) => {
                note.push_str(&review_note::pass_on(&self.answer_of(answer)?));
            }
            (None, None) if comment.text.is_empty() => {}
            (None, None) => note.push_str(&review_note::write_out(&comment.text)),
        }
        let question = ThreadQuestion {
            place: place.cloned(),
            finding: finding.map(|finding| AskedFinding {
                id: finding.id.clone(),
                title: finding.title.clone(),
                outside: finding.outside,
            }),
            discussion: answers_in.map(str::to_owned),
            about_comment: None,
            comment: Some(comment.id.clone()),
            check: None,
            head: review.head.clone(),
            done: false,
            deleted: false,
        };
        let text = "Write the comment to the author of the change.".to_owned();
        let fork = self.review_fork(id)?;
        let spawned = self.spawn_question(id, NewQuestion { question, text, note, fork })?;
        Ok(spawned.thread.id)
    }

    /// What was asked about the subject of `comment` on its card, and answered.
    fn talk_about(&self, review: &Thread, comment: &ReviewComment) -> Vec<Said> {
        let is_about = |thread: &&Thread| {
            thread.question.as_ref().is_some_and(|question| {
                if let Some(discussion) = comment.answers_in() {
                    let of = || self.discussion_of_question(review, &thread.id, question);
                    return question.is_asked() && of().as_deref() == Some(discussion);
                }
                let of_finding = question.finding.as_ref();
                question.is_asked()
                    && (comment.is_about_question(&thread.id)
                        || question.about_comment.as_ref() == Some(&comment.id)
                        || of_finding.is_some_and(|asked| comment.is_about_finding(&asked.id)))
            })
        };
        let mut asked: Vec<&Thread> = self.questions_of(&review.id).filter(is_about).collect();
        asked.sort_by_key(|thread| thread.created_at);
        self.talk_of(&asked)
    }

    /// What the user asked in these threads and was told, the oldest first.
    pub(super) fn talk_of(&self, asked: &[&Thread]) -> Vec<Said> {
        let mut said = Vec::new();
        for thread in asked {
            match self.store.events(&thread.id, 0) {
                Ok(events) => said.extend(talk(events)),
                Err(error) => {
                    tracing::warn!(thread = %thread.id, %error, "cannot read a question");
                }
            }
        }
        let over = said.len().saturating_sub(SAID_MAX);
        said.split_off(over)
    }

    /// The finding that is one thread with a discussion.
    fn finding_with<'a>(&'a self, review: &'a Thread, discussion: &str) -> Option<&'a Finding> {
        let sent = review.review_comments.iter().filter(|comment| {
            comment.posted().is_some_and(|p| p.discussion.as_deref() == Some(discussion))
        });
        let mut commented = sent.filter_map(ReviewComment::finding);
        let prereview = review.prereview.as_ref();
        let shown = prereview.into_iter().flat_map(ThreadPrereview::findings);
        let mut known = shown.chain(prereview.into_iter().flat_map(|p| &p.dismissed));
        commented
            .next()
            .or_else(|| known.find(|found| found.discussion.as_deref() == Some(discussion)))
    }

    /// Take the texts of the agents that are done with them.
    pub(super) fn settle_review_comments(&mut self) {
        let written = self.supervisor.threads().flat_map(|thread| {
            thread.review_comments.iter().filter_map(|comment| {
                let writer = comment.writer.as_ref().filter(|_| comment.is_being_written())?;
                let since = comment.writing.as_ref()?.since;
                let ended = self.supervisor.thread(writer).is_none_or(|writer| {
                    writer.archived || writer.last_turn_at.is_some_and(|at| at >= since)
                });
                // A turn that failed is the thread's to tell of, and to go on with once a
                // usage limit is over.
                let settled = matches!(
                    self.thread_state(writer),
                    None | Some(ThreadState::Idle | ThreadState::Archived)
                );
                (ended && settled && self.is_done(writer))
                    .then(|| (thread.id.clone(), comment.clone(), writer.clone(), since))
            })
        });
        for (id, mut comment, writer, since) in written.collect::<Vec<_>>() {
            let completed = self.supervisor.thread(&writer).is_some_and(|writer| {
                !writer.archived && writer.last_turn_status == Some(TurnStatus::Completed)
            });
            let events = match self.store.events(&writer, 0) {
                Ok(events) if completed => events,
                Ok(_) => Vec::new(),
                Err(error) => {
                    tracing::error!(thread = %writer, %error, "cannot read a comment");
                    Vec::new()
                }
            };
            let said = said_since(events, since);
            match comment_draft::read(&said) {
                Some(text) => {
                    comment.writing = None;
                    comment.write_text(text);
                }
                None => {
                    let last = said.into_iter().next().map(|said| clip(said, SAID_MAX_CHARS));
                    comment.problem =
                        unwritten(last.unwrap_or_else(|| {
                            "The agent was stopped before it was done.".to_owned()
                        }));
                }
            }
            self.record_comment(&id, comment);
        }
    }

    pub(super) fn review_send_comment(
        &mut self,
        p: ReviewSendCommentParams,
    ) -> Result<ThreadResult, RpcError> {
        let ReviewSendCommentParams { thread_id: id, comment, head, text, target, link } = p;
        let name = ReviewCommentRef { thread_id: id.clone(), comment };
        if !self.comment_of(&name)?.is_draft() {
            return self.thread_result(&id);
        }
        let comment = self.comment_to_send(&name, &text, &target, link.as_ref())?;
        let review = self.review_seen_at(&id, &head)?;
        let plugin = self.review_source(&review.plugin)?;
        let at = now_ms();
        let text = comment.sent_text();
        let request =
            ReviewRequest::Comment { id: review.id.clone(), head, text, target: target.clone() };
        let name = comment.id.clone();
        self.comment_leaves(&id, comment, at, target);
        let result = self.thread_result(&id);

        let commands = self.commands.clone();
        tokio::spawn(async move {
            let outcome = post(&plugin, request).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.comment_sent(&id, &name, at, outcome);
            })));
        });
        result
    }

    /// The review, if it still is at the commit the user looked at.
    pub(super) fn review_seen_at(
        &self,
        id: &ThreadId,
        head: &str,
    ) -> Result<ThreadReview, RpcError> {
        self.check_open(id)?;
        let thread = self.supervisor.thread(id).ok_or_else(|| thread_not_found(id))?;
        let review = thread.review.as_ref();
        let review = review.ok_or_else(|| invalid(format!("thread {id} is not a review")))?;
        if review.head != head { Err(not_as_seen()) } else { Ok(review.clone()) }
    }

    /// The draft, if it can go out as the user saw it, with the link they saw.
    pub(super) fn comment_to_send(
        &self,
        name: &ReviewCommentRef,
        text: &str,
        target: &CommentTarget,
        link: Option<&CommentLink>,
    ) -> Result<ReviewComment, RpcError> {
        let mut comment = self.draft(name)?;
        if let Some(problem) = target.problem() {
            return Err(invalid(problem));
        }
        let into = match target {
            CommentTarget::Discussion { discussion } => Some(discussion.as_str()),
            _ => None,
        };
        // What is said to one is not said to others, nor in the open under some line.
        if comment.answers_in() != into {
            return Err(not_as_seen());
        }
        if !comment.wanted || comment.text.is_empty() || self.at_comment(&comment) {
            return Err(invalid("there is no text to send yet"));
        }
        // Under its lines or in a discussion it says by itself what it is about.
        let is_apart = matches!(target, CommentTarget::Change | CommentTarget::File { .. });
        if comment.text != text || (link.is_some() && (comment.unlinked || !is_apart)) {
            return Err(not_as_seen());
        }
        if let Some(problem) = link.and_then(CommentLink::problem) {
            return Err(invalid(problem));
        }
        comment.link = link.map(CommentLink::to_markdown);
        Ok(comment)
    }

    /// Keep that it is on its way, before it is.
    pub(super) fn comment_leaves(
        &mut self,
        id: &ThreadId,
        mut comment: ReviewComment,
        at: u64,
        target: CommentTarget,
    ) {
        self.call_off_writing(&mut comment);
        comment.problem = None;
        comment.state = CommentState::Sending { at, target };
        self.record_comment(id, comment);
    }

    /// `outcome`: an error means that nothing was sent.
    pub(super) fn comment_sent(
        &mut self,
        id: &ThreadId,
        name: &str,
        sent_at: u64,
        outcome: Result<CommentOutcome, String>,
    ) {
        let Some(review) = self.supervisor.thread(id).and_then(|thread| thread.review.clone())
        else {
            return;
        };
        let Some(mut comment) = self.known_comment(id, name).cloned() else { return };
        let CommentState::Sending { at, target } = comment.state.clone() else { return };
        if at != sent_at {
            return;
        }
        let (kind, message) = match outcome {
            Ok(CommentOutcome::Posted(posted)) => {
                return self.comment_arrived(id, comment, posted);
            }
            Ok(CommentOutcome::Unsure(message)) => {
                // How long it may still take is counted from when it was given up.
                let at = now_ms();
                comment.state = CommentState::Unsure { at, target, message };
                self.record_comment(id, comment);
                let (nobody, _) = Responder::internal();
                return self.look_for_comment(id, name, nobody);
            }
            Ok(CommentOutcome::Behind) => (
                CommentProblemKind::Behind,
                format!(
                    "{} has newer commits than the review, so the comment was not sent. Update, \
                     and see whether it still holds.",
                    review.label
                ),
            ),
            Ok(CommentOutcome::Over(state)) => {
                self.review_state_seen(&review.plugin, &review.id, state);
                (CommentProblemKind::Over, over(&review, state, "the comment was"))
            }
            Ok(CommentOutcome::Misplaced(message)) => (CommentProblemKind::Misplaced, message),
            Ok(CommentOutcome::Refused(message)) | Err(message) => {
                (CommentProblemKind::Unsent, message)
            }
            Ok(CommentOutcome::Held) => {
                comment.state = CommentState::Draft;
                return self.record_comment(id, comment);
            }
        };
        comment.state = CommentState::Draft;
        comment.problem = Some(CommentProblem { kind, message });
        self.record_comment(id, comment);
    }

    fn comment_arrived(
        &mut self,
        id: &ThreadId,
        mut comment: ReviewComment,
        mut posted: PostedComment,
    ) {
        let (at, target) = match &comment.state {
            CommentState::Sending { at, target } | CommentState::Unsure { at, target, .. } => {
                (*at, target.clone())
            }
            CommentState::Draft | CommentState::Sent { .. } => return,
        };
        if let CommentTarget::Discussion { discussion } = &target {
            posted.discussion.get_or_insert_with(|| discussion.clone());
        }
        comment.state = CommentState::Sent { at, target, posted };
        comment.problem = None;
        self.discard_writer(&mut comment);
        self.record_comment(id, comment);
        self.discussions_outdated(id);
    }

    pub(super) fn review_check_comment(&mut self, p: ReviewCommentRef, responder: Responder) {
        match self.comment_of(&p) {
            Ok(_) => self.look_for_comment(&p.thread_id, &p.comment, responder),
            Err(error) => responder.reply::<Empty>(Err(error)),
        }
    }

    /// Find out whether an unsure comment arrived.
    fn look_for_comment(&mut self, id: &ThreadId, name: &str, responder: Responder) {
        let thread = self.supervisor.thread(id);
        let asked = thread.and_then(|thread| {
            let comments = &thread.review_comments;
            let comment = comments.iter().find(|comment| comment.id == name)?;
            let CommentState::Unsure { at, .. } = &comment.state else { return None };
            let known = comments.iter().filter_map(|comment| match &comment.state {
                CommentState::Sent { posted, .. } => Some(posted.id.clone()),
                _ => None,
            });
            let review = thread.review.as_ref()?;
            let request = ReviewRequest::FindComment {
                id: review.id.clone(),
                text: comment.sent_text(),
                since: *at,
                known: known.collect(),
            };
            Some((self.review_source(&review.plugin), request, *at))
        });
        let Some((plugin, request, at)) = asked else {
            return responder.reply(self.thread_result(id));
        };
        let (id, name, commands) = (id.clone(), name.to_owned(), self.commands.clone());
        tokio::spawn(async move {
            let found = match plugin {
                Ok(plugin) => match ask(&plugin, request, ONE_TIMEOUT).await {
                    Ok(Outcome::ReviewCommentFound(found)) => Ok(found),
                    Ok(other) => Err(wrong_answer(&plugin, &other)),
                    Err(error) => Err(error),
                },
                Err(error) => Err(error.message),
            };
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.looked_for_comment(&id, &name, at, found);
                responder.reply(core.thread_result(&id));
            })));
        });
    }

    fn looked_for_comment(
        &mut self,
        id: &ThreadId,
        name: &str,
        sent_at: u64,
        found: Result<Option<PostedComment>, String>,
    ) {
        let Some(mut comment) = self.known_comment(id, name).cloned() else { return };
        let CommentState::Unsure { at, target, message } = comment.state.clone() else { return };
        if at != sent_at {
            return;
        }
        // Two lost comments with the same words are not both the one that arrived.
        let taken = |posted: &PostedComment| {
            let thread = self.supervisor.thread(id);
            thread.into_iter().flat_map(|thread| &thread.review_comments).any(|comment| {
                matches!(&comment.state, CommentState::Sent { posted: other, .. } if other.id == posted.id)
            })
        };
        let message = match found {
            Ok(Some(posted)) if !taken(&posted) => {
                return self.comment_arrived(id, comment, posted);
            }
            Ok(_) if now_ms() >= at + LOST_AFTER_MS => {
                comment.state = CommentState::Draft;
                let message = "It did not arrive. You can send it again.".to_owned();
                let kind = CommentProblemKind::Unsent;
                comment.problem = Some(CommentProblem { kind, message });
                return self.record_comment(id, comment);
            }
            Ok(_) => {
                self.look_again_later(id, name, at);
                message
            }
            Err(error) => error,
        };
        let state = CommentState::Unsure { at, target, message };
        if comment.state != state {
            comment.state = state;
            self.record_comment(id, comment);
        }
    }

    fn look_again_later(&self, id: &ThreadId, name: &str, at: u64) {
        let wait = Duration::from_millis((at + LOST_AFTER_MS).saturating_sub(now_ms()));
        let (id, name, commands) = (id.clone(), name.to_owned(), self.commands.clone());
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                let (nobody, _) = Responder::internal();
                core.look_for_comment(&id, &name, nobody);
            })));
        });
    }

    /// The review went on to another commit: what kept comments from being sent about the
    /// last one is over.
    pub(super) fn comments_moved(&mut self, id: &ThreadId) {
        self.forget_submission(id);
        let comments = self.supervisor.thread(id).map(|thread| thread.review_comments.clone());
        for mut comment in comments.unwrap_or_default() {
            if comment.is_draft()
                && comment.problem.take_if(|p| p.kind != CommentProblemKind::Unwritten).is_some()
            {
                self.record_comment(id, comment);
            }
        }
    }

    /// Comments the last run of the daemon left on their way or about to be written.
    pub(super) fn settle_left_comments(&mut self) {
        let left = self.supervisor.threads().flat_map(|thread| {
            thread.review_comments.iter().map(|comment| (thread.id.clone(), comment.clone()))
        });
        for (id, mut comment) in left.collect::<Vec<_>>() {
            match comment.state.clone() {
                CommentState::Sending { target, .. } => {
                    let message = "qcc was stopped while it was being sent.".to_owned();
                    let at = now_ms();
                    comment.state = CommentState::Unsure { at, target, message };
                    self.record_comment(&id, comment.clone());
                }
                CommentState::Unsure { .. } => {}
                CommentState::Draft | CommentState::Sent { .. } => {
                    let since = comment.writing.as_ref().map_or(0, |writing| writing.since);
                    let writer = comment.writer.as_ref();
                    if comment.is_being_written()
                        && writer.is_none_or(|writer| self.never_took_up(writer, since))
                    {
                        comment.problem = unwritten(NEVER_BEGAN);
                        self.record_comment(&id, comment);
                    }
                    continue;
                }
            }
            let (nobody, _) = Responder::internal();
            self.look_for_comment(&id, &comment.id, nobody);
        }
    }
}

/// An error means that nothing was sent; a plugin that is silent or gone says nothing of
/// the kind.
async fn post(plugin: &PluginHandle, request: ReviewRequest) -> Result<CommentOutcome, String> {
    let call = plugin.call(PluginRequest::Review(request));
    let unsure = |message: String| Ok(CommentOutcome::Unsure(message));
    match tokio::time::timeout(SEND_TIMEOUT, call).await {
        Ok(Ok(Outcome::ReviewComment(outcome))) => Ok(outcome),
        Ok(Ok(other)) => unsure(wrong_answer(plugin, &other)),
        Ok(Err(PluginError::Rejected(message))) => Err(message),
        Ok(Err(error)) => unsure(error.to_string()),
        Err(_) => {
            unsure(format!("{} did not answer within {} s", plugin.id(), SEND_TIMEOUT.as_secs()))
        }
    }
}
