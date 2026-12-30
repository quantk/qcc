//! Threads of a review compared with its code. Agents in hidden threads do it, as they
//! answer questions, so what the user and the agent said to each other stays theirs. What an
//! agent says of a thread is kept beside the journal with the discussions and replaces what
//! was said before; the new problems it finds are in the journal, as any finding is.
//!
//! A check of all threads takes the review on to its newest commit first, and looks for
//! problems in what nobody looked through. It begins only when the user asks for it.

use std::collections::HashSet;
use std::path::PathBuf;

use qcc_domain::{
    ChangeScope, CheckRun, CheckStep, CheckTask, CheckVerdict, EnvironmentChanges, EventPayload,
    ItemShape, KeptDiscussions, ReviewChecked, ReviewDetail, ReviewState, SearchedCode, Thread,
    ThreadCheck, ThreadEvent, ThreadId, ThreadQuestion, ThreadState, TurnStatus, UserInput,
};
use qcc_protocol::jsonrpc::RpcError;
use qcc_protocol::methods::{ReviewCheckParams, SendMode};
use qcc_runtime::ForkStart;

use super::prereviews::earlier;
use super::questions::{DELETE_PATIENCE, NEVER_BEGAN, NewQuestion};
use super::review_comments::invalid;
use super::reviews::detail;
use super::{Command, Core, Responder, now_ms, thread_not_found};
use crate::prereview::{self, Changed, KnownThread, Settled, WrittenCheck};
use crate::review_note;
use crate::review_threads::{ReviewThread, Standing, finding_key, review_threads};

/// One agent gets no more than this of what is said in the threads, in characters, and no
/// more threads than it can look at one by one.
const PART_CHARS: usize = 60_000;
const PART_THREADS: usize = 40;
/// The user pays for each agent; the threads there is no room for are the first ones of the
/// next check.
const PARTS_MAX: usize = 4;

#[derive(Default)]
pub(super) struct Checks {
    agents: Vec<CheckAgent>,
}

struct CheckAgent {
    review: ThreadId,
    run: u64,
    thread: ThreadId,
    /// Its answer is being put on the lines of the change.
    settling: bool,
}

/// What the agents of a check are to be asked.
struct Plan {
    parts: Vec<(CheckTask, String)>,
    head: String,
    total: u32,
    left_out: u32,
    unsearched: Option<String>,
    /// There is nothing new to look for problems in.
    nothing_new: bool,
}

/// What the change has beyond the commit that was looked through, and that commit.
type New = (String, Result<EnvironmentChanges, RpcError>);

fn count(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

/// The commit up to which the change was looked through for problems, or the one the user
/// began to read it at.
fn looked_through(thread: &Thread, kept: &KeptDiscussions) -> Option<String> {
    let review = thread.review.as_ref()?;
    let report = thread.prereview.as_ref().and_then(|prereview| prereview.report.as_ref());
    let report = report.map(|report| (report.at, &report.head));
    let searched = kept.searched.as_ref().map(|searched| (searched.at, &searched.head));
    let latest = report.into_iter().chain(searched).max_by_key(|(at, _)| *at);
    let latest = latest.map(|(_, head)| head).or(review.started.as_ref());
    Some(latest.unwrap_or(&review.head).clone())
}

/// What an agent said since it was last sent something, the latest first.
fn answer(events: Vec<ThreadEvent>) -> Vec<String> {
    let events = events.into_iter().rev();
    let answer =
        events.take_while(|event| !matches!(event.payload, EventPayload::InputSubmitted { .. }));
    let texts = answer.filter_map(|event| match event.payload {
        EventPayload::ItemCompleted { item, .. } if item.parent.is_none() => match item.shape {
            ItemShape::AgentMessage { text } => Some(text),
            _ => None,
        },
        _ => None,
    });
    texts.collect()
}

fn failure(events: &[ThreadEvent]) -> String {
    let error = events.iter().rev().find_map(|event| match &event.payload {
        EventPayload::TurnCompleted { error, .. } => error.clone(),
        EventPayload::SessionEnded { reason } => reason.clone(),
        _ => None,
    });
    error.unwrap_or_else(|| "The agent failed.".to_owned())
}

/// `sizes` of what there is to say of each thread, in the order they are to be checked: which
/// go to which agent, and how many to none.
fn parts(sizes: &[usize]) -> (Vec<std::ops::Range<usize>>, usize) {
    let mut parts: Vec<std::ops::Range<usize>> = Vec::new();
    let mut filled = 0;
    for (at, size) in sizes.iter().enumerate() {
        let fits = parts
            .last()
            .is_some_and(|part| part.len() < PART_THREADS && filled + size <= PART_CHARS);
        if fits {
            filled += size;
        } else if parts.len() == PARTS_MAX {
            return (parts, sizes.len() - at);
        } else {
            parts.push(at..at);
            filled = *size;
        }
        if let Some(part) = parts.last_mut() {
            part.end = at + 1;
        }
    }
    (parts, 0)
}

impl Core {
    pub(super) fn threads_of<'a>(
        &'a self,
        review: &'a Thread,
        kept: &'a KeptDiscussions,
    ) -> Vec<ReviewThread<'a>> {
        let questions = self
            .questions_of(&review.id)
            .filter(|thread| thread.question.as_ref().is_some_and(ThreadQuestion::is_asked));
        let mut questions: Vec<&Thread> = questions.collect();
        questions.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        review_threads(review, &questions, kept)
    }

    pub(super) fn review_check(
        &mut self,
        p: ReviewCheckParams,
    ) -> Result<KeptDiscussions, RpcError> {
        let id = p.thread_id;
        let (thread, _) = self.review_in_use(&id)?;
        self.check_installed(&thread.provider)?;
        self.question_mode(&thread.provider)?;
        let kept = self.discussions_of(&id);
        let key = match &p.about {
            None => None,
            Some(about) => {
                let name = about.key();
                let threads = self.threads_of(thread, &kept);
                let found = threads.into_iter().find(|thread| thread.names.contains(&name));
                let found = found.ok_or_else(|| invalid("the thread is not there any more"))?;
                Some(found.key)
            }
        };
        let is_at_it = |run: &CheckRun| match &key {
            None => run.all,
            Some(key) => run.threads.contains(key),
        };
        if kept.check_runs.iter().any(|run| run.is_active() && is_at_it(run)) {
            return Ok(kept);
        }
        let started_at = now_ms();
        let last = kept.check_runs.iter().map(|run| run.id + 1).max();
        let run = CheckRun {
            id: last.unwrap_or_default().max(started_at),
            all: key.is_none(),
            started_at,
            step: CheckStep::Preparing,
            total: count(key.iter().len()),
            threads: key.iter().cloned().collect(),
            left_out: 0,
            agents: Vec::new(),
            found: 0,
            unsearched: None,
            unchecked: Vec::new(),
            problem: None,
        };
        let number = run.id;
        self.change_discussions(&id, |kept| {
            kept.check_runs.retain(|before| {
                before.is_active() || (key.is_some() && (before.all || !is_at_it(before)))
            });
            kept.check_runs.push(run);
        });
        if key.is_some() {
            self.prepare_check(&id, number);
        } else {
            self.ask_for_newer(&id, number);
        }
        Ok(self.discussions_of(&id))
    }

    /// The run, if nobody stopped it.
    fn active_check(&self, id: &ThreadId, run: u64) -> Option<CheckRun> {
        let runs = self.discussions_of(id).check_runs;
        runs.into_iter().find(|known| known.id == run && known.is_active())
    }

    fn change_check(&mut self, id: &ThreadId, run: u64, change: impl FnOnce(&mut CheckRun)) {
        self.change_discussions(id, |kept| {
            if let Some(run) = kept.check_runs.iter_mut().find(|known| known.id == run) {
                change(run);
            }
        });
    }

    fn fail_check(&mut self, id: &ThreadId, run: u64, message: String) {
        tracing::warn!(thread = %id, error = message, "a check of a review came to nothing");
        self.change_check(id, run, |run| run.step = CheckStep::Failed { message });
    }

    /// The change may have newer commits than the review: those are what the user wants
    /// checked.
    fn ask_for_newer(&mut self, id: &ThreadId, run: u64) {
        let Some(review) = self.supervisor.thread(id).and_then(|thread| thread.review.clone())
        else {
            return;
        };
        let plugin = match self.review_source(&review.plugin) {
            Ok(plugin) => plugin,
            Err(error) => return self.fail_check(id, run, error.message),
        };
        let (id, commands) = (id.clone(), self.commands.clone());
        tokio::spawn(async move {
            let detail = detail(&plugin, review.id).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.newest_known(&id, run, detail);
            })));
        });
    }

    fn newest_known(&mut self, id: &ThreadId, run: u64, detail: Result<ReviewDetail, RpcError>) {
        if self.active_check(id, run).is_none() {
            return;
        }
        let detail = match detail {
            Ok(detail) => detail,
            Err(error) => {
                let message = format!("Could not ask for newer commits: {}", error.message);
                return self.fail_check(id, run, message);
            }
        };
        let review = self.supervisor.thread(id).and_then(|thread| thread.review.as_ref());
        // A change that is merged or closed is checked as it is here.
        let is_newer = detail.state == ReviewState::Open
            && review.is_some_and(|now| {
                (&now.head, &now.target_branch) != (&detail.head, &detail.target_branch)
            });
        if !is_newer {
            return self.prepare_check(id, run);
        }
        self.change_check(id, run, |run| run.step = CheckStep::Updating);
        let (responder, updated) = Responder::internal();
        self.update_review(id.clone(), detail, responder);
        let (id, commands) = (id.clone(), self.commands.clone());
        tokio::spawn(async move {
            let updated = updated.await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                if core.active_check(&id, run).is_none() {
                    return;
                }
                match updated {
                    Ok(Ok(_)) => core.prepare_check(&id, run),
                    Ok(Err(error)) => core.fail_check(&id, run, error.message),
                    Err(_) => core.fail_check(&id, run, "The update was cut short.".into()),
                }
            })));
        });
    }

    /// Gather what the agents are to be told.
    fn prepare_check(&mut self, id: &ThreadId, run: u64) {
        let Some(CheckRun { all, .. }) = self.active_check(id, run) else { return };
        self.change_check(id, run, |run| run.step = CheckStep::Preparing);
        let Some(thread) = self.supervisor.thread(id) else { return };
        let head = thread.review.as_ref().map(|review| review.head.clone());
        let since = looked_through(thread, &self.discussions_of(id));
        let since = since.filter(|since| all && Some(since) != head.as_ref());
        let new = since.map(|since| {
            let scope = ChangeScope::Since { revision: since.clone() };
            (since, self.changes_of(id, scope, Vec::new()))
        });
        let changes = self.change_under_review(id, Vec::new());
        let read = self.read_before_telling(id);
        let (id, commands) = (id.clone(), self.commands.clone());
        tokio::spawn(async move {
            let new = async {
                match new {
                    Some((since, new)) => Some((since, new.await.map(|(changes, _)| changes))),
                    None => None,
                }
            };
            let ((), changes, new) = tokio::join!(read, changes, new);
            let changes = changes.map(|(changes, _)| changes);
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.ask_check(&id, run, changes, new);
            })));
        });
    }

    fn ask_check(
        &mut self,
        id: &ThreadId,
        run: u64,
        changes: Result<EnvironmentChanges, RpcError>,
        new: Option<New>,
    ) {
        let Some(now) = self.active_check(id, run) else { return };
        let plan = changes.and_then(|changes| {
            let plan = self.plan_check(id, &now, &changes, new)?;
            Ok((plan, self.review_fork(id)?))
        });
        let (plan, fork) = match plan {
            Ok(plan) => plan,
            Err(error) => return self.fail_check(id, run, error.message),
        };
        let Plan { parts, head, total, left_out, unsearched, nothing_new } = plan;
        let (mut agents, mut threads, mut problem) = (Vec::new(), Vec::new(), None);
        for (task, text) in parts {
            threads.extend(task.threads[..task.asked as usize].iter().cloned());
            let fork = fork.as_ref().map(|fork| ForkStart {
                origin: fork.origin.clone(),
                provider_session: fork.provider_session.clone(),
                point: fork.point.clone(),
            });
            match self.start_checker(id, &head, task, text, fork) {
                Ok(agent) => agents.push(agent),
                Err(error) => problem = Some(error.message),
            }
        }
        let none = agents.is_empty();
        self.checks.agents.extend(agents.iter().map(|agent| CheckAgent {
            review: id.clone(),
            run,
            thread: agent.clone(),
            settling: false,
        }));
        self.change_discussions(id, |kept| {
            if nothing_new {
                kept.searched = Some(SearchedCode { head, at: now_ms() });
            }
            if let Some(run) = kept.check_runs.iter_mut().find(|known| known.id == run) {
                run.step = CheckStep::Reading;
                (run.agents, run.threads, run.problem) = (agents, threads, problem);
                (run.total, run.left_out, run.unsearched) = (total, left_out, unsearched);
            }
        });
        if none {
            self.finish_check(id, run);
        }
    }

    fn start_checker(
        &mut self,
        id: &ThreadId,
        head: &str,
        task: CheckTask,
        text: String,
        fork: Option<ForkStart>,
    ) -> Result<ThreadId, RpcError> {
        let question = ThreadQuestion {
            place: None,
            finding: None,
            discussion: None,
            about_comment: None,
            comment: None,
            check: Some(task),
            head: head.to_owned(),
            done: false,
            deleted: false,
        };
        let spawned = NewQuestion { question, text, note: String::new(), fork };
        Ok(self.spawn_question(id, spawned)?.thread.id)
    }

    fn plan_check(
        &self,
        id: &ThreadId,
        run: &CheckRun,
        changes: &EnvironmentChanges,
        new: Option<New>,
    ) -> Result<Plan, RpcError> {
        let (thread, review) = self.review_in_use(id)?;
        let kept = self.discussions_of(id);
        let threads = self.threads_of(thread, &kept);
        let check_of = |thread: &ReviewThread<'_>| -> Option<ThreadCheck> {
            thread.latest(&kept.checks, |check| check.at).cloned()
        };
        let is_asked = |thread: &&ReviewThread<'_>| match run.all {
            true => thread.standing == Standing::Open,
            false => thread.names.iter().any(|name| run.threads.contains(name)),
        };
        let mut asked: Vec<&ReviewThread<'_>> = threads.iter().filter(is_asked).collect();
        if !run.all && asked.is_empty() {
            return Err(invalid("The thread is not there any more."));
        }
        // Those the last check had no room for come first.
        asked.sort_by_key(|thread| {
            let checked = check_of(thread).filter(|check| check.head == review.head);
            let severity = thread.severity(&kept);
            (checked.map_or(0, |check| check.at), severity.is_none(), severity)
        });
        let told = asked.iter().map(|thread| {
            let talk = self.talk_of(&thread.questions);
            let own = thread.own_severity(&kept).and_then(|own| own.severity);
            review_note::check_thread(thread, &talk, own, check_of(thread).as_ref())
        });
        let told: Vec<String> = told.collect();
        let sizes: Vec<usize> = told.iter().map(|text| text.chars().count()).collect();
        let (mut ranges, left_out) = parts(&sizes);

        let (mut search, mut unsearched, mut nothing_new) = (None, None, false);
        match &new {
            None => {}
            Some((_, Ok(new))) if new.files.is_empty() => nothing_new = true,
            Some((since, Ok(changes))) => {
                let prompt = self.settings.reviews.prompt();
                search = Some(review_note::Search { prompt, since, changes });
            }
            Some((_, Err(error))) => unsearched = Some(error.message.clone()),
        }
        if search.is_some() && ranges.is_empty() {
            ranges.push(0..0);
        }
        let parts = ranges.into_iter().map(|range| {
            let search = search.take();
            let mut known: Vec<&ReviewThread<'_>> = Vec::new();
            if search.is_some() {
                let here: HashSet<&str> =
                    asked[range.clone()].iter().map(|thread| thread.key.as_str()).collect();
                known = threads.iter().filter(|t| !here.contains(t.key.as_str())).collect();
            }
            let named = asked[range.clone()].iter().chain(&known);
            let task = CheckTask {
                run: run.id,
                threads: named.map(|thread| thread.key.clone()).collect(),
                asked: count(range.len()),
                searches: search.is_some(),
                again: false,
            };
            let said = review_note::Check { asked: &told[range], known: &known, search };
            (task, review_note::check(review, changes, &said))
        });
        Ok(Plan {
            parts: parts.collect(),
            head: review.head.clone(),
            total: count(asked.len()),
            left_out: count(left_out),
            unsearched,
            nothing_new,
        })
    }

    /// Read the answers of the agents that are done.
    pub(super) fn settle_checks(&mut self) {
        let waiting = self.checks.agents.iter().filter(|agent| !agent.settling);
        let ended = waiting.filter_map(|agent| {
            let ended = self.checker_ended(&agent.thread)?;
            Some((agent.review.clone(), agent.run, agent.thread.clone(), ended))
        });
        for (review, run, agent, ended) in ended.collect::<Vec<_>>() {
            match ended {
                Ok(said) => self.read_check(&review, run, &agent, &said),
                Err(problem) => self.checker_failed(&review, run, &agent, problem),
            }
        }
    }

    /// `None`: it is at it, or goes on by itself later. Otherwise what it said last, or why it
    /// said nothing.
    fn checker_ended(&self, agent: &ThreadId) -> Option<Result<Vec<String>, String>> {
        let stopped = || Some(Err("The agent was stopped before it was done.".to_owned()));
        let events = || match self.store.events(agent, 0) {
            Ok(events) => events,
            Err(error) => {
                tracing::error!(thread = %agent, %error, "cannot read what an agent said");
                Vec::new()
            }
        };
        match (self.thread_state(agent), self.supervisor.thread(agent)) {
            (None | Some(ThreadState::Archived), _) | (_, None) => stopped(),
            (Some(ThreadState::Failed), _) => Some(Err(failure(&events()))),
            (Some(ThreadState::Idle), Some(thread)) if self.is_done(agent) => {
                match thread.last_turn_status? {
                    TurnStatus::Completed => Some(Ok(answer(events()))),
                    TurnStatus::Interrupted => stopped(),
                    TurnStatus::Failed => Some(Err(failure(&events()))),
                }
            }
            _ => None,
        }
    }

    fn read_check(&mut self, id: &ThreadId, run: u64, agent: &ThreadId, said: &[String]) {
        let question = self.question(agent).ok().cloned();
        let Some((mut task, question)) =
            question.and_then(|question| Some((question.check.clone()?, question)))
        else {
            return self.checker_failed(id, run, agent, "The agent is gone.".into());
        };
        let problem = match prereview::read_check(said) {
            Ok(written) => return self.place_check(id, run, agent, &question, task, written),
            Err(unread) => unread.problem,
        };
        let unread = format!("The answer of the agent could not be read: {problem}.");
        if task.again {
            return self.checker_failed(id, run, agent, unread);
        }
        task.again = true;
        let text = review_note::check_again(&problem, task.searches);
        self.record_question(agent, ThreadQuestion { check: Some(task), ..question });
        let input = UserInput { text, ..UserInput::default() };
        if self.send_input(agent.clone(), input, SendMode::Queue).is_err() {
            self.checker_failed(id, run, agent, unread);
        }
    }

    /// Put what the agent said on the lines of the change.
    fn place_check(
        &mut self,
        id: &ThreadId,
        run: u64,
        agent: &ThreadId,
        question: &ThreadQuestion,
        task: CheckTask,
        written: WrittenCheck,
    ) {
        let Some(thread) = self.supervisor.thread(id) else { return };
        let (root, head) = (PathBuf::from(&thread.cwd), question.head.clone());
        let kept = self.discussions_of(id);
        let threads = self.threads_of(thread, &kept);
        // A thread may have gone since, or got another name.
        let known = task.threads.iter().map(|key| {
            let found = threads.iter().find(|thread| thread.names.contains(key));
            let finding = found.and_then(|thread| thread.finding).map(|finding| finding.id.clone());
            KnownThread {
                key: key.clone(),
                place: found.and_then(ReviewThread::place).cloned(),
                finding: finding.or_else(|| key.strip_prefix("finding:").map(str::to_owned)),
                discussion: found
                    .and_then(|thread| thread.discussion)
                    .map(|kept| kept.discussion.id.clone()),
            }
        });
        let known: Vec<KnownThread> = known.collect();
        let additions = thread.prereview.as_ref().map_or(0, |prereview| prereview.additions);
        let earlier = earlier(thread, &kept);
        let discussions = self.discussed(id);
        let named = prereview::files_to_place(&written, &root);
        let change = self.change_under_review(id, named.clone());
        if let Some(agent) = self.checks.agents.iter_mut().find(|known| known.thread == *agent) {
            agent.settling = true;
        }
        let (id, agent, commands) = (id.clone(), agent.clone(), self.commands.clone());
        tokio::spawn(async move {
            let (changed, diff) = match change.await {
                Ok((changes, diff)) => (Changed::of(changes.files), diff),
                Err(error) => {
                    tracing::warn!(thread = %id, error = error.message, "no lines for a check");
                    (Changed::named(named), String::new())
                }
            };
            let unchecked = written.unchecked.clone();
            let (asked, at) = (task.asked as usize, head.clone());
            let settled = tokio::task::spawn_blocking(move || {
                let read = prereview::Read {
                    root: &root,
                    head: at,
                    changed: &changed,
                    diff: &diff,
                    earlier: &earlier,
                    discussions: &discussions,
                    run: format!("c{}", additions + 1),
                    now: now_ms(),
                };
                prereview::settle_check(written, &known, asked, &read)
            });
            let settled = settled.await.ok();
            let _ =
                commands.send(Command::Continue(Box::new(move |core: &mut Core| match settled {
                    Some(settled) => {
                        core.keep_check(&id, run, &agent, &task, head, settled, unchecked);
                    }
                    None => {
                        let problem = "qcc failed to read the answer of the agent.".into();
                        core.checker_failed(&id, run, &agent, problem);
                    }
                })));
        });
    }

    #[expect(clippy::too_many_arguments, reason = "all of one answer")]
    fn keep_check(
        &mut self,
        id: &ThreadId,
        run: u64,
        agent: &ThreadId,
        task: &CheckTask,
        head: String,
        settled: Settled,
        unchecked: Vec<String>,
    ) {
        if self.active_check(id, run).is_none() {
            return;
        }
        let Settled { mut checks, findings } = settled;
        let findings = if task.searches { findings } else { Vec::new() };
        let known: HashSet<&str> = task.threads.iter().map(String::as_str).collect();
        // One the user put aside long ago is closed as soon as it is there again.
        for finding in &findings {
            let key = finding_key(&finding.id);
            let prereview = self.supervisor.thread(id).and_then(|t| t.prereview.as_ref());
            if prereview.is_some_and(|prereview| prereview.is_dismissed(&finding.id))
                && !known.contains(key.as_str())
            {
                let (text, place) = (finding.text.clone(), finding.place.clone());
                let verdict = Some(CheckVerdict::Relevant);
                checks.push((key, prereview::SettledCheck { verdict, text, place }));
            }
        }
        let found = count(findings.len());
        if !findings.is_empty()
            && let Ok(engine) = self.supervisor.engine(id)
        {
            let payload = EventPayload::FindingsAdded { findings, head: head.clone() };
            let events = engine.record(payload, now_ms());
            self.commit(events);
        }

        let at = now_ms();
        let kept = self.discussions_of(id);
        let checks: Vec<(String, ThreadCheck)> = match self.supervisor.thread(id) {
            Some(thread) => {
                let threads = self.threads_of(thread, &kept);
                let checks = checks.into_iter().map(|(key, said)| {
                    let thread = threads.iter().find(|thread| thread.names.contains(&key));
                    let before = thread.and_then(|thread| thread.latest(&kept.checks, |c| c.at));
                    let closed = thread
                        .is_some_and(|t| matches!(t.standing, Standing::Closed | Standing::Gone));
                    let mut check = ThreadCheck {
                        verdict: said.verdict,
                        text: said.text,
                        place: said.place,
                        head: head.clone(),
                        at,
                        turned_at: None,
                    };
                    check.follow(before.or_else(|| kept.checks.get(&key)), closed);
                    (key, check)
                });
                checks.collect()
            }
            None => Vec::new(),
        };
        let asked = &task.threads[..task.asked as usize];
        self.change_discussions(id, |kept| {
            if task.searches {
                kept.searched = Some(SearchedCode { head, at });
            }
            if let Some(run) = kept.check_runs.iter_mut().find(|known| known.id == run) {
                run.found += found;
                run.unchecked.extend(unchecked);
                run.threads.retain(|key| !checks.iter().any(|(known, _)| known == key));
                let silent = run.threads.iter().filter(|key| asked.contains(key)).count();
                if silent > 0 && !run.all {
                    run.problem = Some("The agent said nothing of the thread.".into());
                } else if silent > 0 {
                    run.threads.retain(|key| !asked.contains(key));
                    run.left_out += count(silent);
                }
            }
            kept.checks.extend(checks);
        });
        self.let_checker_go(id, run, agent);
    }

    fn checker_failed(&mut self, id: &ThreadId, run: u64, agent: &ThreadId, problem: String) {
        self.change_check(id, run, |run| run.problem = Some(problem));
        self.let_checker_go(id, run, agent);
    }

    /// The agent is not needed any more. The last one ends the check.
    fn let_checker_go(&mut self, id: &ThreadId, run: u64, agent: &ThreadId) {
        self.checks.agents.retain(|known| known.thread != *agent);
        self.change_check(id, run, |run| run.agents.retain(|known| known != agent));
        self.discard_checker(agent.clone());
        if self.active_check(id, run).is_some_and(|run| run.agents.is_empty()) {
            self.finish_check(id, run);
        }
    }

    fn discard_checker(&mut self, agent: ThreadId) {
        if self.supervisor.thread(&agent).is_some_and(|thread| !thread.archived) {
            let (nobody, _) = Responder::internal();
            self.delete_question(agent, DELETE_PATIENCE, nobody);
        }
    }

    fn finish_check(&mut self, id: &ThreadId, run: u64) {
        let thread = self.supervisor.thread(id);
        let head = thread.and_then(|thread| Some(thread.review.as_ref()?.head.clone()));
        let archived = thread.is_none_or(|thread| thread.archived);
        self.change_discussions(id, |kept| {
            let Some(at) = kept.check_runs.iter().position(|known| known.id == run) else {
                return;
            };
            let mut run = kept.check_runs.remove(at);
            match run.problem.take() {
                // Nobody can try again in an archived review.
                _ if archived => {}
                Some(message) => {
                    run.step = CheckStep::Failed { message };
                    kept.check_runs.push(run);
                }
                None if run.all => {
                    kept.checked = Some(ReviewChecked {
                        head: head.unwrap_or_default(),
                        at: now_ms(),
                        left: run.left_out,
                        found: run.found,
                        unsearched: run.unsearched,
                        unchecked: run.unchecked,
                    });
                }
                None => {}
            }
        });
    }

    /// Stop the check, keeping what is known by now, or put away what is left of one that
    /// ended before it was done.
    pub(super) fn review_stop_check(
        &mut self,
        p: &ReviewCheckParams,
    ) -> Result<KeptDiscussions, RpcError> {
        let id = &p.thread_id;
        self.check_open(id)?;
        let thread = self.supervisor.thread(id).ok_or_else(|| thread_not_found(id))?;
        let kept = self.discussions_of(id);
        let names = p.about.as_ref().map(|about| {
            let name = about.key();
            let threads = self.threads_of(thread, &kept);
            let found = threads.into_iter().find(|thread| thread.names.contains(&name));
            found.map_or_else(|| vec![name], |thread| thread.names)
        });
        let is_it = |run: &CheckRun| match &names {
            None => run.all,
            Some(names) => !run.all && run.threads.iter().any(|key| names.contains(key)),
        };
        let runs: Vec<CheckRun> =
            kept.check_runs.iter().filter(|run| is_it(run)).cloned().collect();
        for run in runs {
            self.checks.agents.retain(|agent| !run.agents.contains(&agent.thread));
            let keep = run.all && run.is_active();
            self.change_discussions(id, |kept| {
                kept.check_runs.retain(|known| known.id != run.id || keep);
                for known in kept.check_runs.iter_mut().filter(|known| known.id == run.id) {
                    known.step = CheckStep::Stopped;
                    known.agents.clear();
                }
            });
            for agent in run.agents {
                self.discard_checker(agent);
            }
        }
        Ok(self.discussions_of(id))
    }

    /// Go on with the checks the last run of the daemon left. Agents that were at work were
    /// interrupted, which [`Self::settle_checks`] tells of.
    pub(super) fn settle_left_checks(&mut self) {
        let reviews = self.supervisor.threads().filter(|thread| thread.review.is_some());
        let reviews: Vec<ThreadId> = reviews.map(|thread| thread.id.clone()).collect();
        for id in reviews {
            for run in self.discussions_of(&id).check_runs {
                if !run.is_active() {
                    continue;
                }
                if run.agents.is_empty() {
                    self.fail_check(&id, run.id, NEVER_BEGAN.into());
                    continue;
                }
                let agents = run.agents.clone().into_iter();
                self.checks.agents.extend(agents.map(|thread| CheckAgent {
                    review: id.clone(),
                    run: run.id,
                    thread,
                    settling: false,
                }));
                for agent in run.agents {
                    if self.never_took_up(&agent, 0) {
                        self.checker_failed(&id, run.id, &agent, NEVER_BEGAN.into());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_threads_go_to_a_few_agents_and_the_rest_wait() {
        assert_eq!(parts(&[]), (vec![], 0));
        assert_eq!(parts(&[10; 41]), (vec![0..40, 40..41], 0));
        let long = PART_CHARS / 2;
        assert_eq!(parts(&[long, long, long]), (vec![0..2, 2..3], 0));
        assert_eq!(parts(&[PART_CHARS * 2, 1]), (vec![0..1, 1..2], 0));
        let (all, left) = parts(&[10; 200]);
        assert_eq!((all.len(), left), (PARTS_MAX, 200 - PARTS_MAX * PART_THREADS));
    }
}
