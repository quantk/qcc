//! The pre-review of a change: a turn of the review's own thread, by its own agent, that
//! ends with a report. The report is read once the agent is done, put on the lines of the
//! change and kept in the journal; the conversation stays for questions to go on from.

use std::path::PathBuf;

use qcc_domain::{
    ChangeScope, ChangedFile, EnvironmentChanges, EventPayload, Finding, InputOrigin, ItemShape,
    KeptDiscussions, PrereviewReport, PrereviewRun, PrereviewState, ReviewComment, Thread,
    ThreadEvent, ThreadId, ThreadPrereview, ThreadState, TurnStatus, UserInput,
};
use qcc_plugin_host::{EnvironmentRequest, Outcome};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    ReviewPrereviewParams, ReviewSetFindingDismissedParams, ReviewSetFindingsHiddenParams,
    SendMode, ThreadResetParams, ThreadResult,
};

use super::thread_events::clip;
use super::{
    Command, Core, QUERY_TIMEOUT, Responder, call_environment, environment_error, now_ms,
    thread_not_found,
};
use crate::prereview::{self, Changed, Discussed, Written};
use crate::review_note;

/// An answer that is no report is kept with the review as it is; one longer than this is
/// whole only in the thread.
const ANSWER_MAX_CHARS: usize = 60_000;

/// What the agent said since it was last sent off on the pre-review, the latest first.
/// `None` when it was not sent off since the run began.
fn said(events: Vec<ThreadEvent>) -> Option<Vec<String>> {
    let began = events.iter().rposition(|event| {
        let EventPayload::PrereviewChanged { run: Some(run) } = &event.payload else {
            return false;
        };
        run.state == PrereviewState::Running
    })?;
    let mut said = None;
    for event in events.into_iter().skip(began) {
        match event.payload {
            EventPayload::InputSubmitted { origin: Some(InputOrigin::Prereview), .. } => {
                said = Some(Vec::new());
            }
            EventPayload::ItemCompleted { item, .. } if item.parent.is_none() => {
                if let (Some(said), ItemShape::AgentMessage { text }) = (&mut said, item.shape) {
                    said.push(text);
                }
            }
            _ => {}
        }
    }
    said.map(|mut said| {
        said.reverse();
        said
    })
}

/// What was found before: in the latest result, or decided on by the user since.
pub(super) fn earlier(thread: &Thread, kept: &KeptDiscussions) -> Vec<Finding> {
    let Some(prereview) = &thread.prereview else { return Vec::new() };
    let shown = prereview.findings();
    let commented = thread.review_comments.iter().filter_map(ReviewComment::finding);
    let rated = kept.severities.values().filter_map(|own| own.finding.as_deref());
    let mut earlier: Vec<Finding> = Vec::new();
    for finding in shown.chain(&prereview.dismissed).chain(commented).chain(rated) {
        if !earlier.iter().any(|known| known.id == finding.id) {
            earlier.push(finding.clone());
        }
    }
    earlier
}

impl Core {
    /// The discussions a finding may turn out to be about.
    pub(super) fn discussed(&self, id: &ThreadId) -> Vec<Discussed> {
        let comments = self.supervisor.thread(id).map(|thread| &thread.review_comments);
        let finding_of = |discussion: &str| {
            let mut comments = comments.into_iter().flatten();
            comments.find_map(|comment| {
                let posted = comment.posted()?.discussion.as_ref()?;
                (posted == discussion).then(|| comment.finding().map(|f| f.id.clone()))?
            })
        };
        let kept = self.discussions_of(id).discussions.into_iter().map(|kept| kept.discussion);
        let discussed = kept.map(|discussion| Discussed {
            finding: finding_of(&discussion.id),
            id: discussion.id,
            paths: discussion
                .place
                .into_iter()
                .flat_map(|place| [Some(place.path), place.old_path])
                .flatten()
                .collect(),
        });
        discussed.collect()
    }

    fn prereview(&self, id: &ThreadId) -> Option<&ThreadPrereview> {
        self.supervisor.thread(id)?.prereview.as_ref()
    }

    fn record_prereview(&mut self, id: &ThreadId, payload: EventPayload) {
        if let Ok(engine) = self.supervisor.engine(id) {
            let events = engine.record(payload, now_ms());
            self.commit(events);
        }
    }

    fn set_prereview_state(&mut self, id: &ThreadId, state: PrereviewState) {
        let run = self.prereview(id).and_then(|prereview| prereview.run.clone());
        if let Some(run) = run {
            let run = Some(PrereviewRun { state, ..run });
            self.record_prereview(id, EventPayload::PrereviewChanged { run });
        }
    }

    /// Whether the review wants a pre-review once its directory is there. Kept with the
    /// thread, so that it outlives a directory that could not be made at first.
    pub(super) fn wish_for_prereview(&mut self, id: &ThreadId, wanted: bool) {
        let Some(thread) = self.supervisor.thread(id) else { return };
        let Some(review) = &thread.review else { return };
        let prereview = thread.prereview.as_ref();
        let run = wanted.then(|| PrereviewRun {
            number: prereview.map_or(0, |prereview| prereview.runs) + 1,
            head: review.head.clone(),
            started_at: now_ms(),
            state: PrereviewState::Waiting,
        });
        if wanted || prereview.is_some_and(ThreadPrereview::is_waiting) {
            self.record_prereview(id, EventPayload::PrereviewChanged { run });
        }
    }

    /// The directory of a review is there: start the pre-review that waited for it.
    pub(super) fn start_wished_prereview(&mut self, id: &ThreadId) {
        if !self.prereview(id).is_some_and(ThreadPrereview::is_waiting) {
            return;
        }
        if let Err(error) = self.begin_prereview(id, false) {
            self.set_prereview_state(id, PrereviewState::Refused { message: error.message });
        }
    }

    pub(super) fn review_prereview(
        &mut self,
        p: ReviewPrereviewParams,
    ) -> Result<ThreadResult, RpcError> {
        self.begin_prereview(&p.thread_id, p.reformat)?;
        self.thread_result(&p.thread_id)
    }

    fn begin_prereview(&mut self, id: &ThreadId, reformat: bool) -> Result<(), RpcError> {
        let (thread, review) = self.review_in_use(id)?;
        let queued = self.supervisor.engine_ref(id).is_some_and(|engine| engine.has_queued_input());
        if self.working(id) || queued {
            return Err(RpcError::new(
                codes::THREAD_BUSY,
                format!(
                    "the agent of {} is at work; stop it, or wait until it is done",
                    review.label
                ),
            ));
        }
        self.check_installed(&thread.provider)?;
        let mode = self.question_mode(&thread.provider)?;
        let prereview = thread.prereview.as_ref();
        let last = prereview.and_then(|prereview| prereview.run.as_ref());
        let unread = match last.map(|run| &run.state) {
            Some(PrereviewState::Unread { problem, .. }) if reformat => Some(problem.clone()),
            _ if reformat => {
                return Err(RpcError::new(
                    codes::INVALID_PARAMS,
                    "the pre-review has no answer that could not be read",
                ));
            }
            _ => None,
        };
        let number = match last {
            Some(run) if reformat || run.state == PrereviewState::Waiting => run.number,
            _ => prereview.map_or(0, |prereview| prereview.runs) + 1,
        };
        let run = PrereviewRun {
            number,
            head: review.head.clone(),
            started_at: now_ms(),
            state: PrereviewState::Running,
        };
        let live = self.supervisor.engine_ref(id).is_some_and(|engine| engine.session_live());
        let had_conversation = live
            || thread.provider_session.is_some()
            || thread.handover
            || thread.last_turn_at.is_some();

        self.record_prereview(id, EventPayload::PrereviewChanged { run: Some(run) });
        if let Some(problem) = unread {
            return self.send_prereview(id, review_note::reformat(&problem));
        }
        // The review was opened in the mode the settings gave then.
        if let Ok(engine) = self.supervisor.engine(id) {
            let events = engine.set_permission_mode(mode, now_ms());
            self.commit(events);
        }

        // A conversation of its own: what an earlier one was told of the change may be off
        // by now, and a `/command` in the prompt has to be the first thing in the message.
        let (reset, done) = Responder::internal();
        if had_conversation {
            self.thread_reset(ThreadResetParams { thread_id: id.clone() }, reset);
        } else {
            reset.reply(self.thread_result(id));
        }
        self.sessions.entry(id.clone()).or_default().prereviewing = true;
        let changes = self.change_under_review(id, Vec::new());
        let discussions = self.read_before_telling(id);
        let (id, commands) = (id.clone(), self.commands.clone());
        tokio::spawn(async move {
            let fresh = match done.await {
                Ok(result) => result.map(drop),
                Err(_) => Err(environment_error("the earlier conversation could not be ended")),
            };
            let changes = match fresh {
                Ok(()) => changes.await.map(|(changes, _)| changes),
                Err(error) => Err(error),
            };
            discussions.await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.brief_prereview(&id, changes);
            })));
        });
        Ok(())
    }

    /// The files of the change of review `id`, and those of them named in `whole` as a
    /// diff with all their lines.
    pub(super) fn change_under_review(
        &self,
        id: &ThreadId,
        whole: Vec<String>,
    ) -> impl Future<Output = Result<(EnvironmentChanges, String), RpcError>> + Send + use<> {
        self.changes_of(id, ChangeScope::All, whole)
    }

    pub(super) fn changes_of(
        &self,
        id: &ThreadId,
        scope: ChangeScope,
        whole: Vec<String>,
    ) -> impl Future<Output = Result<(EnvironmentChanges, String), RpcError>> + Send + use<> {
        let found = self.ready_environment(id).and_then(|found| {
            found.ok_or_else(|| environment_error("the files of the review are not here"))
        });
        let thread = id.clone();
        async move {
            let (plugin, environment, cwd) = found?;
            let ask = |request| {
                let (plugin, environment) = (plugin.clone(), environment.clone());
                async move {
                    call_environment(plugin, environment, request, QUERY_TIMEOUT)
                        .await
                        .map_err(|error| environment_error(error.to_string()))
                }
            };
            let wrong = |other| environment_error(format!("the environment answered {other:?}"));
            let inspect = false;
            let changes = EnvironmentRequest::Changes {
                thread: thread.clone(),
                cwd: cwd.clone(),
                inspect,
                scope: scope.clone(),
                renames: true,
            };
            let changes = match ask(changes).await? {
                Outcome::EnvironmentChanges(changes) => changes,
                other => return Err(wrong(other)),
            };
            // One that only moved has no diff.
            let named = changes.files.iter().filter(|file| !file.only_moved()).filter(|file| {
                whole.contains(&file.path)
                    || file.old_path.as_ref().is_some_and(|old| whole.contains(old))
            });
            let named: Vec<&ChangedFile> = named.collect();
            // No paths would be all of them.
            if named.is_empty() {
                return Ok((changes, String::new()));
            }
            let paths = named.iter().map(|file| file.path.clone()).collect();
            let moved = named.iter().filter_map(|file| file.moved()).collect();
            let full = true;
            let diff = EnvironmentRequest::Diff { thread, cwd, inspect, paths, moved, scope, full };
            match ask(diff).await? {
                Outcome::EnvironmentDiff { diff, .. } => Ok((changes, diff)),
                other => Err(wrong(other)),
            }
        }
    }

    /// Everything to tell the agent is known: send it off.
    fn brief_prereview(&mut self, id: &ThreadId, changes: Result<EnvironmentChanges, RpcError>) {
        if let Some(session) = self.sessions.get_mut(id) {
            session.prereviewing = false;
        }
        if !self.prereview(id).is_some_and(ThreadPrereview::is_running) {
            return;
        }
        let sent = changes.and_then(|changes| {
            let (thread, review) = self.review_in_use(id)?;
            let kept = self.discussions_of(id);
            let earlier = earlier(thread, &kept);
            let earlier: Vec<&Finding> = earlier.iter().collect();
            let prompt = self.settings.reviews.prompt();
            let discussions = review_note::Discussions { all: &kept.discussions, own: None };
            let text = review_note::prereview(prompt, review, &changes, &earlier, discussions);
            self.send_prereview(id, text)
        });
        if let Err(error) = sent {
            tracing::warn!(thread = %id, error = error.message, "a pre-review did not start");
            self.set_prereview_state(id, PrereviewState::Refused { message: error.message });
        }
    }

    fn send_prereview(&mut self, id: &ThreadId, text: String) -> Result<(), RpcError> {
        let input = UserInput {
            text,
            notes: Vec::new(),
            attachments: Vec::new(),
            origin: Some(InputOrigin::Prereview),
        };
        self.send_input(id.clone(), input, SendMode::Queue).map(drop)
    }

    /// The turn of a pre-review ended and what it came to is not known yet.
    pub(super) fn prereview_settling(&self, id: &ThreadId) -> bool {
        self.supervisor.thread(id).is_some_and(|thread| {
            thread.last_turn_status == Some(TurnStatus::Completed)
                && thread.prereview.as_ref().is_some_and(ThreadPrereview::is_running)
        })
    }

    /// Read what the pre-reviews that ended came to.
    pub(super) fn settle_prereviews(&mut self) {
        let running = self.supervisor.threads().filter_map(|thread| {
            let run = thread.prereview.as_ref()?.run.as_ref()?;
            // A turn that failed or was stopped has no report; the user sees how it ended
            // and what they can do.
            let cut_short = matches!(
                thread.last_turn_status,
                Some(TurnStatus::Failed | TurnStatus::Interrupted)
            ) && thread.last_turn_at >= Some(run.started_at);
            let running = run.state == PrereviewState::Running && !thread.archived && !cut_short;
            running.then(|| thread.id.clone())
        });
        for id in running.collect::<Vec<_>>() {
            // What it left running in the background may still add to the report.
            if self.thread_state(&id) == Some(ThreadState::Idle) && self.is_done(&id) {
                self.read_prereview(&id);
            }
        }
    }

    fn read_prereview(&mut self, id: &ThreadId) {
        let said = match self.store.events(id, 0) {
            Ok(events) => said(events),
            Err(error) => {
                tracing::error!(thread = %id, %error, "cannot read what a pre-review said");
                None
            }
        };
        let Some(said) = said else {
            let message = "qcc was stopped before the agent could begin".into();
            return self.set_prereview_state(id, PrereviewState::Refused { message });
        };
        let written = match prereview::read(&said) {
            Ok(written) => written,
            Err(unread) => {
                let answer = said.into_iter().nth(unread.message).unwrap_or_default();
                let answer = clip(answer, ANSWER_MAX_CHARS);
                let state = PrereviewState::Unread { problem: unread.problem, answer };
                return self.set_prereview_state(id, state);
            }
        };
        self.place_prereview(id, written);
    }

    /// Put the findings on the lines of the change and keep the report.
    fn place_prereview(&mut self, id: &ThreadId, written: Written) {
        let Some(thread) = self.supervisor.thread(id) else { return };
        let Some((review, prereview)) = thread.review.as_ref().zip(thread.prereview.as_ref())
        else {
            return;
        };
        let (root, head) = (PathBuf::from(&thread.cwd), review.head.clone());
        let (earlier, run) = (earlier(thread, &self.discussions_of(id)), prereview.runs);
        let discussions = self.discussed(id);
        let named = prereview::files_named(&written, &root);
        let change = self.change_under_review(id, named.clone());
        self.sessions.entry(id.clone()).or_default().prereviewing = true;
        let (id, commands) = (id.clone(), self.commands.clone());
        tokio::spawn(async move {
            let (changed, diff) = match change.await {
                Ok((changes, diff)) => (Changed::of(changes.files), diff),
                // The findings are worth more than their places.
                Err(error) => {
                    tracing::warn!(thread = %id, error = error.message, "no lines for a pre-review");
                    (Changed::named(named), String::new())
                }
            };
            let settled = tokio::task::spawn_blocking(move || {
                let (changed, diff, earlier) = (&changed, diff.as_str(), earlier.as_slice());
                let now = now_ms();
                let read = prereview::Read {
                    root: &root,
                    head,
                    changed,
                    diff,
                    earlier,
                    discussions: &discussions,
                    run: run.to_string(),
                    now,
                };
                prereview::settle(written, &read)
            });
            let report = settled.await.ok();
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.keep_prereview(&id, report);
            })));
        });
    }

    fn keep_prereview(&mut self, id: &ThreadId, report: Option<PrereviewReport>) {
        if let Some(session) = self.sessions.get_mut(id) {
            session.prereviewing = false;
        }
        match report {
            Some(report) => {
                self.keep_severities(id);
                self.record_prereview(id, EventPayload::PrereviewReported { report });
            }
            None => {
                let message = "qcc failed to read the report; run it again".into();
                self.set_prereview_state(id, PrereviewState::Refused { message });
            }
        }
    }

    /// The last word of a thread whose latest turn was a pre-review, for people: its
    /// report is for qcc to read.
    pub(super) fn prereview_outcome(&self, id: &ThreadId) -> Option<String> {
        let thread = self.supervisor.thread(id)?;
        let prereview = thread.prereview.as_ref()?;
        let report = prereview.report.as_ref()?;
        let latest = thread.last_turn_at.is_some_and(|ended| ended <= report.at);
        let done = prereview.run.as_ref().is_some_and(|run| run.state == PrereviewState::Reported);
        let decided = |id: &str| {
            let mut comments = thread.review_comments.iter();
            prereview.is_dismissed(id)
                || comments.any(|comment| comment.is_decided() && comment.is_about_finding(id))
        };
        (latest && done).then(|| prereview::outcome(report, decided))
    }

    fn reviewed(&self, id: &ThreadId) -> Result<&ThreadPrereview, RpcError> {
        let thread = self.supervisor.thread(id).ok_or_else(|| thread_not_found(id))?;
        thread.prereview.as_ref().ok_or_else(|| {
            RpcError::new(codes::INVALID_PARAMS, format!("thread {id} has no pre-review"))
        })
    }

    pub(super) fn finding(&self, id: &ThreadId, finding: &str) -> Result<Finding, RpcError> {
        let commented = || {
            let mut comments = self.supervisor.thread(id)?.review_comments.iter();
            comments.find(|comment| comment.is_about_finding(finding))?.finding().cloned()
        };
        let rated = || {
            let severities = self.discussions_of(id).severities.into_values();
            severities.filter_map(|own| own.finding).find(|rated| rated.id == finding)
        };
        let known = self.reviewed(id)?.finding(finding).cloned();
        known.or_else(commented).or_else(|| rated().map(|rated| *rated)).ok_or_else(|| {
            RpcError::new(
                codes::INVALID_PARAMS,
                format!("the pre-review has no finding {finding:?} any more"),
            )
        })
    }

    pub(super) fn review_set_finding_dismissed(
        &mut self,
        p: ReviewSetFindingDismissedParams,
    ) -> Result<ThreadResult, RpcError> {
        let finding = self.finding(&p.thread_id, &p.finding)?;
        if self.reviewed(&p.thread_id)?.is_dismissed(&p.finding) != p.dismissed {
            let payload = EventPayload::FindingDismissed { finding, dismissed: p.dismissed };
            self.record_prereview(&p.thread_id, payload);
        }
        if p.dismissed {
            self.pass_over(&p.thread_id, |comment| comment.is_about_finding(&p.finding));
        }
        self.look_at_code(&p.thread_id);
        self.thread_result(&p.thread_id)
    }

    pub(super) fn review_set_findings_hidden(
        &mut self,
        p: ReviewSetFindingsHiddenParams,
    ) -> Result<ThreadResult, RpcError> {
        let ReviewSetFindingsHiddenParams { thread_id, hidden, mut severities } = p;
        severities.sort_unstable();
        severities.dedup();
        // The user may have given severities without any pre-review.
        let now = self.a_review(&thread_id)?.prereview.as_ref();
        let (was_hidden, were) = now.map_or((false, [].as_slice()), |prereview| {
            (prereview.hidden, prereview.hidden_severities.as_slice())
        });
        if was_hidden != hidden || were != severities {
            let payload = EventPayload::FindingsHidden { hidden, severities };
            self.record_prereview(&thread_id, payload);
        }
        self.thread_result(&thread_id)
    }
}
