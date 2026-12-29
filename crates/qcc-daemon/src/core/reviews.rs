//! Changes to review: what plugins with the `reviews` permission list, and the threads
//! opened from them. Which code host a review is on is the plugin's business; the core
//! finds the repository among the user's projects, or has it cloned (see [`super::clones`]),
//! and has an environment fetch the change.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use qcc_domain::{
    EnvironmentFetch, EnvironmentState, EventPayload, PermissionMode, ProviderId, ReviewDetail,
    ReviewList, ReviewScope, ReviewSourceInfo, ReviewState, ReviewSummary, Thread,
    ThreadEnvironment, ThreadId, ThreadReview,
};
use qcc_plugin_host::{EnvironmentRequest, Outcome, PluginHandle, PluginRequest, ReviewRequest};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, ReviewFindParams, ReviewFindResult, ReviewGetResult, ReviewListParams, ReviewListResult,
    ReviewListScope, ReviewRef, ReviewSetViewedParams, ReviewSource, ReviewStartParams,
    ReviewUpdateParams, ThreadResult, ThreadSpawnParams,
};

use super::clones::Found;
use super::threads::SpawnOrigin;
use super::{
    Command, Core, PREPARE_TIMEOUT, Responder, call_environment, environment_error, now_ms,
    thread_not_found,
};
use crate::project_key;

/// A plugin asks its servers for many reviews one by one, and may be told to wait.
const LIST_TIMEOUT: Duration = Duration::from_secs(90);
pub(super) const ONE_TIMEOUT: Duration = Duration::from_secs(60);

fn failed(message: impl Into<String>) -> RpcError {
    RpcError::new(codes::PLUGIN_ERROR, message)
}

pub(super) async fn ask(
    plugin: &PluginHandle,
    request: ReviewRequest,
    limit: Duration,
) -> Result<Outcome, String> {
    match tokio::time::timeout(limit, plugin.call(PluginRequest::Review(request))).await {
        Ok(Ok(outcome)) => Ok(outcome),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err(format!("{} did not answer within {} s", plugin.id(), limit.as_secs())),
    }
}

pub(super) fn wrong_answer(plugin: &PluginHandle, outcome: &Outcome) -> String {
    tracing::warn!(plugin = plugin.id(), ?outcome, "a review request got another answer");
    format!("{} answered something else than it was asked", plugin.id())
}

async fn listed(
    plugin: &PluginHandle,
    scope: ReviewScope,
    fresh: bool,
) -> Result<ReviewList, String> {
    match ask(plugin, ReviewRequest::List { scope, fresh }, LIST_TIMEOUT).await? {
        Outcome::ReviewList(list) => Ok(list),
        other => Err(wrong_answer(plugin, &other)),
    }
}

pub(super) async fn detail(plugin: &PluginHandle, id: String) -> Result<ReviewDetail, RpcError> {
    match ask(plugin, ReviewRequest::Get { id }, ONE_TIMEOUT).await.map_err(failed)? {
        Outcome::ReviewDetail(detail) => Ok(*detail),
        other => Err(failed(wrong_answer(plugin, &other))),
    }
}

/// The first of `folders` whose repository has one of `remotes`.
fn folder_with(folders: &[String], remotes: &[String]) -> Option<String> {
    let wanted = |key: &String| remotes.iter().any(|remote| remote.eq_ignore_ascii_case(key));
    folders.iter().find(|dir| project_key::remote_keys(Path::new(dir)).iter().any(wanted)).cloned()
}

/// Git's files are read off the core task: a project may be on a slow disk. With
/// `use_projects` a folder that has the repository is looked for.
async fn look_into(folders: Vec<String>, remotes: Vec<String>, use_projects: bool) -> Found {
    let look = move || Found {
        folder: folder_with(&folders, &remotes).filter(|_| use_projects),
        remotes: folders.iter().flat_map(|dir| project_key::remote_urls(Path::new(dir))).collect(),
    };
    let nothing = || Found { folder: None, remotes: Vec::new() };
    tokio::task::spawn_blocking(look).await.unwrap_or_else(|_| nothing())
}

/// Only an open change is reviewed: once merged, it is a part of its target and has no
/// diff against it.
fn check_open_change(detail: &ReviewDetail) -> Result<(), RpcError> {
    let what = match detail.state {
        ReviewState::Open => return Ok(()),
        ReviewState::Merged => "merged",
        ReviewState::Closed => "closed",
    };
    let label = &detail.summary.label;
    Err(RpcError::new(
        codes::INVALID_PARAMS,
        format!("{label} is {what} already: there is nothing to review"),
    ))
}

impl Core {
    /// By id, so that the order does not depend on when each was turned on.
    fn review_sources(&self) -> Vec<(PluginHandle, ReviewSourceInfo)> {
        let mut sources: Vec<_> = self
            .host
            .review_sources()
            .map(|(plugin, info)| (plugin.clone(), info.clone()))
            .collect();
        sources.sort_by(|(a, _), (b, _)| a.id().cmp(b.id()));
        sources
    }

    pub(super) fn review_source(&self, plugin: &str) -> Result<PluginHandle, RpcError> {
        self.host
            .review_sources()
            .find(|(handle, _)| handle.id() == plugin)
            .map(|(handle, _)| handle.clone())
            .ok_or_else(|| failed(format!("no running plugin {plugin:?} lists reviews")))
    }

    fn project_folders(&self) -> Vec<String> {
        self.projects.iter().flat_map(|project| &project.folders).cloned().collect()
    }

    pub(super) fn review_list(&self, p: ReviewListParams, responder: Responder) {
        let sources = self.review_sources();
        let folders = self.project_folders();
        let cloned: Vec<String> =
            self.clones.all().iter().flat_map(|clone| clone.remotes.clone()).collect();
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let scope = match p.scope {
                ReviewListScope::InvolvingMe => ReviewScope::InvolvingMe,
                ReviewListScope::InProjects => {
                    let keys = tokio::task::spawn_blocking(move || {
                        let keys =
                            folders.iter().flat_map(|d| project_key::remote_keys(Path::new(d)));
                        keys.chain(cloned).collect::<BTreeSet<String>>()
                    });
                    ReviewScope::InRepositories(
                        keys.await.unwrap_or_default().into_iter().collect(),
                    )
                }
            };
            let asked: Vec<_> = sources
                .into_iter()
                .map(|(plugin, info)| {
                    let scope = scope.clone();
                    tokio::spawn(async move {
                        let answer = listed(&plugin, scope, p.fresh).await;
                        let (list, error) = match answer {
                            Ok(list) => (list, None),
                            Err(error) => (ReviewList::default(), Some(error)),
                        };
                        ReviewSource {
                            plugin: plugin.id().to_owned(),
                            info,
                            error,
                            servers: list.servers,
                            reviews: list.reviews,
                        }
                    })
                })
                .collect();
            let mut sources = Vec::new();
            for task in asked {
                sources.extend(task.await.ok());
            }
            let discussed =
                |summary: &ReviewSummary| Some((summary.id.clone(), summary.discussed.clone()?));
            let listed: Vec<(String, Vec<_>)> = sources
                .iter()
                .map(|source| {
                    let reviews = source.reviews.iter().filter_map(discussed);
                    (source.plugin.clone(), reviews.collect())
                })
                .collect();
            responder.reply(Ok(ReviewListResult { sources }));
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                for (plugin, reviews) in listed {
                    core.reviews_listed(&plugin, &reviews);
                }
            })));
        });
    }

    pub(super) fn review_get(&self, p: ReviewRef, responder: Responder) {
        let plugin = match self.review_source(&p.plugin) {
            Ok(plugin) => plugin,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let folders = self.project_folders();
        let use_projects = self.settings.reviews.uses_projects();
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let review = match detail(&plugin, p.id).await {
                Ok(review) => review,
                Err(error) => return responder.reply::<Empty>(Err(error)),
            };
            let found = look_into(folders, review.fetch.remotes.clone(), use_projects).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.review_state_seen(plugin.id(), &review.summary.id, review.state);
                let repository = core.review_repository(&review, &found);
                responder.reply(Ok(ReviewGetResult { review, repository }));
            })));
        });
    }

    /// Asks one plugin after another: the first that knows the link has it.
    pub(super) fn review_find(&self, p: ReviewFindParams, responder: Responder) {
        let sources = self.review_sources();
        tokio::spawn(async move {
            for (plugin, _) in sources {
                let request = ReviewRequest::Find { url: p.url.clone() };
                match ask(&plugin, request, ONE_TIMEOUT).await {
                    Ok(Outcome::ReviewFound(Some(id))) => {
                        let found = ReviewRef { plugin: plugin.id().to_owned(), id };
                        return responder.reply(Ok(ReviewFindResult { found: Some(found) }));
                    }
                    Ok(Outcome::ReviewFound(None)) => {}
                    Ok(other) => {
                        wrong_answer(&plugin, &other);
                    }
                    Err(error) => {
                        tracing::warn!(plugin = plugin.id(), %error, "cannot look a link up");
                    }
                }
            }
            responder.reply(Ok(ReviewFindResult { found: None }));
        });
    }

    fn open_review(&self, plugin: &str, id: &str) -> Option<&Thread> {
        self.supervisor.threads().find(|thread| {
            !thread.archived
                && !self.archiving.contains(&thread.id)
                && thread
                    .review
                    .as_ref()
                    .is_some_and(|review| review.plugin == plugin && review.id == id)
        })
    }

    /// The review is there or on its way: there is nothing to start.
    fn review_stands(&self, thread: &Thread) -> bool {
        self.in_transition(&thread.id)
            || thread
                .environment
                .as_ref()
                .is_some_and(|environment| environment.state == EnvironmentState::Ready)
    }

    pub(super) fn review_start(&self, p: ReviewStartParams, responder: Responder) {
        if let Some(thread) = self.open_review(&p.plugin, &p.id)
            && self.review_stands(thread)
        {
            return responder.reply(Ok(ThreadResult { thread: thread.clone() }));
        }
        let plugin = match self.review_source(&p.plugin) {
            Ok(plugin) => plugin,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let folders = self.project_folders();
        let use_projects = self.settings.reviews.uses_projects();
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let detail = match detail(&plugin, p.id.clone()).await {
                Ok(detail) => detail,
                Err(error) => return responder.reply::<Empty>(Err(error)),
            };
            if let Err(error) = check_open_change(&detail) {
                return responder.reply::<Empty>(Err(error));
            }
            let found = look_into(folders, detail.fetch.remotes.clone(), use_projects).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                responder.reply(core.start_review(p, &detail, found));
            })));
        });
    }

    fn start_review(
        &mut self,
        p: ReviewStartParams,
        detail: &ReviewDetail,
        found: Found,
    ) -> Result<ThreadResult, RpcError> {
        let review = ThreadReview::new(p.plugin.clone(), detail);
        // Looked up again, by the id the plugin itself gives: another window may have started
        // it meanwhile.
        if let Some(thread) = self.open_review(&p.plugin, &review.id).cloned() {
            if self.review_stands(&thread) {
                return Ok(ThreadResult { thread });
            }
            let folder = self.take_repository(detail, found)?;
            let started = self.reopen_review(&thread, review, detail.fetch.clone(), folder.clone());
            self.give_up_clone(&folder);
            let started = started?;
            self.wish_for_prereview(&started.thread.id, p.prereview);
            return self.thread_result(&started.thread.id);
        }
        let environment =
            self.host.fetching_environment().map(|(_, info)| info.id.clone()).ok_or_else(|| {
                environment_error(
                    "No running plugin can fetch a change into a directory of its own; turn Git \
                     worktree on in the Plugins tab of the settings.",
                )
            })?;
        let permission_mode = self.review_mode(&p.provider)?;
        let folder = self.take_repository(detail, found)?;
        let params = ThreadSpawnParams {
            permission_mode,
            provider: p.provider,
            model: p.model,
            effort: p.effort,
            cwd: folder.clone(),
            environment: Some(environment),
            base: None,
            environment_dir: None,
            branch: None,
            reuse_branch: false,
            prompt: None,
            attachments: Vec::new(),
            parent: None,
            project: None,
            skills_enabled: Vec::new(),
            skills_disabled: Vec::new(),
            started_by: None,
            hidden: false,
            report_to_parent: None,
        };
        let origin = SpawnOrigin::Review(Box::new(review), detail.fetch.clone());
        let spawned = self.spawn_thread(params, origin);
        // Unless the thread waits for it.
        self.give_up_clone(&folder);
        let id = spawned?.thread.id;
        self.wish_for_prereview(&id, p.prereview);
        self.thread_result(&id)
    }

    /// The mode of a review's own thread. The change is read without its agent, so an
    /// agent with nothing as strict as the settings ask is no reason to refuse it: the
    /// thread is as strict as that agent can be.
    fn review_mode(&self, provider: &ProviderId) -> Result<Option<PermissionMode>, RpcError> {
        let supported = self.permission_modes(provider)?;
        Ok(self.settings.reviews.mode().fit(&supported).or(supported.into_iter().min()))
    }

    /// The mode a question is asked in: the one the settings give reviews now, whatever
    /// mode the review started in, or the nearest stricter one of the agent's.
    pub(super) fn question_mode(
        &self,
        provider: &ProviderId,
    ) -> Result<Option<PermissionMode>, RpcError> {
        let supported = self.permission_modes(provider)?;
        // An agent without modes always runs as its own configuration says.
        if supported.is_empty() {
            return Ok(None);
        }
        let wanted = self.settings.reviews.mode();
        wanted.fit(&supported).map(Some).ok_or_else(|| {
            RpcError::new(
                codes::INVALID_PARAMS,
                format!(
                    "provider {provider} has no permission mode as strict as {:?}, which the \
                     settings give reviews; pick another agent, or another mode in the Reviews \
                     tab of the settings",
                    wanted.as_str()
                ),
            )
        })
    }

    /// Try again to make the directory of a review that has none, at the commit under
    /// review now.
    fn reopen_review(
        &mut self,
        thread: &Thread,
        mut review: ThreadReview,
        fetch: EnvironmentFetch,
        folder: String,
    ) -> Result<ThreadResult, RpcError> {
        let id = thread.id.clone();
        let Some(environment) = thread.environment.clone() else {
            return Err(environment_error(format!("the review {id} has no directory of its own")));
        };
        if let Some(before) = thread.review.as_ref().filter(|before| before.head == review.head) {
            review.viewed.clone_from(&before.viewed);
        }
        let environment = ThreadEnvironment {
            source_dir: folder,
            state: EnvironmentState::Pending,
            fetch: Some(fetch),
            cloning: false,
            ..environment
        };
        let engine = self.supervisor.engine(&id).map_err(|_| thread_not_found(&id))?;
        let now = now_ms();
        let mut events = engine.record(EventPayload::ReviewAttached { review }, now);
        let attached = EventPayload::EnvironmentAttached { environment: environment.clone() };
        events.extend(engine.record(attached, now));
        self.commit(events);
        self.prepare_environment(&id, environment, None);
        self.thread_result(&id)
    }

    /// Whether a thread with its directory just made waits for the user's first message
    /// instead of starting its agent: reading a change costs no request to a model.
    pub(super) fn waits_for_first_message(&self, id: &ThreadId) -> bool {
        self.supervisor.thread(id).is_some_and(|thread| thread.review.is_some())
    }

    /// The review `id`, if no agent works among its files.
    fn review_to_update(&self, id: &ThreadId) -> Result<(&Thread, &ThreadReview), RpcError> {
        let (thread, review) = self.review_in_use(id)?;
        let label = &review.label;
        let busy = |message| Err(RpcError::new(codes::THREAD_BUSY, message));
        if self.working(id) {
            return busy(format!(
                "the agent of the review works among the files of {label}; update once it is done"
            ));
        }
        let working = self.sharing(id, &thread.cwd).into_iter().find(|other| self.working(other));
        let asked = working.and_then(|other| self.supervisor.thread(&other));
        let checks = asked.and_then(|thread| thread.question.as_ref()?.check.as_ref()).is_some();
        match asked.map(|thread| (thread, thread.question.is_some())) {
            None => Ok((thread, review)),
            Some(_) if checks => busy(format!(
                "an agent compares threads of {label} with the code; update once it is done, or \
                 stop it"
            )),
            Some((asked, true)) if !asked.pending_interactions.is_empty() => busy(format!(
                "a question about {label} waits for your answer; answer or stop it, then update"
            )),
            Some((_, true)) => busy(format!(
                "a question about {label} is being answered; update once the answer is there, or \
                 stop it"
            )),
            Some((other, false)) => busy(format!(
                "thread {} works among the files of {label}; update once it is done",
                other.id
            )),
        }
    }

    pub(super) fn review_update(&self, p: ReviewUpdateParams, responder: Responder) {
        let id = p.thread_id;
        let asked = self
            .review_to_update(&id)
            .map(|(_, review)| review.clone())
            .and_then(|review| Ok((self.review_source(&review.plugin)?, review.id)));
        let (plugin, review) = match asked {
            Ok(asked) => asked,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let detail = detail(&plugin, review).await.and_then(|detail| {
                check_open_change(&detail)?;
                Ok(detail)
            });
            let detail = match detail {
                Ok(detail) => detail,
                Err(error) => return responder.reply::<Empty>(Err(error)),
            };
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.update_review(id, detail, responder);
            })));
        });
    }

    pub(super) fn update_review(
        &mut self,
        id: ThreadId,
        detail: ReviewDetail,
        responder: Responder,
    ) {
        // Looked at again: the server took its time to tell of the change.
        let paths = match self.review_to_update(&id) {
            Ok((_, now))
                if (&now.head, &now.target_branch) == (&detail.head, &detail.target_branch) =>
            {
                return responder.reply(self.thread_result(&id));
            }
            Ok((_, review)) => review.viewed.clone(),
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let (plugin, environment, cwd) = match self.ready_environment(&id) {
            Ok(Some(found)) => found,
            Ok(None) => {
                let error = environment_error("the files of the review are not here");
                return responder.reply::<Empty>(Err(error));
            }
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let mut held = self.sharing(&id, &cwd);
        held.push(id.clone());
        for thread in &held {
            self.sessions.entry(thread.clone()).or_default().updating = true;
        }
        let fetch = detail.fetch.clone();
        let request = EnvironmentRequest::Update { thread: id.clone(), cwd, fetch, paths };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let result = call_environment(plugin, environment, request, PREPARE_TIMEOUT).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                for thread in held {
                    if let Some(session) = core.sessions.get_mut(&thread) {
                        session.updating = false;
                    }
                }
                responder.reply(match result {
                    Ok(Outcome::EnvironmentUpdated { base, unchanged }) => {
                        core.review_moved(&id, &detail, base, &unchanged)
                    }
                    Ok(other) => {
                        Err(environment_error(format!("the environment answered {other:?}")))
                    }
                    Err(error) => Err(environment_error(error.to_string())),
                });
            })));
        });
    }

    fn review_moved(
        &mut self,
        id: &ThreadId,
        detail: &ReviewDetail,
        base: Option<String>,
        unchanged: &[String],
    ) -> Result<ThreadResult, RpcError> {
        let thread = self.supervisor.thread(id).ok_or_else(|| thread_not_found(id))?;
        if let Some(before) = &thread.review {
            // As marked now: a mark may have been taken back meanwhile.
            let viewed = before.viewed.iter().filter(|path| unchanged.contains(path));
            let review = ThreadReview {
                base,
                viewed: viewed.cloned().collect(),
                ..ThreadReview::new(before.plugin.clone(), detail)
            };
            if let Ok(engine) = self.supervisor.engine(id) {
                let events = engine.record(EventPayload::ReviewAttached { review }, now_ms());
                self.commit(events);
            }
            self.comments_moved(id);
            self.discussions_moved(id);
        }
        self.thread_result(id)
    }

    pub(super) fn review_set_viewed(
        &mut self,
        p: ReviewSetViewedParams,
    ) -> Result<ThreadResult, RpcError> {
        let thread =
            self.supervisor.thread(&p.thread_id).ok_or_else(|| thread_not_found(&p.thread_id))?;
        let Some(review) = &thread.review else {
            return Err(RpcError::new(
                codes::INVALID_PARAMS,
                format!("thread {} is not a review", p.thread_id),
            ));
        };
        if review.viewed.contains(&p.path) != p.viewed
            && let Ok(engine) = self.supervisor.engine(&p.thread_id)
        {
            let marked = EventPayload::ReviewFileViewed { path: p.path, viewed: p.viewed };
            let events = engine.record(marked, now_ms());
            self.commit(events);
        }
        self.thread_result(&p.thread_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkout(dir: &Path, remotes: &[(&str, &str)]) -> String {
        let git = dir.join(".git");
        std::fs::create_dir_all(&git).unwrap();
        let config: String = remotes
            .iter()
            .map(|(name, url)| format!("[remote \"{name}\"]\n\turl = {url}\n"))
            .collect();
        std::fs::write(git.join("config"), config).unwrap();
        dir.display().to_string()
    }

    #[test]
    fn the_folder_is_found_by_any_remote_of_its_repository() {
        let tmp = tempfile::tempdir().unwrap();
        let other = checkout(&tmp.path().join("a"), &[("origin", "git@gitlab.com:shop/web.git")]);
        // Cloned from a fork, with the repository itself as another remote.
        let fork = checkout(
            &tmp.path().join("b"),
            &[
                ("origin", "git@gitlab.com:me/shop-api.git"),
                ("upstream", "https://token@GitLab.com/Shop/shop-api.git"),
            ],
        );
        let plain = tmp.path().join("notes");
        std::fs::create_dir_all(&plain).unwrap();
        let folders = [plain.display().to_string(), "/missing".into(), other, fork.clone()];
        let found = |key: &str| folder_with(&folders, &[key.to_owned()]);
        assert_eq!(found("gitlab.com/shop/shop-api"), Some(fork));
        // The same path on another server is another repository.
        assert_eq!(found("gitlab.example.com/shop/shop-api"), None);
        assert_eq!(folder_with(&folders, &[]), None);
    }
}
