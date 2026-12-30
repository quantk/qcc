//! Reviews of repositories the user has nowhere: the clones their directories are made
//! from, and cleaning up after reviews that are over.
//!
//! An environment plugin clones and tells whether a clone may go; which there are, who
//! waits for one and when one is no longer needed is decided here.

use std::path::{Path, PathBuf};
use std::time::Duration;

use qcc_domain::{
    EventPayload, ReviewDetail, ReviewEnded, ReviewState, Thread, ThreadId, ThreadState, UserInput,
    remote,
};
use qcc_plugin_host::{EnvironmentRequest, Outcome, PluginHandle, ReviewRequest};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    CleanedReview, CleanupFate, EndedReview, ReviewCleanupParams, ReviewCleanupResult, ReviewClone,
    ReviewClonesResult, ReviewStopCloneParams, ThreadArchiveParams, ThreadArchiveResult,
    ThreadResult,
};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::oneshot;

use super::{
    Command, Core, QUERY_TIMEOUT, Responder, call_environment, environment_error, now_ms, reviews,
    thread_not_found,
};
use crate::clones::{self, CloneRecord, CloneState, NewClone, NotRemoved};

/// Longer than the plugin itself gives git.
const CLONE_TIMEOUT: Duration = Duration::from_secs(65 * 60);
const STATES_TIMEOUT: Duration = Duration::from_secs(90);
/// Not at once: the daemon starts along with the user's work.
const FIRST_CLEANUP: Duration = Duration::from_secs(10 * 60);
const CLEANUP_EVERY: Duration = Duration::from_secs(3 * 60 * 60);
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// A thread whose directory is made once the clone is there, and the message that waits
/// along with it.
type Waiting = (ThreadId, Option<UserInput>);

/// What is known of the clones but not kept.
#[derive(Default)]
pub(super) struct Cloning {
    /// By the ids of the clones being made.
    waiting: std::collections::HashMap<String, Vec<Waiting>>,
    cleaning: bool,
}

/// What of the user's was looked at off the core task.
pub(super) struct Found {
    /// The folder of a project with the repository.
    pub folder: Option<String>,
    /// The addresses the projects' repositories are reached by.
    pub remotes: Vec<String>,
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(codes::INVALID_PARAMS, message)
}

fn plural(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

/// Run a step on the core task. None once the daemon is shutting down.
async fn on_core<T: Send + 'static>(
    commands: &UnboundedSender<Command>,
    step: impl FnOnce(&mut Core) -> T + Send + 'static,
) -> Option<T> {
    let (reply, answer) = oneshot::channel();
    let step = move |core: &mut Core| {
        let _ = reply.send(step(core));
    };
    commands.send(Command::Continue(Box::new(step))).ok()?;
    answer.await.ok()
}

async fn size_of(path: PathBuf) -> u64 {
    tokio::task::spawn_blocking(move || clones::disk_size(&path)).await.unwrap_or_default()
}

/// The addresses to clone a repository from, the likeliest to work first: the way the user
/// reaches that server in their projects (`used`), else ssh, which asks for no password,
/// then https, then http. The server named them, so each has to be a plain one and to lead to
/// the repository of the change.
fn addresses(detail: &ReviewDetail, used: &[String]) -> Result<Vec<String>, String> {
    let keys = &detail.fetch.remotes;
    let shown = |address: &str| format!("{:?}", remote::without_credentials(address));
    let mut plain = Vec::new();
    let mut refused = Vec::new();
    for address in &detail.addresses {
        match remote::clone_address(address, detail.http_server.as_deref()) {
            Ok(remote) if keys.iter().any(|key| key.eq_ignore_ascii_case(&remote.key())) => {
                plain.push((address.clone(), remote));
            }
            Ok(_) => refused.push(format!("{} leads to another repository", shown(address))),
            Err(problem) => refused.push(format!("{}: {problem}", shown(address))),
        }
    }
    if plain.is_empty() {
        let told = if refused.is_empty() { "none".to_owned() } else { refused.join("; ") };
        return Err(format!("its server names no address that qcc clones from ({told})"));
    }
    let used = used
        .iter()
        .filter_map(|url| remote::parse(url))
        .find(|used| plain.iter().any(|(_, remote)| remote.host == used.host))
        .map(|used| used.scheme);
    let rank = |scheme: &str| ["ssh", "https", "http"].iter().position(|known| *known == scheme);
    plain.sort_by_key(|(_, remote)| (Some(&remote.scheme) != used.as_ref(), rank(&remote.scheme)));
    Ok(plain.into_iter().map(|(address, _)| address).collect())
}

/// What to do about a clone that failed, after what git said.
fn cannot_clone(repository: &str, addresses: &[String], error: &str) -> String {
    let mut message = format!("cannot clone {repository}\n{error}");
    if let Some(address) = addresses.first()
        && !error.contains("was stopped")
    {
        message.push_str(&format!(
            "\nqcc clones with the access git has on this computer, an ssh key or a credential \
             helper, and never asks for a password. See whether `git ls-remote {address}` works \
             in a terminal, then try again."
        ));
    }
    message
}

impl Core {
    fn clones_dir(&self) -> PathBuf {
        let own = self.settings.reviews.clones_dir.as_ref();
        own.map_or_else(|| self.config.review_clones_dir(), PathBuf::from)
    }

    /// `dir` is in a clone that qcc deletes when it is no longer used.
    pub(super) fn is_disposable(&self, dir: &str) -> bool {
        self.clones.holding(dir).is_some_and(|clone| !clone.adopted)
    }

    /// Where a review of `detail` would be made from.
    pub(super) fn review_repository(
        &self,
        detail: &ReviewDetail,
        found: &Found,
    ) -> qcc_protocol::methods::ReviewRepository {
        use qcc_protocol::methods::ReviewRepository;
        if let Some(dir) = &found.folder {
            return ReviewRepository::Project { dir: dir.clone() };
        }
        if let Some(clone) = self.clones.of(&detail.fetch.remotes) {
            return ReviewRepository::Cloned { dir: clone.repository_dir() };
        }
        match self.cloning_environment(detail).and_then(|_| {
            addresses(detail, &found.remotes).map_err(|error| {
                invalid(format!("{} cannot be cloned: {error}", detail.summary.repository))
            })
        }) {
            Ok(_) => ReviewRepository::ToClone { dir: self.clones_dir().display().to_string() },
            Err(error) => ReviewRepository::Missing { reason: error.message },
        }
    }

    fn cloning_environment(
        &self,
        detail: &ReviewDetail,
    ) -> Result<(PluginHandle, String), RpcError> {
        // The one reviews are opened in: another could not make a directory from it.
        self.host
            .fetching_environment()
            .filter(|(_, info)| info.clones)
            .map(|(plugin, info)| (plugin.clone(), info.id.clone()))
            .ok_or_else(|| {
                environment_error(format!(
                    "No qcc project has a folder with {}, and no running plugin can clone it. \
                     Turn Git worktree on in the Plugins tab of the settings, or clone the \
                     repository yourself and add its folder to a project.",
                    detail.summary.repository
                ))
            })
    }

    /// The repository to make the directory of a review from. One that nobody has is
    /// being cloned from here on; the threads made from it wait.
    pub(super) fn take_repository(
        &mut self,
        detail: &ReviewDetail,
        found: Found,
    ) -> Result<String, RpcError> {
        if let Some(folder) = found.folder {
            return Ok(folder);
        }
        let now = self.config.clock.now_ms();
        if let Some(clone) = self.clones.of(&detail.fetch.remotes) {
            let (id, dir) = (clone.id.clone(), clone.repository_dir());
            self.clone_used(&id, now);
            return Ok(dir);
        }
        let repository = &detail.summary.repository;
        let (plugin, environment) = self.cloning_environment(detail)?;
        let addresses = addresses(detail, &found.remotes)
            .map_err(|error| invalid(format!("{repository} cannot be cloned: {error}")))?;
        let root = self.clones_dir();
        let new = NewClone {
            root: &root,
            environment: &environment,
            repository,
            remotes: &detail.fetch.remotes,
            now,
        };
        let clone = self.clones.make(&new).map_err(environment_error)?;
        self.cloning.waiting.insert(clone.id.clone(), Vec::new());
        let dir = clone.repository_dir();
        let request = EnvironmentRequest::Clone {
            dir: dir.clone(),
            addresses: addresses.clone(),
            http_server: detail.http_server.clone(),
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let answer =
                call_environment(plugin.clone(), environment.clone(), request, CLONE_TIMEOUT).await;
            let result = match answer {
                Ok(Outcome::Done) => Ok(()),
                Ok(other) => Err(format!("the environment answered {other:?}")),
                Err(error) => {
                    // Whatever went wrong, nothing may go on writing there.
                    let dir = clone.repository_dir();
                    let stop = EnvironmentRequest::StopClone { dir };
                    let _ = call_environment(plugin, environment, stop, QUERY_TIMEOUT).await;
                    Err(cannot_clone(&clone.repository, &addresses, &error.to_string()))
                }
            };
            on_core(&commands, move |core| core.clone_finished(&clone.id, result)).await;
        });
        Ok(dir)
    }

    /// The thread's directory is made from a clone that is not there yet: have it wait.
    /// Gives the message back when there is nothing to wait for.
    pub(super) fn wait_for_clone(
        &mut self,
        id: &ThreadId,
        source_dir: &str,
        prompt: Option<UserInput>,
    ) -> Result<(), Option<UserInput>> {
        let waiting = self
            .clones
            .holding(source_dir)
            .and_then(|clone| self.cloning.waiting.get_mut(&clone.id));
        let Some(waiting) = waiting else { return Err(prompt) };
        waiting.push((id.clone(), prompt));
        // Input queues behind it, as behind the directory itself.
        self.sessions.entry(id.clone()).or_default().starting = true;
        self.record(id, EventPayload::EnvironmentCloning);
        Ok(())
    }

    fn record(&mut self, id: &ThreadId, payload: EventPayload) {
        if let Ok(engine) = self.supervisor.engine(id) {
            let events = engine.record(payload, now_ms());
            self.commit(events);
        }
    }

    /// After a review that was to be made from the clone `dir` could not be: a clone nobody
    /// waits for is not made.
    pub(super) fn give_up_clone(&mut self, dir: &str) {
        let Some(clone) = self.clones.holding(dir) else { return };
        let unwanted = self.cloning.waiting.get(&clone.id).is_some_and(Vec::is_empty);
        if !unwanted {
            return;
        }
        let (id, environment) = (clone.id.clone(), clone.environment.clone());
        let dir = clone.repository_dir();
        self.cloning.waiting.remove(&id);
        // Nobody joins it any more, and a daemon that dies now deletes it at its next
        // start. The files go once git has stopped writing them.
        if let Err(error) = self.clones.change(&id, |clone| clone.state = CloneState::Removing) {
            tracing::error!(%error, "cannot write the list of clones");
        }
        let plugin = self.host.environment(&environment).map(|(plugin, _)| plugin.clone());
        if let Some(plugin) = plugin {
            let stop = EnvironmentRequest::StopClone { dir };
            tokio::spawn(call_environment(plugin, environment, stop, QUERY_TIMEOUT));
        }
    }

    fn clone_finished(&mut self, id: &str, result: Result<(), String>) {
        let waiting = self.cloning.waiting.remove(id);
        let result = match (&waiting, result) {
            (None, _) => Err("cloning was stopped".to_owned()),
            (Some(_), Ok(())) => self
                .clones
                .change(id, |clone| clone.state = CloneState::Ready)
                .map_err(|error| format!("cannot write the list of clones: {error}")),
            (Some(_), Err(error)) => Err(error),
        };
        if result.is_err() {
            self.discard_clone(id);
        }
        for (thread, prompt) in waiting.into_iter().flatten() {
            match &result {
                Ok(()) => {
                    self.waits_no_more(&thread);
                    self.record(&thread, EventPayload::EnvironmentPreparing);
                    let environment = self
                        .supervisor
                        .thread(&thread)
                        .and_then(|thread| thread.environment.clone());
                    if let Some(environment) = environment {
                        self.prepare_environment(&thread, environment, prompt);
                    }
                }
                Err(error) => self.clone_failed(&thread, error.clone()),
            }
        }
    }

    fn waits_no_more(&mut self, id: &ThreadId) {
        if let Some(session) = self.sessions.get_mut(id) {
            session.starting = false;
        }
    }

    fn clone_failed(&mut self, id: &ThreadId, message: String) {
        self.waits_no_more(id);
        self.environment_failed(id, message);
    }

    pub(super) fn review_stop_clone(
        &mut self,
        p: ReviewStopCloneParams,
    ) -> Result<ThreadResult, RpcError> {
        let id = p.thread_id;
        let thread = self.supervisor.thread(&id).ok_or_else(|| thread_not_found(&id))?;
        let dir = thread.environment.as_ref().map(|environment| environment.source_dir.clone());
        let mut waited = false;
        for waiting in self.cloning.waiting.values_mut() {
            let before = waiting.len();
            waiting.retain(|(thread, _)| *thread != id);
            waited |= waiting.len() < before;
        }
        if waited {
            self.clone_failed(&id, "cloning was stopped".into());
            self.give_up_clone(&dir.unwrap_or_default());
        }
        self.thread_result(&id)
    }

    fn clone_used(&mut self, id: &str, at: u64) {
        let changed = self.clones.change(id, |clone| clone.used_at = clone.used_at.max(at));
        if let Err(error) = changed {
            tracing::warn!(%error, "cannot write down that a clone was used");
        }
    }

    /// What was made from a clone was in use until `at`.
    pub(super) fn source_used(&mut self, source_dir: &str, at: u64) {
        if let Some(id) = self.clones.holding(source_dir).map(|clone| clone.id.clone()) {
            self.clone_used(&id, at);
        }
    }

    /// Clones in the user's projects are the user's from now on, also after the project is
    /// gone. A project around all clones, such as the home directory, says nothing of them.
    pub(super) fn adopt_clones(&mut self) {
        let folders: Vec<PathBuf> = self
            .projects
            .iter()
            .flat_map(|project| &project.folders)
            .filter_map(|folder| Path::new(folder).canonicalize().ok())
            .collect();
        let adopted: Vec<String> = self
            .clones
            .all()
            .iter()
            .filter(|clone| !clone.adopted && folders.iter().any(|folder| clone.holds(folder)))
            .map(|clone| clone.id.clone())
            .collect();
        for id in adopted {
            if let Err(error) = self.clones.change(&id, |clone| clone.adopted = true) {
                tracing::error!(%error, "cannot write down that a clone is the user's");
            }
        }
    }

    // ----- cleaning up ------------------------------------------------------------------

    /// Deletes what an earlier daemon left unfinished, and cleans up now and then.
    pub(super) fn start_cleaning(&mut self) {
        self.adopt_clones();
        let unfinished = |clone: &&CloneRecord| clone.state != CloneState::Ready;
        let unfinished: Vec<String> =
            self.clones.all().iter().filter(unfinished).map(|clone| clone.id.clone()).collect();
        for id in unfinished {
            self.discard_clone(&id);
        }
        let commands = self.commands.clone();
        tokio::spawn(async move {
            tokio::time::sleep(FIRST_CLEANUP).await;
            loop {
                let (responder, done) = Responder::internal();
                let clean = move |core: &mut Core| {
                    core.review_cleanup(ReviewCleanupParams { only_due: true }, responder);
                };
                if on_core(&commands, clean).await.is_none() {
                    return;
                }
                if let Ok(Ok(result)) = done.await {
                    tracing::debug!(%result, "cleaned up after reviews");
                }
                tokio::time::sleep(CLEANUP_EVERY).await;
            }
        });
    }

    /// Delete a clone that was never used.
    fn discard_clone(&mut self, id: &str) {
        let Some(clone) = self.removing_clone(id) else { return };
        let commands = self.commands.clone();
        tokio::spawn(async move { remove_clone(&commands, clone, false).await });
    }

    /// From here on nothing is made from the clone.
    fn removing_clone(&mut self, id: &str) -> Option<CloneRecord> {
        if self.clones.get(id)?.adopted {
            return None;
        }
        // Not written down, a crash halfway would leave a broken clone in use.
        if let Err(error) = self.clones.change(id, |clone| clone.state = CloneState::Removing) {
            tracing::error!(%error, "cannot write the list of clones; nothing is deleted");
            return None;
        }
        self.clones.get(id).cloned()
    }

    /// With `was_ready` a clone that was not touched is as good as before.
    fn clone_removed(&mut self, id: &str, was_ready: bool, result: &Result<(), NotRemoved>) {
        let written = match result {
            Ok(()) => self.clones.forget(id),
            Err(not_removed) => {
                let untouched = matches!(not_removed, NotRemoved::Untouched(_));
                let (NotRemoved::Untouched(reason) | NotRemoved::Partly(reason)) = not_removed;
                tracing::warn!(reason, "a clone stays");
                self.clones.change(id, |clone| {
                    clone.problem = Some(reason.clone());
                    if untouched && was_ready {
                        clone.state = CloneState::Ready;
                    }
                })
            }
        };
        if let Err(error) = written {
            tracing::error!(%error, "cannot write the list of clones");
        }
    }

    /// Reviews that were started and are not archived.
    fn started_reviews(&self) -> impl Iterator<Item = &Thread> {
        self.supervisor.threads().filter(|thread| thread.review.is_some() && !thread.archived)
    }

    /// The server told how a change stands.
    pub(super) fn review_state_seen(&mut self, plugin: &str, id: &str, state: ReviewState) {
        let now = self.config.clock.now_ms();
        let changed: Vec<(ThreadId, Option<ReviewEnded>)> = self
            .started_reviews()
            .filter_map(|thread| {
                let review = thread.review.as_ref()?;
                if review.plugin != plugin || review.id != id {
                    return None;
                }
                let ended = (state != ReviewState::Open).then(|| match &review.ended {
                    Some(ended) => ReviewEnded { state, ..ended.clone() },
                    None => ReviewEnded { state, seen_at: now, kept: None },
                });
                (ended != review.ended).then(|| (thread.id.clone(), ended))
            })
            .collect();
        for (thread, ended) in changed {
            self.record(&thread, EventPayload::ReviewEnded { ended });
        }
    }

    fn set_review_kept(&mut self, id: &ThreadId, kept: Option<String>) {
        let ended = self
            .supervisor
            .thread(id)
            .and_then(|thread| thread.review.as_ref()?.ended.clone())
            .filter(|ended| ended.kept != kept);
        if let Some(ended) = ended {
            let ended = Some(ReviewEnded { kept, ..ended });
            self.record(id, EventPayload::ReviewEnded { ended });
        }
    }

    /// Why a review is not to be taken from under someone's hands now.
    fn review_in_hand(&self, thread: &Thread) -> Option<String> {
        let id = &thread.id;
        let under = self.live_descendants(id);
        let family: Vec<&Thread> = std::iter::once(thread)
            .chain(under.iter().filter_map(|(id, _)| self.supervisor.thread(id)))
            .collect();
        for member in &family {
            let queued =
                self.supervisor.engine_ref(&member.id).is_some_and(|e| e.has_queued_input());
            let state = self.thread_state(&member.id);
            if state == Some(ThreadState::Waiting) {
                return Some("its agent waits for your answer".into());
            }
            let busy = state == Some(ThreadState::Working)
                || self.in_transition(&member.id)
                || self.archiving.contains(&member.id)
                || member.pending_resume.is_some();
            if busy || queued || !member.waits.is_empty() || self.wake_due(&member.id) {
                return Some("its agent is at work".into());
            }
        }
        if self.attention.values().any(|seen| family.iter().any(|member| member.id == *seen)) {
            return Some("it is open in front of you".into());
        }
        if family.iter().any(|member| self.terminals_in_use(&member.id).is_some()) {
            return Some("a program runs in its terminal".into());
        }
        let is_question = |id: &ThreadId| {
            self.supervisor.thread(id).is_some_and(|thread| {
                thread.question.is_some() && thread.parent.as_ref() == Some(&family[0].id)
            })
        };
        let others = under.iter().map(|(id, _)| id.clone()).chain(self.sharing(id, &thread.cwd));
        others
            .into_iter()
            .find(|other| !is_question(other))
            .map(|other| format!("thread {other} was started from it or works in its directory"))
    }

    /// What becomes of the directory of a review whose change is over.
    fn ended_fate(&self, thread: &Thread, ended: &ReviewEnded) -> CleanupFate {
        if !self.settings.reviews.deletes_worktrees() {
            return CleanupFate::Kept {
                reason: "the settings keep the directories of reviews".into(),
            };
        }
        match self.review_in_hand(thread).or_else(|| ended.kept.clone()) {
            Some(reason) => CleanupFate::Kept { reason },
            None => CleanupFate::Due { at: ended.seen_at + DAY_MS },
        }
    }

    /// Threads that are not archived and work in a clone or in something made from it.
    fn made_from<'a>(&'a self, clone: &'a CloneRecord) -> impl Iterator<Item = &'a Thread> + 'a {
        self.supervisor.threads().filter(|thread| !thread.archived).filter(|thread| {
            clone.holds(Path::new(&thread.cwd))
                || thread
                    .environment
                    .as_ref()
                    .is_some_and(|environment| clone.holds(Path::new(&environment.source_dir)))
        })
    }

    /// Why a clone is in use or the user's, whatever is in it.
    fn clone_in_hand(&self, clone: &CloneRecord) -> Option<String> {
        if clone.adopted {
            return Some("it is in a qcc project of yours, or was".into());
        }
        let threads: Vec<&Thread> = self.made_from(clone).collect();
        let reviews = threads.iter().filter(|thread| thread.review.is_some()).count();
        if reviews > 0 {
            return Some(format!("{} made from it", plural(reviews, "open review")));
        }
        if let Some(thread) = threads.first() {
            return Some(format!("thread {} works in it", thread.id));
        }
        self.settings.reviews.clone_days().is_none().then(|| "the settings keep clones".to_owned())
    }

    fn clone_due_at(&self, clone: &CloneRecord) -> u64 {
        let days = self.settings.reviews.clone_days().unwrap_or_default();
        clone.used_at.saturating_add(u64::from(days) * DAY_MS)
    }

    fn clone_fate(&self, clone: &CloneRecord) -> CleanupFate {
        if clone.state == CloneState::Making {
            return CleanupFate::Cloning;
        }
        if clone.state == CloneState::Ready
            && let Some(reason) = self.clone_in_hand(clone)
        {
            return CleanupFate::Kept { reason };
        }
        match (&clone.problem, clone.state) {
            (Some(reason), _) => CleanupFate::Kept { reason: reason.clone() },
            (None, CloneState::Ready) => CleanupFate::Due { at: self.clone_due_at(clone) },
            (None, _) => CleanupFate::Due { at: clone.used_at },
        }
    }

    pub(super) fn review_clones(&self, responder: Responder) {
        let now = self.config.clock.now_ms();
        let mut clones: Vec<(PathBuf, ReviewClone)> = self
            .clones
            .all()
            .iter()
            .map(|clone| {
                let threads: Vec<&Thread> = self.made_from(clone).collect();
                let reviews = threads.iter().filter(|thread| thread.review.is_some()).count();
                let used = threads.iter().map(|thread| thread.updated_at);
                let shown = ReviewClone {
                    id: clone.id.clone(),
                    repository: clone.repository.clone(),
                    host: clone.host().to_owned(),
                    dir: clone.repository_dir(),
                    open_reviews: u32::try_from(reviews).unwrap_or(u32::MAX),
                    used_at: used.chain([clone.used_at]).max().unwrap_or_default(),
                    bytes: 0,
                    fate: self.clone_fate(clone),
                };
                (clone.folder.clone(), shown)
            })
            .collect();
        clones.sort_by(|(_, a), (_, b)| (&a.repository, &a.host).cmp(&(&b.repository, &b.host)));
        let mut ended: Vec<(PathBuf, EndedReview)> = self
            .started_reviews()
            .filter_map(|thread| {
                let review = thread.review.as_ref()?;
                let over = review.ended.as_ref()?;
                let shown = EndedReview {
                    thread_id: thread.id.clone(),
                    label: review.label.clone(),
                    title: review.title.clone(),
                    repository: review.repository.clone(),
                    state: over.state,
                    bytes: 0,
                    fate: self.ended_fate(thread, over),
                };
                Some((self.review_dir(thread).unwrap_or_default(), shown))
            })
            .collect();
        ended.sort_by(|(_, a), (_, b)| (&a.repository, &a.label).cmp(&(&b.repository, &b.label)));
        tokio::task::spawn_blocking(move || {
            let mut result = ReviewClonesResult::default();
            for (folder, mut clone) in clones {
                clone.bytes = clones::disk_size(&folder);
                result.bytes += clone.bytes;
                if matches!(clone.fate, CleanupFate::Due { at } if at <= now) {
                    result.frees += clone.bytes;
                }
                result.clones.push(clone);
            }
            for (dir, mut review) in ended {
                review.bytes = clones::disk_size(&dir);
                if matches!(review.fate, CleanupFate::Due { .. }) {
                    result.frees += review.bytes;
                }
                result.ended.push(review);
            }
            responder.reply(Ok(result));
        });
    }

    /// The directory made for a review, while it is there.
    fn review_dir(&self, thread: &Thread) -> Option<PathBuf> {
        let ready = thread
            .environment
            .as_ref()
            .is_some_and(|environment| environment.state == qcc_domain::EnvironmentState::Ready);
        ready.then(|| PathBuf::from(&thread.cwd))
    }

    pub(super) fn review_cleanup(&mut self, p: ReviewCleanupParams, responder: Responder) {
        if self.cloning.cleaning {
            return responder.reply::<ReviewCleanupResult>(Err(RpcError::new(
                codes::THREAD_BUSY,
                "qcc is cleaning up already; try again in a moment",
            )));
        }
        self.cloning.cleaning = true;
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let mut done = ReviewCleanupResult::default();
            let _ = clean_reviews(&commands, p.only_due, &mut done).await;
            let _ = clean_clones(&commands, &mut done).await;
            on_core(&commands, |core| core.cloning.cleaning = false).await;
            responder.reply(Ok(done));
        });
    }

    /// The reviews whose servers are to be asked, by plugin; one that is not running is
    /// named by its id.
    fn reviews_to_ask(&self) -> Vec<(Result<PluginHandle, String>, Vec<String>)> {
        if !self.settings.reviews.deletes_worktrees() {
            return Vec::new();
        }
        let mut asked: std::collections::BTreeMap<&str, Vec<String>> = Default::default();
        for review in self.started_reviews().filter_map(|thread| thread.review.as_ref()) {
            let ids = asked.entry(&review.plugin).or_default();
            if !ids.contains(&review.id) {
                ids.push(review.id.clone());
            }
        }
        let plugin = |id: &str| self.review_source(id).map_err(|_| id.to_owned());
        asked.into_iter().map(|(id, ids)| (plugin(id), ids)).collect()
    }

    /// Start archiving a review whose change was just confirmed to be over. None: it stays
    /// for now, and nothing has to be said of it.
    fn archive_ended(&mut self, id: &ThreadId, only_due: bool) -> Option<Archiving> {
        let thread = self.supervisor.thread(id)?.clone();
        let review = thread.review.as_ref()?;
        let ended = review.ended.as_ref()?;
        let now = self.config.clock.now_ms();
        if thread.archived || (only_due && now < ended.seen_at + DAY_MS) {
            return None;
        }
        let label = format!("{} ({})", review.label, review.repository);
        if let Some(reason) = self.review_in_hand(&thread) {
            return Some(Archiving::InHand(format!("{label}: {reason}")));
        }
        let (responder, answer) = Responder::internal();
        let archive = ThreadArchiveParams {
            thread_id: id.clone(),
            force: false,
            descendants: false,
            stop_terminals: false,
            progress: None,
        };
        let cleaned = CleanedReview {
            thread_id: id.clone(),
            label: review.label.clone(),
            repository: review.repository.clone(),
        };
        self.thread_archive(archive, responder);
        Some(Archiving::Started { cleaned, label, answer })
    }

    /// The clones to delete now, as far as can be told without looking into them.
    fn clones_due(&self) -> Vec<(CloneRecord, Option<PluginHandle>)> {
        let now = self.config.clock.now_ms();
        let due = |clone: &&CloneRecord| match clone.state {
            CloneState::Making => false,
            CloneState::Removing => true,
            CloneState::Ready => {
                self.clone_in_hand(clone).is_none() && self.clone_due_at(clone) <= now
            }
        };
        let plugin = |clone: &CloneRecord| {
            self.host.environment(&clone.environment).map(|(plugin, _)| plugin.clone())
        };
        self.clones.all().iter().filter(due).map(|clone| (clone.clone(), plugin(clone))).collect()
    }

    /// Take a clone that was looked into out of use, unless someone needs it meanwhile.
    fn take_due_clone(&mut self, id: &str) -> Option<CloneRecord> {
        self.adopt_clones();
        let due = self.clones_due().iter().any(|(clone, _)| clone.id == id);
        due.then(|| self.removing_clone(id)).flatten()
    }
}

enum Archiving {
    InHand(String),
    Started {
        cleaned: CleanedReview,
        label: String,
        answer: oneshot::Receiver<Result<serde_json::Value, RpcError>>,
    },
}

async fn remove_clone(
    commands: &UnboundedSender<Command>,
    clone: CloneRecord,
    was_ready: bool,
) -> Option<Result<(), NotRemoved>> {
    let id = clone.id.clone();
    let result = tokio::task::spawn_blocking(move || clones::remove(&clone)).await.ok()?;
    on_core(commands, move |core| {
        core.clone_removed(&id, was_ready, &result);
        result
    })
    .await
}

/// Archive the reviews whose servers say, now, that their changes are over.
async fn clean_reviews(
    commands: &UnboundedSender<Command>,
    only_due: bool,
    done: &mut ReviewCleanupResult,
) -> Option<()> {
    for (plugin, ids) in on_core(commands, |core| core.reviews_to_ask()).await? {
        let plugin = match plugin {
            Ok(plugin) => plugin,
            Err(id) => {
                done.unanswered.push(format!("the plugin {id} is not running"));
                continue;
            }
        };
        let request = ReviewRequest::States { ids: ids.clone() };
        let states = match reviews::ask(&plugin, request, STATES_TIMEOUT).await {
            Ok(Outcome::ReviewStates(states)) => states,
            Ok(other) => {
                done.unanswered.push(reviews::wrong_answer(&plugin, &other));
                continue;
            }
            Err(error) => {
                done.unanswered.push(error);
                continue;
            }
        };
        let silent = ids.iter().filter(|id| !states.iter().any(|(told, _)| told == *id)).count();
        if silent > 0 {
            let reviews = plural(silent, "review");
            done.unanswered.push(format!("{}: nothing was told of {reviews}", plugin.id()));
        }
        let from = plugin.id().to_owned();
        let over = on_core(commands, move |core| {
            for (id, state) in &states {
                core.review_state_seen(&from, id, *state);
            }
            let is_over = |thread: &&Thread| {
                thread.review.as_ref().is_some_and(|review| {
                    review.plugin == from
                        && states.iter().any(|(id, state)| {
                            *id == review.id && *state != ReviewState::Open && ids.contains(id)
                        })
                })
            };
            core.started_reviews().filter(is_over).map(|thread| thread.id.clone()).collect()
        });
        let over: Vec<ThreadId> = over.await?;
        for id in over {
            let thread = id.clone();
            let dir = on_core(commands, move |core| {
                core.supervisor.thread(&thread).and_then(|thread| core.review_dir(thread))
            });
            let dir = dir.await?;
            let bytes = match dir.clone() {
                Some(dir) => size_of(dir).await,
                None => 0,
            };
            let thread = id.clone();
            match on_core(commands, move |core| core.archive_ended(&thread, only_due)).await? {
                None => {}
                Some(Archiving::InHand(line)) => done.kept.push(line),
                Some(Archiving::Started { cleaned, label, answer }) => {
                    let refused = match answer.await.ok()? {
                        Err(error) => Some(error.message),
                        Ok(result) => serde_json::from_value::<ThreadArchiveResult>(result)
                            .ok()
                            .and_then(|result| result.refused.into_iter().next())
                            .map(|refusal| refusal.message),
                    };
                    match refused {
                        None => {
                            done.archived.push(cleaned);
                            done.freed += bytes;
                        }
                        Some(reason) => {
                            let reason = match &dir {
                                Some(dir) => {
                                    reason.replace(&dir.display().to_string(), "its worktree")
                                }
                                None => reason,
                            };
                            done.kept.push(format!("{label}: {reason}"));
                            on_core(commands, move |core| core.set_review_kept(&id, Some(reason)))
                                .await?;
                        }
                    }
                }
            }
        }
    }
    Some(())
}

/// Delete the clones that were not used for as long as the settings say.
async fn clean_clones(
    commands: &UnboundedSender<Command>,
    done: &mut ReviewCleanupResult,
) -> Option<()> {
    let due = on_core(commands, |core| {
        core.adopt_clones();
        core.clones_due()
    });
    for (clone, plugin) in due.await? {
        let (id, repository) = (clone.id.clone(), clone.repository.clone());
        // One that is already half gone was looked into before.
        let was_ready = clone.state == CloneState::Ready;
        if was_ready {
            let missing = !Path::new(&clone.folder).exists();
            let looked = match plugin {
                _ if missing => Ok(()),
                None => Err("the plugin that made it is not running".to_owned()),
                Some(plugin) => {
                    let request = EnvironmentRequest::CheckClone { dir: clone.repository_dir() };
                    let environment = clone.environment.clone();
                    match call_environment(plugin, environment, request, QUERY_TIMEOUT).await {
                        Ok(Outcome::Done) => Ok(()),
                        Ok(other) => Err(format!("the environment answered {other:?}")),
                        Err(error) => Err(error.to_string()),
                    }
                }
            };
            if let Err(reason) = looked {
                done.kept.push(format!("the clone of {repository}: {reason}"));
                let problem = Some(reason);
                on_core(commands, move |core| core.clones.change(&id, |c| c.problem = problem))
                    .await?
                    .ok();
                continue;
            }
        }
        let bytes = size_of(clone.folder.clone()).await;
        let taken = on_core(commands, move |core| core.take_due_clone(&id)).await?;
        let Some(clone) = taken else { continue };
        match remove_clone(commands, clone, was_ready).await? {
            Ok(()) => {
                done.deleted.push(repository);
                done.freed += bytes;
            }
            Err(NotRemoved::Untouched(reason) | NotRemoved::Partly(reason)) => {
                done.kept.push(format!("the clone of {repository}: {reason}"));
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SSH: &str = "git@git.example.com:shop/api.git";
    const HTTPS: &str = "https://gitlab.example.com/shop/api.git";

    fn chosen(told: &[&str], used: &[&str]) -> Result<Vec<String>, String> {
        chosen_with(told, used, None)
    }

    fn chosen_with(
        told: &[&str],
        used: &[&str],
        http_server: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let detail = serde_json::json!({
            "summary": {
                "id": "1", "server": "https://gitlab.example.com", "label": "!1", "title": "One",
                "url": "https://gitlab.example.com/1", "repository": "shop/api", "author": "me",
                "standing": "waitingForMe", "updated_at": 0,
            },
            "description": "", "source_branch": "one", "target_branch": "main", "head": "1a",
            "state": "open", "files": [],
            "fetch": {
                "remotes": ["gitlab.example.com/shop/api", "git.example.com/Shop/api"],
                "head_ref": "refs/1", "base_ref": "refs/heads/main", "commit": "1a",
            },
            "addresses": told, "http_server": http_server,
        });
        let used: Vec<String> = used.iter().map(|url| (*url).to_owned()).collect();
        addresses(&serde_json::from_value(detail).unwrap(), &used)
    }

    #[test]
    fn the_way_the_user_reaches_the_server_is_tried_first() {
        assert_eq!(chosen(&[HTTPS, SSH], &[]).unwrap(), [SSH, HTTPS]);
        let used = ["git@github.com:me/x.git", "https://gitlab.example.com/shop/web.git"];
        assert_eq!(chosen(&[SSH, HTTPS], &used).unwrap(), [HTTPS, SSH]);
        let used = ["ssh://git@git.example.com/shop/web"];
        assert_eq!(chosen(&[HTTPS, SSH], &used).unwrap(), [SSH, HTTPS]);
    }

    #[test]
    fn plain_http_is_the_last_resort_and_only_for_the_server_set_up_with_it() {
        let http = "http://gitlab.example.com/shop/api.git";
        let with = |used: &[&str], server| chosen_with(&[http, HTTPS, SSH], used, server).unwrap();
        assert_eq!(with(&[], None), [SSH, HTTPS]);
        assert_eq!(with(&[], Some("gitlab.example.com:8080")), [SSH, HTTPS]);
        assert_eq!(with(&[], Some("gitlab.example.com")), [SSH, HTTPS, http]);
        let used = ["http://gitlab.example.com/shop/web.git"];
        assert_eq!(with(&used, Some("gitlab.example.com")), [http, SSH, HTTPS]);
        let error = chosen(&[http], &used).unwrap_err();
        assert!(error.contains("name with http://"), "{error}");
    }

    #[test]
    fn an_address_that_is_not_plain_or_of_another_repository_is_left_out() {
        let elsewhere = "https://evil.example.com/shop/api.git";
        let password = "https://me:secret@gitlab.example.com/shop/api.git";
        assert_eq!(chosen(&[elsewhere, password, "ext::sh", HTTPS], &[]).unwrap(), [HTTPS]);
        let error = chosen(&[elsewhere], &[]).unwrap_err();
        assert!(error.contains("leads to another repository"), "{error}");
        assert!(chosen(&[], &[]).unwrap_err().contains("(none)"));
    }
}
