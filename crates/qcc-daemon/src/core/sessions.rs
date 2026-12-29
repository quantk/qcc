use std::time::Duration;

use qcc_domain::{
    Delta, EnvironmentState, EventPayload, McpServer, NativeMemory, PermissionMode,
    ProviderCapabilities, ProviderId, Role, ThreadId, UserInput,
};
use qcc_plugin_host::{
    KeyOf, Outcome, PluginError, PluginHandle, PluginRequest, ProviderRequest, SessionOpening,
    SessionStart,
};
use qcc_protocol::methods::Empty;
use qcc_protocol::paths;
use qcc_store::StoreError;

use super::{Action, Command, Core, Responder, now_ms};
use crate::handover;

/// How long a session's start waits for a plugin to say what it adds.
const SESSION_CONTEXT_TIMEOUT: Duration = Duration::from_secs(3);

/// What plugins add to a session that starts, and whether one of them keeps the
/// agents' memory in their place.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Additions {
    pub context: Vec<String>,
    pub replaces_memory: bool,
}

/// Ask every plugin allowed to add to a session's start, all at once. A plugin
/// that fails or is slow adds nothing; a replacement of the agents' memory counts
/// only from one allowed to make it.
async fn session_additions(plugins: Vec<PluginHandle>, opening: SessionOpening) -> Additions {
    let asked: Vec<_> = plugins
        .into_iter()
        .map(|plugin| {
            let request = PluginRequest::SessionOpening(Box::new(opening.clone()));
            tokio::spawn(async move {
                let answer =
                    tokio::time::timeout(SESSION_CONTEXT_TIMEOUT, plugin.call(request)).await;
                (plugin, answer)
            })
        })
        .collect();
    let mut additions = Additions::default();
    for task in asked {
        let Ok((plugin, answer)) = task.await else { continue };
        match answer {
            Ok(Ok(Outcome::SessionContext { text, replaces_memory })) => {
                additions.context.extend(text.filter(|text| !text.trim().is_empty()));
                if replaces_memory {
                    if plugin.permissions().native_memory {
                        additions.replaces_memory = true;
                    } else {
                        tracing::warn!(
                            plugin = plugin.id(),
                            "a plugin without the native-memory permission asked to replace agents' memory"
                        );
                    }
                }
            }
            Ok(Ok(other)) => {
                tracing::warn!(
                    plugin = plugin.id(),
                    ?other,
                    "a plugin answered a session's opening with something else"
                );
            }
            Ok(Err(error)) => {
                tracing::warn!(plugin = plugin.id(), %error, "a plugin added nothing to a session's start");
            }
            Err(_) => {
                tracing::warn!(
                    plugin = plugin.id(),
                    "a plugin did not say in time what to add to a session's start"
                );
            }
        }
    }
    additions
}

impl Core {
    fn session_env(&self, id: &ThreadId) -> Vec<(String, String)> {
        // The user's variables for this agent first: those qcc sets come later and win.
        let mut env: Vec<(String, String)> = self
            .supervisor
            .thread(id)
            .and_then(|thread| self.settings.providers.get(&thread.provider))
            .map(|defaults| defaults.env.clone().into_iter().collect())
            .unwrap_or_default();
        env.extend([
            (paths::THREAD_ID_ENV.into(), id.to_string()),
            (paths::SOCKET_ENV.into(), self.config.socket.display().to_string()),
        ]);
        if let Some(dir) = &self.cli_dir {
            env.push((paths::CLI_BIN_ENV.into(), dir.join("qcc").display().to_string()));
            let path = match std::env::var("PATH") {
                Ok(path) if !path.is_empty() => format!("{}:{path}", dir.display()),
                _ => dir.display().to_string(),
            };
            env.push(("PATH".into(), path));
        }
        env
    }

    /// Ask the thread's provider to start a session, resuming the previous one when
    /// the provider can. The answer comes back as [`Command::SessionStartFinished`].
    pub(super) fn start_session(&mut self, id: &ThreadId, prompt: Option<UserInput>) {
        let Some(thread) = self.supervisor.thread(id).cloned() else {
            return;
        };
        // The agent must never run in the source directory of a thread that asked
        // for a directory of its own.
        if let Some(environment) = thread.environment.clone()
            && environment.state != EnvironmentState::Ready
        {
            self.prepare_environment(id, environment, prompt);
            return;
        }
        let Some((plugin, info)) = self.host.provider(&thread.provider) else {
            let message = format!("no plugin provides {:?}", thread.provider.as_str());
            self.session_failed(id, message);
            return;
        };
        let (plugin, capabilities) = (plugin.clone(), info.capabilities.clone());
        let permission_mode = match mode_for_start(thread.permission_mode, &capabilities) {
            Ok(mode) => mode,
            Err(message) => {
                self.session_failed(id, format!("{} {message}", thread.provider));
                return;
            }
        };
        if permission_mode != thread.permission_mode
            && let Ok(engine) = self.supervisor.engine(id)
        {
            let events = engine.set_permission_mode(permission_mode, now_ms());
            self.commit(events);
        }
        // What it writes is for every project: neither the memory of one nor what an agent
        // can do in qcc belongs in there.
        let bare = self.writes_prompt(&thread);
        let extra_dirs = self.extra_dirs(&thread);
        let mcp_servers = self.thread_mcp(id);
        let resume = thread.provider_session.filter(|_| capabilities.resume);
        let resumed = resume.is_some();
        // A fork's first session is made from the session it was forked from.
        let fork_at = thread.fork_at.filter(|_| resumed);
        // A fork is a session of its own, made from another: nothing is resumed.
        let resumed = resumed && fork_at.is_none();
        let prompt = match prompt {
            Some(UserInput { text, notes, attachments, origin }) if thread.handover => {
                match self.handover_prompt(id, text) {
                    Ok(text) => Some(UserInput { text, notes, attachments, origin }),
                    // An agent started without the conversation would not know it
                    // is missing. The message stays journaled for the next one.
                    Err(error) => {
                        tracing::error!(thread = %id, %error, "cannot read the conversation");
                        let message = format!(
                            "cannot read the conversation to hand over to the agent: {error}"
                        );
                        self.session_failed(id, message);
                        return;
                    }
                }
            }
            prompt => prompt,
        };
        let opening = SessionOpening {
            thread: id.clone(),
            provider: thread.provider.clone(),
            cwd: thread.cwd.clone(),
            project: self.project_key(&KeyOf::Thread(id.clone())).ok(),
            native_memory: capabilities.native_memory,
        };
        let openers: Vec<PluginHandle> = self
            .host
            .plugins()
            .iter()
            .filter(|plugin| plugin.permissions().session_context && !bare)
            .cloned()
            .collect();
        let skills = if bare {
            Vec::new()
        } else {
            self.session_skills(&thread.skills_enabled, &thread.skills_disabled)
        };
        let start = SessionStart {
            thread: id.clone(),
            cwd: thread.cwd,
            model: thread.model,
            effort: thread.effort,
            resume,
            fork_at,
            prompt,
            permission_mode,
            env: self.session_env(id),
            skills,
            extra_dirs,
            mcp_servers,
            native_memory: !(bare && capabilities.native_memory == NativeMemory::Switchable),
            context: Vec::new(),
        };
        let provider = thread.provider;
        let session = self.sessions.entry(id.clone()).or_default();
        session.starting = true;
        // The new session is told everything from the start.
        session.notes.clear();
        let (plugin, commands, thread) = (plugin, self.commands.clone(), id.clone());
        tokio::spawn(async move {
            let mut start = start;
            if !openers.is_empty() {
                let additions = session_additions(openers, opening).await;
                start.context = additions.context;
                start.native_memory = !(additions.replaces_memory
                    && capabilities.native_memory == NativeMemory::Switchable);
            }
            let request = PluginRequest::Provider {
                provider,
                request: ProviderRequest::Start(Box::new(start)),
            };
            let result = plugin.call(request).await;
            let _ = commands.send(Command::SessionStartFinished { thread, resumed, result });
        });
    }

    /// The thread's qcc MCP servers were `before` and may be other now: bring its
    /// session along. A provider that changes them in a running session is told at
    /// once; another one's session is released when no turn runs, and the next
    /// message resumes it with the change. A thread without a session gets the
    /// servers when one starts.
    pub(super) fn mcp_changed(&mut self, id: &ThreadId, before: &[McpServer]) {
        if self.thread_mcp(id) == before {
            return;
        }
        let Some(thread) = self.supervisor.thread(id) else { return };
        let live_update = self
            .host
            .provider(&thread.provider)
            .is_some_and(|(_, info)| info.capabilities.mcp_live);
        if live_update {
            self.push_mcp(id);
        } else if self.supervisor.engine_ref(id).is_some_and(|engine| engine.session_live())
            || self.in_transition(id)
        {
            self.sessions.entry(id.clone()).or_default().release_when_idle = true;
        }
    }

    /// Send the thread's qcc MCP servers to its running session, or remember to once
    /// the session can take them. Each update carries the whole set, so one at a
    /// time is enough for the last to win.
    fn push_mcp(&mut self, id: &ThreadId) {
        let live = self.supervisor.engine_ref(id).is_some_and(|engine| engine.session_live());
        let session = self.sessions.entry(id.clone()).or_default();
        if session.starting || session.stopping || session.mcp_updating {
            session.mcp_stale = true;
            return;
        }
        session.mcp_stale = false;
        // A session that starts later is given the servers at its start.
        if !live {
            return;
        }
        session.mcp_updating = true;
        let servers = self.thread_mcp(id);
        self.call_provider(id, Action::UpdateMcp, None, |thread| ProviderRequest::SetMcpServers {
            thread,
            servers,
        });
    }

    fn push_stale_mcp(&mut self, id: &ThreadId) {
        if self.sessions.get(id).is_some_and(|session| session.mcp_stale) {
            self.push_mcp(id);
        }
    }

    /// The folders of the thread's project other than the one it works in. A thread
    /// in a worktree works in a copy of its source folder, which is left out too.
    fn extra_dirs(&self, thread: &qcc_domain::Thread) -> Vec<String> {
        let Some(project) =
            self.projects.iter().find(|project| Some(&project.id) == thread.project.as_ref())
        else {
            return Vec::new();
        };
        // A question works in the directory of the review it is under.
        let review = thread.question.as_ref().and(thread.parent.as_ref());
        let made = review.and_then(|review| self.supervisor.thread(review)).unwrap_or(thread);
        let own: Vec<&str> = std::iter::once(thread.cwd.as_str())
            .chain(made.environment.as_ref().map(|env| env.source_dir.as_str()))
            .collect();
        project
            .folders
            .iter()
            .filter(|folder| {
                let folder = std::path::Path::new(folder);
                // Neither the folder it works in nor one inside it, nor one around it.
                !own.iter().any(|dir| {
                    let dir = std::path::Path::new(dir);
                    dir.starts_with(folder) || folder.starts_with(dir)
                })
            })
            .cloned()
            .collect()
    }

    fn handover_prompt(&self, id: &ThreadId, message: String) -> Result<String, StoreError> {
        let events = self.store.events(id, 0)?;
        // The agent that had the thread before the latest change.
        let mut providers = events.iter().filter_map(|event| match &event.payload {
            EventPayload::ThreadCreated { thread } => Some(thread.provider.clone()),
            EventPayload::AgentChanged { provider, .. } => Some(provider.clone()),
            _ => None,
        });
        let mut previous = None;
        let mut current = providers.next();
        for provider in providers {
            if Some(&provider) != current.as_ref() {
                previous = current.replace(provider);
            }
        }
        // Since the last session the thread either got another agent or moved into
        // a directory of its own; the newer of the two says why it starts afresh.
        let latest_session = events
            .iter()
            .rposition(|event| matches!(event.payload, EventPayload::SessionStarted { .. }))
            .unwrap_or(0);
        let moved = events[latest_session..]
            .iter()
            .rev()
            .find_map(|event| match &event.payload {
                EventPayload::EnvironmentAttached { .. } => Some(true),
                EventPayload::AgentChanged { .. } => Some(false),
                _ => None,
            })
            .unwrap_or(false);
        let reason = if moved {
            let cwd =
                self.supervisor.thread(id).map(|thread| thread.cwd.clone()).unwrap_or_default();
            handover::Reason::Moved { cwd }
        } else {
            handover::Reason::OtherAgent(previous.map_or_else(
                || "another agent".to_owned(),
                |provider| {
                    self.host
                        .provider(&provider)
                        .map_or(provider.to_string(), |(_, info)| info.name.clone())
                },
            ))
        };
        let mut history = self.store.transcript(id, false)?;
        // The message itself was journaled before the session was asked to start.
        if history.last().is_some_and(|last| last.role == Role::User && last.text == message) {
            history.pop();
        }
        Ok(handover::prompt(&reason, &history, &message))
    }

    pub(super) fn session_start_finished(
        &mut self,
        id: ThreadId,
        resumed: bool,
        result: Result<Outcome, PluginError>,
    ) {
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        if !session.starting {
            // A crash was reported while the start was in flight and already settled it.
            return;
        }
        let session = std::mem::take(session);
        // A change that came while the session started is not in it. `take` left
        // a default entry in place of the one taken.
        let next = self.sessions.get_mut(&id).expect("the entry stays in the map");
        next.release_when_idle = session.release_when_idle;
        next.notes = session.notes;
        next.mcp_stale = session.mcp_stale;
        match result {
            Ok(Outcome::SessionStarted { provider_session }) => {
                if let Ok(engine) = self.supervisor.engine(&id) {
                    let events = engine.session_started(provider_session, resumed, now_ms());
                    self.commit(events);
                }
                self.apply_deltas(&id, session.buffered);
                self.mcp_statuses(&id);
                self.push_stale_mcp(&id);
                if session.compact_after_start {
                    self.call_provider(&id, Action::Compact, None, |thread| {
                        ProviderRequest::Compact { thread }
                    });
                }
            }
            Ok(other) => {
                self.apply_deltas(&id, session.buffered);
                self.session_failed(&id, format!("provider answered start with {other:?}"));
            }
            Err(error) => {
                self.apply_deltas(&id, session.buffered);
                self.session_failed(&id, error.to_string());
            }
        }
    }

    /// Run a provider request for a thread off the core task. The answer comes back
    /// as [`Command::CallFinished`].
    pub(super) fn call_provider(
        &mut self,
        id: &ThreadId,
        action: Action,
        responder: Option<Responder>,
        request: impl FnOnce(ThreadId) -> ProviderRequest,
    ) {
        self.call_provider_of(id, None, action, responder, request);
    }

    /// Like [`Core::call_provider`], to `provider` instead of the thread's own.
    pub(super) fn call_provider_of(
        &mut self,
        id: &ThreadId,
        provider: Option<ProviderId>,
        action: Action,
        responder: Option<Responder>,
        request: impl FnOnce(ThreadId) -> ProviderRequest,
    ) {
        let provider =
            provider.or_else(|| self.supervisor.thread(id).map(|thread| thread.provider.clone()));
        let plugin = provider.as_ref().and_then(|p| self.host.provider(p)).map(|(p, _)| p.clone());
        let (Some(provider), Some(plugin)) = (provider, plugin) else {
            let _ = self.commands.send(Command::CallFinished {
                thread: id.clone(),
                action,
                result: Err(PluginError::Gone),
                responder,
            });
            return;
        };
        let request = PluginRequest::Provider { provider, request: request(id.clone()) };
        let (commands, thread) = (self.commands.clone(), id.clone());
        tokio::spawn(async move {
            let result = plugin.call(request).await;
            let _ = commands.send(Command::CallFinished { thread, action, result, responder });
        });
    }

    pub(super) fn call_finished(
        &mut self,
        id: ThreadId,
        action: Action,
        result: Result<Outcome, PluginError>,
        responder: Option<Responder>,
    ) {
        if let (Action::StopTask(task), Err(error)) = (&action, &result) {
            // The session, if it is gone, is settled by whoever took it down.
            return self.task_not_stopped(&id, task, &error.to_string());
        }
        match &result {
            Ok(_) => {}
            // The provider refused; it is still alive and the user should see why.
            Err(PluginError::Rejected(message)) => {
                if matches!(action, Action::Input | Action::Compact)
                    && let Ok(engine) = self.supervisor.engine(&id)
                {
                    // No turn will open for this message; do not wait for one.
                    engine.input_rejected();
                }
                self.apply_deltas(&id, vec![Delta::ProviderError { message: message.clone() }]);
            }
            // Reported separately through `PluginCrashed`, which settles every thread
            // of the plugin.
            Err(PluginError::Crashed(_)) => {}
            // A plugin turned off already ended its threads' sessions.
            Err(PluginError::Gone) => {
                let live = self.supervisor.engine(&id).is_ok_and(|engine| engine.session_live());
                let starting = self.sessions.get(&id).is_some_and(|session| session.starting);
                if live || starting {
                    self.session_failed(&id, "provider plugin is gone".into());
                }
            }
        }
        let now = now_ms();
        if matches!(action, Action::Interrupt | Action::Release | Action::Reset | Action::Rewind(_))
            && let Some(session) = self.sessions.get_mut(&id)
        {
            session.stopping = false;
        }
        match action {
            Action::Input
            | Action::Steer
            | Action::Resolve
            | Action::UpdateMcp
            | Action::StopTask(_)
            | Action::Compact
            | Action::Rewind(_) => {}
            Action::Interrupt => {
                // The backstop: a bridge that settled its own turn makes this a no-op.
                if let Ok(engine) = self.supervisor.engine(&id) {
                    let events = engine.force_settle(now);
                    self.commit(events);
                }
            }
            Action::Release | Action::Archive { .. } | Action::Reset => {
                if let Ok(engine) = self.supervisor.engine(&id) {
                    let mut events = engine.force_settle(now);
                    events.extend(engine.session_released(Some("released".into()), now));
                    self.commit(events);
                }
            }
        }
        if matches!(action, Action::UpdateMcp)
            && let Some(session) = self.sessions.get_mut(&id)
        {
            session.mcp_updating = false;
        }
        // A change that waited for this call: after an interrupt the session takes
        // it, after a release the next session starts with it anyway.
        self.push_stale_mcp(&id);
        if matches!(action, Action::Release)
            && let Some(environment) =
                self.sessions.get_mut(&id).and_then(|session| session.prepare_after_release.take())
        {
            self.prepare_environment(&id, environment, None);
        }
        if let Action::Archive { force } = action {
            if let Some(responder) = responder {
                self.leave_environment(id, force, responder);
            }
            return;
        }
        if let Action::Rewind(pending) = action {
            return self.rewind_released(*pending);
        }
        if let Action::Reset = action {
            let result = self.record_reset(&id);
            if let Some(responder) = responder {
                responder.reply(result);
            }
            return;
        }
        if let Some(responder) = responder {
            // Whatever the provider said, the thread is settled now, which is what
            // the caller asked for.
            responder.reply(Ok(Empty {}));
        }
    }

    pub(super) fn deltas(&mut self, plugin: &str, id: ThreadId, deltas: Vec<Delta>) {
        let Some(provider) = self.supervisor.thread(&id).map(|thread| thread.provider.clone())
        else {
            return;
        };
        let owner = self.host.provider(&provider).map(|(owner, _)| owner.id().to_owned());
        if owner.as_deref() != Some(plugin) {
            // A plugin may only speak for threads of its own providers.
            tracing::warn!(plugin, thread = %id, "dropped deltas for a thread the plugin does not own");
            return;
        }
        // Usage limits are the account's, not the thread's: they go to the provider
        // at once, whatever state the session is in.
        let (limits, deltas): (Vec<Delta>, Vec<Delta>) =
            deltas.into_iter().partition(|delta| matches!(delta, Delta::RateLimits { .. }));
        for delta in limits {
            if let Delta::RateLimits { limits } = delta {
                self.limits_reported(provider.clone(), limits);
            }
        }
        match self.sessions.get_mut(&id) {
            Some(session) if session.starting => session.buffered.extend(deltas),
            _ => self.apply_deltas(&id, deltas),
        }
    }

    pub(super) fn apply_deltas(&mut self, id: &ThreadId, deltas: Vec<Delta>) {
        if deltas.is_empty() {
            return;
        }
        let Ok(engine) = self.supervisor.engine(id) else {
            return;
        };
        // A new conversation forgets every server's status, qcc's own among them, and
        // an agent that drops a server qcc took away drops the status qcc put there.
        let reset = deltas
            .iter()
            .any(|delta| matches!(delta, Delta::SessionReset | Delta::McpRemoved { .. }));
        let events = engine.apply_deltas(deltas, now_ms());
        for violation in engine.take_violations() {
            tracing::warn!(thread = %id, %violation, "bridge broke the delta grammar");
        }
        self.commit(events);
        self.schedule_output(id);
        if reset {
            self.mcp_statuses(id);
        }
    }

    pub(super) fn session_failed(&mut self, id: &ThreadId, message: String) {
        self.sessions.remove(id);
        self.queued.remove(id);
        if let Ok(engine) = self.supervisor.engine(id) {
            let now = now_ms();
            let mut events = engine.session_failed(message, now);
            // Retrying the queue against a provider that just failed would loop.
            events.extend(engine.drop_queued(now));
            self.commit(events);
        }
    }

    pub(super) fn plugin_crashed(&mut self, plugin: &str, reason: &str) {
        let affected: Vec<ThreadId> = self
            .supervisor
            .threads()
            .filter(|thread| {
                self.host.provider(&thread.provider).is_some_and(|(owner, _)| owner.id() == plugin)
            })
            .map(|thread| thread.id.clone())
            .collect();
        for id in affected {
            let starting = self.sessions.get(&id).is_some_and(|session| session.starting);
            let live = self.supervisor.engine(&id).is_ok_and(|engine| engine.session_live());
            if starting || live {
                self.session_failed(&id, format!("plugin {plugin} crashed: {reason}"));
            }
        }
    }
}

/// The mode a session starts in. A thread may keep a mode its provider no longer
/// enforces (the provider dropped it since the mode was chosen): it is carried over
/// as `thread.set_agent` carries a mode to another agent, to the nearest stricter
/// one. A mode with nothing stricter is an error rather than a looser mode the user
/// never chose.
fn mode_for_start(
    mode: Option<PermissionMode>,
    capabilities: &ProviderCapabilities,
) -> Result<Option<PermissionMode>, String> {
    let supported = &capabilities.permission_modes;
    match mode {
        Some(mode) if !supported.contains(&mode) => mode.fit(supported).map(Some).ok_or_else(|| {
            format!(
                "cannot enforce permission mode {:?} any more; choose another one for the thread",
                mode.as_str()
            )
        }),
        mode => Ok(mode),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_the_provider_dropped_is_tightened_or_refused() {
        let capabilities = ProviderCapabilities {
            permission_modes: vec![PermissionMode::Ask, PermissionMode::Full],
            ..ProviderCapabilities::default()
        };
        let start = |mode| mode_for_start(mode, &capabilities);
        assert_eq!(start(None), Ok(None));
        assert_eq!(start(Some(PermissionMode::Full)), Ok(Some(PermissionMode::Full)));
        assert_eq!(start(Some(PermissionMode::AcceptEdits)), Ok(Some(PermissionMode::Ask)));
        assert_eq!(start(Some(PermissionMode::Auto)), Ok(Some(PermissionMode::Ask)));
        let refused = start(Some(PermissionMode::ReadOnly)).unwrap_err();
        assert!(refused.contains("\"read-only\""), "{refused}");
    }
}
