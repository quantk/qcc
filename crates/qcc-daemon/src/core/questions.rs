//! Questions about a change under review. Each is a hidden thread under the review's,
//! in the same directory and in the mode the settings give reviews, so several run at
//! once, and what any thread has (its journal, stopping, a usage limit waited out) a
//! question has too.

use std::time::Duration;

use qcc_domain::{
    AskedFinding, ChangeScope, CodePlace, EnvironmentChanges, EnvironmentState, EventPayload,
    Finding, ForkOrigin, ReviewComment, Thread, ThreadEvent, ThreadId, ThreadPrereview,
    ThreadQuestion, ThreadReview, ThreadState, TurnStatus, history,
};
use qcc_plugin_host::{EnvironmentRequest, Outcome};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, ReviewAskParams, ReviewCommentAbout, ReviewDeleteQuestionParams,
    ReviewSetQuestionDoneParams, ThreadResult, ThreadSpawnParams,
};
use qcc_runtime::ForkStart;

use super::threads::SpawnOrigin;
use super::{
    Command, Core, QUERY_TIMEOUT, Responder, call_environment, environment_error, now_ms,
    thread_not_found,
};
use crate::review_note;

/// How long a question that is just starting or stopping may take before it is given
/// up to delete it, and how often it is looked at.
pub(super) const DELETE_PATIENCE: Duration = Duration::from_secs(30);
const DELETE_LOOK: Duration = Duration::from_millis(200);
/// Said of work for a review that a restart of the daemon cut off before its agent began.
pub(super) const NEVER_BEGAN: &str = "qcc was stopped before the agent could begin.";

/// A question as its thread is made.
pub(super) struct NewQuestion {
    pub question: ThreadQuestion,
    pub text: String,
    /// What the agent is told of the change along with it. Empty: `text` says it all.
    pub note: String,
    /// The end of the review's own conversation, which already knows the change.
    pub fork: Option<ForkStart>,
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(codes::INVALID_PARAMS, message)
}

/// The commit a review was at when its agent was last sent something.
fn told_in_review(events: &[ThreadEvent]) -> Option<String> {
    let (mut head, mut told) = (None, None);
    for event in events {
        match &event.payload {
            EventPayload::ReviewAttached { review } => head = Some(&review.head),
            // The agent of the conversation since knows of no commit yet.
            EventPayload::ConversationReset => told = None,
            EventPayload::InputSubmitted { .. } => told = head,
            _ => {}
        }
    }
    told.cloned()
}

/// The commit a question was asked at, and the notes that went with it.
fn asked_with(events: Vec<ThreadEvent>) -> Option<(String, Vec<String>)> {
    let (mut head, mut checks) = (None, false);
    for event in events {
        match event.payload {
            EventPayload::QuestionChanged { question } => {
                // What is to be checked is all in the message.
                checks = question.check.is_some();
                head.get_or_insert(question.head);
            }
            EventPayload::InputSubmitted { text, mut notes, .. } => {
                if checks {
                    notes.insert(0, text);
                }
                return Some((head?, notes));
            }
            _ => {}
        }
    }
    None
}

fn moved_on(review: &ThreadReview, told: &str) -> Option<String> {
    (review.head != told).then(|| review_note::moved(review, told))
}

impl Core {
    /// The review `id` is, if its files are there and stay as they are for now.
    pub(super) fn review_in_use(
        &self,
        id: &ThreadId,
    ) -> Result<(&Thread, &ThreadReview), RpcError> {
        self.check_open(id)?;
        let thread = self.supervisor.thread(id).ok_or_else(|| thread_not_found(id))?;
        let review = thread
            .review
            .as_ref()
            .ok_or_else(|| invalid(format!("thread {id} is not a review")))?;
        let ready = thread
            .environment
            .as_ref()
            .is_some_and(|environment| environment.state == EnvironmentState::Ready);
        if !ready {
            return Err(environment_error(format!("the files of {} are not here", review.label)));
        }
        if self.sessions.get(id).is_some_and(|session| session.updating) {
            return Err(RpcError::new(
                codes::THREAD_BUSY,
                format!(
                    "{} is being updated to its newest commit; try again in a moment",
                    review.label
                ),
            ));
        }
        Ok((thread, review))
    }

    pub(super) fn review_ask(&self, p: ReviewAskParams, responder: Responder) {
        let text = p.text.trim().to_owned();
        let checked = if text.is_empty() {
            Err(invalid("the question is empty"))
        } else if let Some(problem) = p.place.as_ref().and_then(CodePlace::problem) {
            Err(invalid(problem))
        } else if let Some(Err(error)) =
            p.finding.as_deref().map(|finding| self.finding(&p.thread_id, finding))
        {
            Err(error)
        } else if p.discussion.as_deref().is_some_and(|discussion| {
            self.discussions_of(&p.thread_id).discussion(discussion).is_none()
        }) {
            Err(invalid("the discussion is not there any more"))
        } else if let Some(Err(error)) =
            p.comment.as_deref().map(|comment| self.own_comment(&p.thread_id, comment))
        {
            Err(error)
        } else {
            self.review_in_use(&p.thread_id).and_then(|_| self.ready_environment(&p.thread_id))
        };
        let (plugin, environment, cwd) = match checked {
            Ok(Some(found)) => found,
            Ok(None) => {
                let error = environment_error("the files of the review are not here");
                return responder.reply::<Empty>(Err(error));
            }
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let request = EnvironmentRequest::Changes {
            thread: p.thread_id.clone(),
            cwd,
            inspect: false,
            scope: ChangeScope::All,
            renames: true,
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let changes = match call_environment(plugin, environment, request, QUERY_TIMEOUT).await
            {
                Ok(Outcome::EnvironmentChanges(changes)) => changes,
                Ok(other) => {
                    let error = environment_error(format!("the environment answered {other:?}"));
                    return responder.reply::<Empty>(Err(error));
                }
                Err(error) => {
                    return responder.reply::<Empty>(Err(environment_error(error.to_string())));
                }
            };
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                responder.reply(core.ask_question(p, text, &changes));
            })));
        });
    }

    fn ask_question(
        &mut self,
        p: ReviewAskParams,
        text: String,
        changes: &EnvironmentChanges,
    ) -> Result<ThreadResult, RpcError> {
        let id = &p.thread_id;
        let (thread, review) = self.review_in_use(id)?;
        let finding = match &p.finding {
            Some(finding) => Some(self.finding(id, finding)?),
            None => None,
        };
        let finding = finding.as_ref();
        let comment = match &p.comment {
            Some(comment) => Some(self.own_comment(id, comment)?),
            None => None,
        };
        let kept = self.discussions_of(id);
        let is_it = |known: &ReviewComment| {
            finding.is_some_and(|finding| known.is_about_finding(&finding.id))
                || comment.is_some_and(|comment| known.id == comment.id)
        };
        let own = p.discussion.clone();
        let own = own.or_else(|| self.discussion_about(thread, is_it, finding));
        let own = own.filter(|own| kept.discussion(own).is_some());
        let code = || kept.discussion(own.as_deref()?)?.code.clone();
        let place = p.place.or_else(|| finding.and_then(|f| f.place.clone()));
        let place = place.or_else(|| comment.and_then(|c| c.place().cloned())).or_else(code);
        let about = review_note::About {
            place: place.as_ref(),
            finding,
            // In its discussion it is read as it was sent.
            comment: comment.filter(|_| own.is_none()),
            after_prereview: thread.prereview.is_some(),
            discussions: review_note::Discussions { all: &kept.discussions, own: own.as_deref() },
        };
        let note = review_note::question(review, changes, about);
        let finding = finding.map(|Finding { id, title, outside, .. }| AskedFinding {
            id: id.clone(),
            title: title.clone(),
            outside: *outside,
        });
        let question = ThreadQuestion {
            place,
            finding,
            discussion: p.discussion,
            about_comment: p.comment,
            comment: None,
            check: None,
            head: review.head.clone(),
            done: false,
            deleted: false,
        };
        let fork = self.review_fork(id)?;
        let asked = self.spawn_question(id, NewQuestion { question, text, note, fork })?;
        if p.severity.is_some() {
            let about = ReviewCommentAbout::Question(asked.thread.id.clone());
            self.set_severity(id, &about.key(), p.severity)?;
        }
        Ok(asked)
    }

    /// A hidden thread that works for the reader of the review `id`: in its directory, by
    /// its agent, in the mode the settings give reviews.
    pub(super) fn spawn_question(
        &mut self,
        id: &ThreadId,
        question: NewQuestion,
    ) -> Result<ThreadResult, RpcError> {
        let (thread, _) = self.review_in_use(id)?;
        let permission_mode = self.question_mode(&thread.provider)?;
        let params = ThreadSpawnParams {
            provider: thread.provider.clone(),
            cwd: thread.cwd.clone(),
            environment: None,
            base: None,
            environment_dir: None,
            branch: None,
            reuse_branch: false,
            prompt: None,
            attachments: Vec::new(),
            model: thread.model.clone(),
            effort: thread.effort.clone(),
            parent: Some(id.clone()),
            project: thread.project.clone(),
            permission_mode,
            skills_enabled: thread.skills_enabled.clone(),
            skills_disabled: thread.skills_disabled.clone(),
            started_by: None,
            hidden: true,
            // The answer is for the user, who sees it.
            report_to_parent: Some(false),
        };
        self.spawn_thread(params, SpawnOrigin::Question(Box::new(question)))
    }

    /// The latest turn of the review's conversation, if the agent questions go to had it
    /// and can fork from it.
    pub(super) fn review_fork(&self, id: &ThreadId) -> Result<Option<ForkStart>, RpcError> {
        let thread = self.supervisor.thread(id).ok_or_else(|| thread_not_found(id))?;
        let events = self
            .store
            .events(id, 0)
            .map_err(|error| RpcError::new(codes::INTERNAL_ERROR, error.to_string()))?;
        let now = history(&events);
        let turn = now.turns.into_iter().rev().find(|turn| {
            turn.status == TurnStatus::Completed
                && turn.provider == thread.provider
                && turn.conversation == now.conversation
                && turn.rewound.is_none()
                && self.blocker(turn).is_none()
        });
        Ok(turn.and_then(|turn| {
            Some(ForkStart {
                origin: ForkOrigin { thread: id.clone(), turn: turn.turn_id, seq: turn.seq },
                provider_session: turn.session?,
                point: turn.point?,
            })
        }))
    }

    /// What goes to an agent in the directory of a review along with the next message,
    /// other than what any thread's agent is told. For a question, the change itself,
    /// until a turn got to its end: an agent that failed before may have kept nothing of
    /// what it was told. And that the review went on to another commit since.
    pub(super) fn review_notes(&self, id: &ThreadId) -> Vec<String> {
        let Some(engine) = self.supervisor.engine_ref(id) else { return Vec::new() };
        let thread = engine.thread();
        if thread.question.is_none() && thread.review.is_none() {
            return Vec::new();
        }
        let events = || match self.store.events(id, 0) {
            Ok(events) => events,
            Err(error) => {
                tracing::warn!(thread = %id, %error, "cannot read what the agent was told");
                Vec::new()
            }
        };
        let Some(question) = &thread.question else {
            let moved = thread.review.as_ref().zip(told_in_review(&events()));
            return moved.and_then(|(review, told)| moved_on(review, &told)).into_iter().collect();
        };
        let mut told = question.head.clone();
        let mut notes = Vec::new();
        if !engine.session_live() {
            let events = events();
            let turns = history(&events).turns;
            if !turns.iter().any(|turn| turn.status == TurnStatus::Completed) {
                (told, notes) = asked_with(events).unwrap_or((told, notes));
            }
        }
        let review = thread.parent.as_ref().and_then(|review| self.supervisor.thread(review));
        notes.extend(review.and_then(|t| t.review.as_ref()).and_then(|r| moved_on(r, &told)));
        notes.extend(review.and_then(|review| self.said_since_asked(review, id, question)));
        notes.extend(review.and_then(|review| self.written_since_asked(review, id, question)));
        notes
    }

    /// When the agent of `id` was last sent something.
    fn last_sent(&self, id: &ThreadId) -> Option<u64> {
        let events = self.store.events(id, 0).ok()?;
        let mut sent = events.iter().rev();
        Some(sent.find(|e| matches!(e.payload, EventPayload::InputSubmitted { .. }))?.ts)
    }

    /// The comment the question `id` is asked of, if it reads otherwise than when its agent
    /// was last sent something. One that was sent is in its discussion.
    fn written_since_asked(
        &self,
        review: &Thread,
        id: &ThreadId,
        question: &ThreadQuestion,
    ) -> Option<String> {
        let comment = self.known_comment(&review.id, question.about_comment.as_deref()?)?;
        if !comment.is_draft() || comment.text.is_empty() {
            return None;
        }
        let sent = self.last_sent(id)?;
        let events = self.store.events(&review.id, 0).ok()?;
        let told = events.iter().rev().filter(|event| event.ts <= sent);
        let told = told.filter_map(|event| match &event.payload {
            EventPayload::ReviewCommentChanged { comment: then } => Some(then),
            _ => None,
        });
        let told = told.into_iter().find(|then| then.id == comment.id);
        let is_news = told.is_none_or(|then| then.text != comment.text);
        is_news.then(|| review_note::reads_now(&comment.text))
    }

    /// What others said in the discussion the question `id` belongs to since its agent was
    /// last sent something.
    fn said_since_asked(
        &self,
        review: &Thread,
        id: &ThreadId,
        question: &ThreadQuestion,
    ) -> Option<String> {
        let discussion = self.discussion_of_question(review, id, question)?;
        let kept = self.discussions_of(&review.id);
        let discussion = &kept.discussion(&discussion)?.discussion;
        let sent = self.last_sent(id)?;
        let new: Vec<_> = discussion.notes.iter().filter(|note| note.at > sent).collect();
        (!new.is_empty()).then(|| review_note::said_since(&new))
    }

    /// The notes of [`Self::review_notes`] went out with a message.
    pub(super) fn review_notes_told(&mut self, id: &ThreadId) {
        let Some(thread) = self.supervisor.thread(id) else { return };
        let Some(question) = &thread.question else { return };
        let review = thread.parent.as_ref().and_then(|review| self.supervisor.thread(review));
        let Some(review) = review.and_then(|thread| thread.review.as_ref()) else { return };
        if question.head != review.head {
            let question = ThreadQuestion { head: review.head.clone(), ..question.clone() };
            self.record_question(id, question);
        }
    }

    /// Whether the session of a thread whose turn ended is let go: a review may have
    /// dozens of questions and there may be many reviews with a pre-review, and each would
    /// hold an agent's process. The next message
    /// resumes it.
    pub(super) fn lets_session_go(&self, id: &ThreadId) -> bool {
        self.supervisor.thread(id).is_some_and(|thread| {
            let answers = thread.question.is_some()
                || thread.prereview.as_ref().is_some_and(ThreadPrereview::is_running);
            answers
                && self
                    .host
                    .provider(&thread.provider)
                    .is_some_and(|(_, info)| info.capabilities.resume)
        })
    }

    /// Questions about the review `id` that are not deleted.
    pub(super) fn questions_of<'a>(
        &'a self,
        id: &'a ThreadId,
    ) -> impl Iterator<Item = &'a Thread> + 'a {
        self.supervisor.threads().filter(move |thread| {
            thread.question.is_some() && !thread.archived && thread.parent.as_ref() == Some(id)
        })
    }

    pub(super) fn question(&self, id: &ThreadId) -> Result<&ThreadQuestion, RpcError> {
        let thread = self.supervisor.thread(id).ok_or_else(|| thread_not_found(id))?;
        thread.question.as_ref().ok_or_else(|| {
            invalid(format!("thread {id} is not a question about a change under review"))
        })
    }

    pub(super) fn review_set_question_done(
        &mut self,
        p: ReviewSetQuestionDoneParams,
    ) -> Result<ThreadResult, RpcError> {
        let question = self.question(&p.thread_id)?;
        if question.done != p.done {
            let question = ThreadQuestion { done: p.done, ..question.clone() };
            self.record_question(&p.thread_id, question);
        }
        if p.done {
            self.pass_over_question(&p.thread_id);
            self.pass_over_asked_of(&p.thread_id);
        }
        let review = self.supervisor.thread(&p.thread_id).and_then(|thread| thread.parent.clone());
        if let Some(review) = review {
            self.look_at_code(&review);
        }
        self.thread_result(&p.thread_id)
    }

    pub(super) fn record_question(&mut self, id: &ThreadId, question: ThreadQuestion) {
        if let Ok(engine) = self.supervisor.engine(id) {
            let events = engine.record(EventPayload::QuestionChanged { question }, now_ms());
            self.commit(events);
        }
    }

    /// A question is deleted as threads are: archived. One at work is stopped.
    pub(super) fn review_delete_question(
        &mut self,
        p: ReviewDeleteQuestionParams,
        responder: Responder,
    ) {
        if let Err(error) = self.question(&p.thread_id) {
            return responder.reply::<Empty>(Err(error));
        }
        self.pass_over_question(&p.thread_id);
        self.delete_question(p.thread_id, DELETE_PATIENCE, responder);
    }

    /// A session cannot be stopped while it starts, which is just when a question asked
    /// by mistake is deleted: that is waited out.
    pub(super) fn delete_question(
        &mut self,
        id: ThreadId,
        patience: Duration,
        responder: Responder,
    ) {
        // Before the wait: a daemon that stops meanwhile finds it in `end_left_questions`.
        if let Some(question) = self.question(&id).ok().filter(|asked| !asked.deleted).cloned() {
            self.record_question(&id, ThreadQuestion { deleted: true, ..question });
        }
        if !self.in_transition(&id) || patience.is_zero() {
            return self.archive_working(&id, responder);
        }
        let commands = self.commands.clone();
        tokio::spawn(async move {
            tokio::time::sleep(DELETE_LOOK).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.delete_question(id, patience.saturating_sub(DELETE_LOOK), responder);
            })));
        });
    }

    /// Whether the last run of the daemon ended before the agent took up what it was told at
    /// `since`: its session never began, or not its turn. Nothing makes it go on by itself.
    pub(super) fn never_took_up(&self, id: &ThreadId, since: u64) -> bool {
        self.thread_state(id) == Some(ThreadState::Idle)
            && self
                .supervisor
                .thread(id)
                .is_some_and(|thread| thread.last_turn_at.is_none_or(|at| at < since))
    }

    /// Archive the questions the last run of the daemon was still deleting.
    pub(super) fn end_left_questions(&mut self) {
        let left = self.supervisor.threads().filter(|thread| {
            !thread.archived && thread.question.as_ref().is_some_and(|asked| asked.deleted)
        });
        for id in left.map(|thread| thread.id.clone()).collect::<Vec<_>>() {
            self.delete_question(id, DELETE_PATIENCE, Responder::internal().0);
        }
    }
}
