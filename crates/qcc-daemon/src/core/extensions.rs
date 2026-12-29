use qcc_domain::{
    AgentCommand, AgentSkill, ChangeScope, ModelInfo, ProjectKey, ProviderId, ThreadId,
};
use qcc_plugin_host::{
    Contribution, KeyOf, NewComment, Outcome, PluginRequest, ProviderRequest, ThreadsAnswer,
    ThreadsCall, UiRequest,
};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    CommandContribution, CommandListResult, CommandRunParams, CommandRunResult, CommentAddParams,
    Empty, MessageContext, ProviderCommandsParams, ProviderCommandsResult, ProviderModelsParams,
    ProviderModelsResult, ProviderSkillsParams, ProviderSkillsResult, SendMode,
    ThreadChangesResult, ThreadDiffResult, ThreadSendParams, ThreadSetSkillParams,
    ThreadSpawnParams, UI_CHANGED, UiChangedNotification, UiContributionsResult,
    UiItemContribution, UiTreeResult, UiViewContribution,
};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::environments::Query;
use super::{
    Command, Core, PROVIDER_QUERY_TIMEOUT, QUERY_TIMEOUT, Responder, Watch, notify, owns_kind,
    thread_not_found,
};

impl Core {
    pub(super) fn provider_models(&mut self, p: ProviderModelsParams, responder: Responder) {
        let ProviderModelsParams { provider, refresh } = p;
        if !refresh && let Some(models) = self.models.get(&provider) {
            return responder.reply(Ok(ProviderModelsResult { models: models.clone() }));
        }
        let pick = |outcome| match outcome {
            Outcome::Models(models) => Ok(models),
            other => Err(other),
        };
        let key = provider.clone();
        let done =
            move |result, responder| Command::ModelsListed { provider: key, result, responder };
        self.list_from_provider(
            provider,
            ProviderRequest::ListModels,
            "models",
            pick,
            done,
            responder,
        );
    }

    pub(super) fn provider_skills(&mut self, p: ProviderSkillsParams, responder: Responder) {
        let ProviderSkillsParams { provider, refresh, thread } = p;
        let cwd = match self.cwd_of(thread) {
            Ok(cwd) => cwd,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let key = (provider.clone(), cwd.clone());
        if !refresh && let Some(skills) = self.agent_skills.get(&key) {
            return responder.reply(Ok(ProviderSkillsResult { skills: skills.clone() }));
        }
        // The provider puts them in the order the user would look for them; that order is kept.
        let pick = |outcome| match outcome {
            Outcome::Skills(skills) => Ok(skills),
            other => Err(other),
        };
        let done = move |result, responder| Command::SkillsListed { key, result, responder };
        self.list_from_provider(
            provider,
            ProviderRequest::ListSkills { cwd },
            "skills",
            pick,
            done,
            responder,
        );
    }

    pub(super) fn provider_commands(&mut self, p: ProviderCommandsParams, responder: Responder) {
        let ProviderCommandsParams { provider, refresh, thread } = p;
        if let Some(commands) = thread.as_ref().and_then(|id| self.session_commands(id, &provider))
        {
            return responder.reply(Ok(ProviderCommandsResult { commands }));
        }
        let cwd = match self.cwd_of(thread) {
            Ok(cwd) => cwd,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let can = match self.provider_of(&provider) {
            Ok((_, info)) => info.capabilities.list_commands,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        if !can {
            return responder.reply(Ok(ProviderCommandsResult { commands: Vec::new() }));
        }
        let key = (provider.clone(), cwd.clone());
        if !refresh && let Some(commands) = self.agent_commands.get(&key) {
            return responder.reply(Ok(ProviderCommandsResult { commands: commands.clone() }));
        }
        let pick = |outcome| match outcome {
            Outcome::Commands(mut commands) => {
                commands.sort_by(|a: &AgentCommand, b| a.name.cmp(&b.name));
                Ok(commands)
            }
            other => Err(other),
        };
        let done = move |result, responder| Command::CommandsListed { key, result, responder };
        self.list_from_provider(
            provider,
            ProviderRequest::ListCommands { cwd },
            "commands",
            pick,
            done,
            responder,
        );
    }

    /// What the thread's live session said it offers, if it is the provider's and said.
    fn session_commands(&self, id: &ThreadId, provider: &ProviderId) -> Option<Vec<AgentCommand>> {
        let engine = self.supervisor.engine_ref(id)?;
        if &engine.thread().provider != provider {
            return None;
        }
        let mut commands = engine.session_commands()?.to_vec();
        commands.sort_by(|a, b| a.name.cmp(&b.name));
        Some(commands)
    }

    fn cwd_of(&self, thread: Option<ThreadId>) -> Result<Option<String>, RpcError> {
        match thread {
            Some(id) => match self.supervisor.thread(&id) {
                Some(thread) => Ok(Some(thread.cwd.clone())),
                None => Err(thread_not_found(&id)),
            },
            None => Ok(None),
        }
    }

    pub(super) fn commands_listed(
        &mut self,
        key: (ProviderId, Option<String>),
        result: Result<Vec<AgentCommand>, String>,
        responder: Responder,
    ) {
        let reply = listed(&mut self.agent_commands, key, result);
        responder.reply(reply.map(|commands| ProviderCommandsResult { commands }));
    }

    /// Ask a provider for a list in the background; `done` brings the answer back
    /// to the core, which caches it and replies.
    fn list_from_provider<T: Send + 'static>(
        &self,
        provider: ProviderId,
        request: ProviderRequest,
        what: &'static str,
        pick: fn(Outcome) -> Result<Vec<T>, Outcome>,
        done: impl FnOnce(Result<Vec<T>, String>, Responder) -> Command + Send + 'static,
        responder: Responder,
    ) {
        let plugin = match self.provider_of(&provider) {
            Ok((plugin, _)) => plugin.clone(),
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let request = PluginRequest::Provider { provider: provider.clone(), request };
            let result =
                match tokio::time::timeout(PROVIDER_QUERY_TIMEOUT, plugin.call(request)).await {
                    Ok(Ok(outcome)) => pick(outcome)
                        .map_err(|other| format!("the provider answered with {other:?}")),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(_) => Err(format!(
                        "the provider did not list its {what} within {} s",
                        PROVIDER_QUERY_TIMEOUT.as_secs()
                    )),
                };
            let _ = commands.send(done(result, responder));
        });
    }

    pub(super) fn skills_listed(
        &mut self,
        key: (ProviderId, Option<String>),
        result: Result<Vec<AgentSkill>, String>,
        responder: Responder,
    ) {
        let home = std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
        let result = result.map(|skills| {
            skills
                .into_iter()
                .map(|skill| AgentSkill {
                    path: skill.path.as_deref().and_then(|path| {
                        absolute_skill_path(path, home.as_deref(), key.1.as_deref())
                    }),
                    ..skill
                })
                .collect()
        });
        let reply = listed(&mut self.agent_skills, key, result);
        responder.reply(reply.map(|skills| ProviderSkillsResult { skills }));
    }

    pub(super) fn models_listed(
        &mut self,
        provider: ProviderId,
        result: Result<Vec<ModelInfo>, String>,
        responder: Responder,
    ) {
        let reply = listed(&mut self.models, provider, result);
        responder.reply(reply.map(|models| ProviderModelsResult { models }));
    }

    pub(super) fn threads_call(
        &mut self,
        plugin: &str,
        call: ThreadsCall,
    ) -> Result<ThreadsAnswer, String> {
        let summary = |core: &mut Self, id: &ThreadId| {
            core.summary(id)
                .map(|summary| ThreadsAnswer::Thread(Box::new(summary)))
                .ok_or_else(|| format!("thread {id} does not exist"))
        };
        match call {
            ThreadsCall::Spawn(spawn) => {
                tracing::info!(plugin, provider = %spawn.provider, "a plugin spawns a thread");
                let cwd = match spawn.cwd {
                    Some(cwd) => cwd,
                    // A directory of the plugin's own, apart from its key-value store.
                    None => {
                        let dir = self.config.plugin_data_dir(plugin).join("threads");
                        std::fs::create_dir_all(&dir)
                            .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
                        dir.display().to_string()
                    }
                };
                let result = self
                    .thread_spawn(ThreadSpawnParams {
                        provider: spawn.provider,
                        cwd,
                        environment: spawn.environment,
                        base: spawn.base,
                        environment_dir: None,
                        branch: None,
                        reuse_branch: false,
                        prompt: spawn.prompt,
                        attachments: Vec::new(),
                        model: spawn.model,
                        effort: spawn.effort,
                        parent: spawn.parent,
                        project: None,
                        permission_mode: spawn.permission_mode,
                        skills_enabled: spawn.skills_enabled,
                        skills_disabled: spawn.skills_disabled,
                        started_by: None,
                        hidden: spawn.hidden,
                        // The plugin follows its threads itself (`threads.watch`).
                        report_to_parent: Some(false),
                    })
                    .map_err(|error| error.message)?;
                summary(self, &result.thread.id)
            }
            ThreadsCall::Send { thread, text } => self
                .thread_send(ThreadSendParams {
                    thread_id: thread,
                    text,
                    delivery: SendMode::Queue,
                    context: Vec::new(),
                    attachments: Vec::new(),
                    from: None,
                })
                .map(|_| ThreadsAnswer::Done)
                .map_err(|error| error.message),
            ThreadsCall::Get(thread) => summary(self, &thread),
            ThreadsCall::Transcript(thread) => {
                if self.supervisor.thread(&thread).is_none() {
                    return Err(format!("thread {thread} does not exist"));
                }
                self.store
                    .transcript(&thread, false)
                    .map(ThreadsAnswer::Transcript)
                    .map_err(|error| error.to_string())
            }
            ThreadsCall::Watch(thread) => {
                if self.supervisor.thread(&thread).is_none() {
                    return Err(format!("thread {thread} does not exist"));
                }
                self.watches.push(Watch { plugin: plugin.to_owned(), thread });
                Ok(ThreadsAnswer::Done)
            }
            ThreadsCall::Diff { thread, request } => {
                self.plugin_diff(plugin, thread, request).map(|()| ThreadsAnswer::Done)
            }
            ThreadsCall::Changes { thread, request } => {
                self.plugin_changes(plugin, thread, request).map(|()| ThreadsAnswer::Done)
            }
            ThreadsCall::SetSkill { thread, skill, enabled } => {
                // Only a skill of its own: a plugin does not switch other plugins' skills.
                if !self.skills.iter().any(|s| s.reference.name == skill && s.plugin == plugin) {
                    return Err(format!("plugin {plugin} offers no skill {skill:?}"));
                }
                self.thread_set_skill(ThreadSetSkillParams { thread_id: thread, skill, enabled })
                    .map(|_| ThreadsAnswer::Done)
                    .map_err(|error| error.message)
            }
            ThreadsCall::Models { provider, refresh, request } => {
                self.plugin_models(plugin, provider, refresh, request).map(|()| ThreadsAnswer::Done)
            }
            ThreadsCall::RefreshView { view, thread } => {
                self.view_changed(plugin, view, thread).map(|()| ThreadsAnswer::Done)
            }
            ThreadsCall::Providers => Ok(ThreadsAnswer::Providers(
                self.host.providers().map(|(_, info)| info.clone()).collect(),
            )),
            ThreadsCall::AddComment(comment) => {
                let NewComment { thread, path, line, side, quote, text, author } = comment;
                self.add_comment(
                    CommentAddParams { thread_id: thread, path, line, side, quote, text },
                    Some(author),
                )
                .map(|comment| ThreadsAnswer::Comment(Box::new(comment)))
                .map_err(|error| error.message)
            }
            ThreadsCall::ListComments { thread, include_resolved } => self
                .comments_of(&thread, include_resolved)
                .map(ThreadsAnswer::Comments)
                .map_err(|error| error.message),
            ThreadsCall::ResolveComments { ids, resolution, reopen } => self
                .plugin_resolve_comments(plugin, ids, resolution, reopen)
                .map(|()| ThreadsAnswer::Done)
                .map_err(|error| error.message),
            ThreadsCall::SendComments { thread, ids, text } => self
                .thread_send(ThreadSendParams {
                    thread_id: thread,
                    text,
                    delivery: SendMode::Queue,
                    context: vec![MessageContext::Comments { comment_ids: ids }],
                    attachments: Vec::new(),
                    from: None,
                })
                .map(|_| ThreadsAnswer::Done)
                .map_err(|error| error.message),
            ThreadsCall::ReadFile { root, path } => {
                self.plugin_read_file(plugin, &root, &path).map(ThreadsAnswer::File)
            }
            ThreadsCall::ListFiles { root, dir } => {
                self.plugin_list_files(plugin, &root, &dir).map(ThreadsAnswer::Names)
            }
            ThreadsCall::FileHead { root, path, max_bytes } => {
                self.plugin_file_head(plugin, &root, &path, max_bytes).map(ThreadsAnswer::File)
            }
            ThreadsCall::ListEntries { root, dir } => {
                self.plugin_list_entries(plugin, &root, &dir).map(ThreadsAnswer::Entries)
            }
            ThreadsCall::ObjectKeys { root, path, table } => self
                .plugin_object_keys(plugin, &root, &path, table.as_deref())
                .map(ThreadsAnswer::Keys),
            ThreadsCall::WriteFile { path, content } => self
                .plugin_write_file(plugin, &path, &content)
                .map(|path| ThreadsAnswer::File(Some(path))),
            ThreadsCall::NativeMemoryProviders => Ok(ThreadsAnswer::Providers(
                self.host
                    .providers()
                    .filter(|(_, info)| info.capabilities.read_native_memory)
                    .map(|(_, info)| info.clone())
                    .collect(),
            )),
            ThreadsCall::ReadNativeMemory { provider, request } => self
                .plugin_read_native_memory(plugin, provider, request)
                .map(|()| ThreadsAnswer::Done),
            ThreadsCall::Secret { name, thread } => {
                self.plugin_secret(plugin, &name, thread.as_ref()).map(ThreadsAnswer::Secret)
            }
            ThreadsCall::ProjectKey(of) => self.project_key(&of).map(ThreadsAnswer::ProjectKey),
        }
    }

    /// What a folder, or the folder a thread works in, belongs to.
    pub(super) fn project_key(&self, of: &KeyOf) -> Result<ProjectKey, String> {
        let dir = match of {
            KeyOf::Dir(dir) if Path::new(dir).is_absolute() => PathBuf::from(dir),
            KeyOf::Dir(dir) => return Err(format!("{dir:?} is not an absolute path")),
            KeyOf::Thread(thread) => match self.supervisor.thread(thread) {
                Some(thread) => PathBuf::from(&thread.cwd),
                None => return Err(format!("thread {thread} does not exist")),
            },
        };
        let folders = self.projects.iter().flat_map(|project| &project.folders);
        crate::project_key::of_dir(&dir, folders.map(String::as_str))
    }

    /// Ask the environment for a thread's diff on behalf of a plugin, and post the
    /// answer to it when it comes: the core never waits on a plugin.
    fn plugin_diff(&mut self, plugin: &str, thread: ThreadId, request: u64) -> Result<(), String> {
        let asker = self.host.plugin(plugin).cloned().ok_or("the plugin is not loaded")?;
        let (responder, answer) = Responder::internal();
        self.environment_query(&thread, ChangeScope::All, Query::PATCH, responder);
        tokio::spawn(async move {
            let answer = match answer.await {
                Ok(Ok(value)) => serde_json::from_value::<ThreadDiffResult>(value)
                    .map(|result| (result.diff, result.truncated))
                    .map_err(|error| error.to_string()),
                Ok(Err(error)) => Err(error.message),
                Err(_) => Err("the daemon dropped the request".to_owned()),
            };
            let _ = asker.post(PluginRequest::ThreadDiff { request, thread, answer });
        });
        Ok(())
    }

    fn plugin_changes(
        &mut self,
        plugin: &str,
        thread: ThreadId,
        request: u64,
    ) -> Result<(), String> {
        let asker = self.host.plugin(plugin).cloned().ok_or("the plugin is not loaded")?;
        let (responder, answer) = Responder::internal();
        let files = Query::Files { renames: false };
        self.environment_query(&thread, ChangeScope::All, files, responder);
        tokio::spawn(async move {
            let answer = match answer.await {
                Ok(Ok(value)) => serde_json::from_value::<ThreadChangesResult>(value)
                    .map(|result| result.changes)
                    .map_err(|error| error.to_string()),
                Ok(Err(error)) => Err(error.message),
                Err(_) => Err("the daemon dropped the request".to_owned()),
            };
            let _ = asker.post(PluginRequest::ThreadChanges { request, thread, answer });
        });
        Ok(())
    }

    fn plugin_models(
        &mut self,
        plugin: &str,
        provider: ProviderId,
        refresh: bool,
        request: u64,
    ) -> Result<(), String> {
        let asker = self.host.plugin(plugin).cloned().ok_or("the plugin is not loaded")?;
        let (responder, answer) = Responder::internal();
        self.provider_models(
            ProviderModelsParams { provider: provider.clone(), refresh },
            responder,
        );
        tokio::spawn(async move {
            let answer = match answer.await {
                Ok(Ok(value)) => serde_json::from_value::<ProviderModelsResult>(value)
                    .map(|result| result.models)
                    .map_err(|error| error.to_string()),
                Ok(Err(error)) => Err(error.message),
                Err(_) => Err("the daemon dropped the request".to_owned()),
            };
            let _ = asker.post(PluginRequest::ProviderModels { request, provider, answer });
        });
        Ok(())
    }

    /// Ask a provider to read its agent's memory for `plugin`, and hand the plugin
    /// what it read.
    fn plugin_read_native_memory(
        &mut self,
        plugin: &str,
        provider: ProviderId,
        request: u64,
    ) -> Result<(), String> {
        let asker = self.host.plugin(plugin).cloned().ok_or("the plugin is not loaded")?;
        let reader = match self.host.provider(&provider) {
            Some((handle, info)) if info.capabilities.read_native_memory => handle.clone(),
            Some(_) => return Err(format!("provider {provider} does not read its agent's memory")),
            None => return Err(format!("no provider {provider}")),
        };
        tokio::spawn(async move {
            let call = PluginRequest::Provider {
                provider: provider.clone(),
                request: ProviderRequest::ReadNativeMemory,
            };
            let answer = match tokio::time::timeout(PROVIDER_QUERY_TIMEOUT, reader.call(call)).await
            {
                Ok(Ok(Outcome::NativeMemory(read))) => Ok(read),
                Ok(Ok(other)) => Err(format!("the provider answered with {other:?}")),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Err(format!(
                    "the provider did not read its agent's memory within {} s",
                    PROVIDER_QUERY_TIMEOUT.as_secs()
                )),
            };
            let _ = asker.post(PluginRequest::NativeMemoryRead { request, provider, answer });
        });
        Ok(())
    }

    /// A plugin's view shows something else now: tell the clients to ask again.
    fn view_changed(
        &mut self,
        plugin: &str,
        view: String,
        thread: Option<ThreadId>,
    ) -> Result<(), String> {
        let own = self.host.plugin(plugin).is_some_and(|handle| {
            handle
                .contributions()
                .iter()
                .any(|c| matches!(c, Contribution::UiView(info) if info.id == view))
        });
        if !own {
            return Err(format!("plugin {plugin} has no view {view:?}"));
        }
        self.watchers.retain(|watcher| {
            let params = UiChangedNotification {
                subscription: watcher.subscription,
                plugin: plugin.to_owned(),
                view: view.clone(),
                thread_id: thread.clone(),
            };
            notify(&watcher.out, UI_CHANGED, params)
        });
        Ok(())
    }

    /// Tell the plugins that asked for it that turns ended. Called once the queues
    /// are drained, so a thread a waiting message keeps busy is seen as working.
    pub(super) fn announce_turn_ends(&mut self) {
        let ended = std::mem::take(&mut self.turn_ends);
        if ended.is_empty() {
            return;
        }
        let listeners: Vec<_> = self
            .host
            .plugins()
            .iter()
            .filter(|plugin| plugin.permissions().turn_events)
            .cloned()
            .collect();
        if listeners.is_empty() {
            return;
        }
        for (thread, status) in ended {
            let Some(summary) = self.summary(&thread) else { continue };
            for plugin in &listeners {
                let request =
                    PluginRequest::TurnEnded { summary: Box::new(summary.clone()), status };
                if plugin.post(request).is_err() {
                    tracing::warn!(plugin = plugin.id(), "a plugin that hears of turns is gone");
                }
            }
        }
    }

    pub(super) fn command_list(&self) -> CommandListResult {
        let mut commands = Vec::new();
        for plugin in self.host.plugins() {
            for contribution in plugin.contributions() {
                if let Contribution::Command(command) = contribution {
                    commands.push(CommandContribution {
                        plugin: plugin.id().to_owned(),
                        command: command.clone(),
                    });
                }
            }
        }
        CommandListResult { commands }
    }

    pub(super) fn command_run(&mut self, p: CommandRunParams, responder: Responder) {
        let CommandRunParams { plugin: plugin_id, command, thread_id, args, cwd } = p;
        let invalid = |message: String| RpcError::new(codes::INVALID_PARAMS, message);
        let Some(plugin) = self.host.plugin(&plugin_id).cloned() else {
            return responder.reply::<Empty>(Err(RpcError::new(
                codes::PLUGIN_ERROR,
                format!("no plugin {plugin_id:?} is loaded"),
            )));
        };
        let info = plugin.contributions().iter().find_map(|contribution| match contribution {
            Contribution::Command(info) if info.id == command => Some(info.clone()),
            _ => None,
        });
        let Some(info) = info else {
            return responder.reply::<Empty>(Err(RpcError::new(
                codes::PLUGIN_ERROR,
                format!("plugin {plugin_id:?} has no command {command:?}"),
            )));
        };
        let caller = thread_id.clone().filter(|id| self.supervisor.thread(id).is_some());
        let thread = match (info.thread, thread_id) {
            (true, None) => {
                return responder
                    .reply::<Empty>(Err(invalid(format!("{command} acts on a thread; name one"))));
            }
            (true, Some(id)) if self.supervisor.thread(&id).is_none() => {
                return responder.reply::<Empty>(Err(thread_not_found(&id)));
            }
            (true, thread) => thread,
            (false, _) => None,
        };
        if let Some(unknown) =
            args.keys().find(|name| !info.params.iter().any(|p| &p.name == *name))
        {
            return responder
                .reply::<Empty>(Err(invalid(format!("{command} takes no parameter {unknown:?}"))));
        }
        if let Some(missing) = info
            .params
            .iter()
            .find(|p| p.required && args.get(&p.name).is_none_or(|value| value.trim().is_empty()))
        {
            return responder.reply::<Empty>(Err(invalid(format!(
                "{command} needs {:?} ({})",
                missing.name, missing.label
            ))));
        }
        let args = args.into_iter().collect();
        let request = PluginRequest::Command { command, thread, args, caller, cwd };
        tokio::spawn(async move {
            let answer = tokio::time::timeout(QUERY_TIMEOUT, plugin.call(request)).await;
            let error = |message: String| RpcError::new(codes::PLUGIN_ERROR, message);
            let result = match answer {
                Ok(Ok(Outcome::CommandResult { message, thread, data })) => {
                    let data = match data.map(|data| serde_json::from_str::<Value>(&data)) {
                        Some(Ok(value)) => Some(value),
                        Some(Err(invalid)) => {
                            return responder.reply::<Empty>(Err(error(format!(
                                "the plugin answered with invalid JSON: {invalid}"
                            ))));
                        }
                        None => None,
                    };
                    Ok(CommandRunResult { message, thread_id: thread, data })
                }
                Ok(Ok(other)) => Err(error(format!("the plugin answered with {other:?}"))),
                Ok(Err(failure)) => Err(error(failure.to_string())),
                Err(_) => Err(error("the plugin did not answer in time".into())),
            };
            responder.reply(result);
        });
    }

    pub(super) fn ui_contributions(&self) -> UiContributionsResult {
        let mut result = UiContributionsResult { views: Vec::new(), items: Vec::new() };
        for plugin in self.host.plugins() {
            let providers: Vec<ProviderId> = plugin
                .contributions()
                .iter()
                .filter_map(|contribution| match contribution {
                    Contribution::Provider(provider) => Some(provider.id.clone()),
                    _ => None,
                })
                .collect();
            for contribution in plugin.contributions() {
                match contribution {
                    Contribution::UiView(view) => result.views.push(UiViewContribution {
                        plugin: plugin.id().to_owned(),
                        view: view.clone(),
                        providers: providers.clone(),
                    }),
                    // A plugin draws only its own kinds: it cannot take over the
                    // items of another plugin.
                    Contribution::UiItem(kind) if owns_kind(plugin.id(), kind) => {
                        result.items.push(UiItemContribution {
                            plugin: plugin.id().to_owned(),
                            kind: kind.clone(),
                        });
                    }
                    _ => {}
                }
            }
        }
        result
    }

    pub(super) fn ui_call(
        &mut self,
        plugin_id: &str,
        view: Option<&str>,
        kind: Option<&str>,
        request: UiRequest,
        responder: Responder,
    ) {
        let plugin_error = |message: String| RpcError::new(codes::PLUGIN_ERROR, message);
        let Some(plugin) = self.host.plugin(plugin_id) else {
            return responder
                .reply::<Empty>(Err(plugin_error(format!("no plugin {plugin_id:?} is loaded"))));
        };
        let contributed = plugin.contributions().iter().any(|contribution| match contribution {
            Contribution::UiView(info) => view == Some(info.id.as_str()),
            Contribution::UiItem(own) => kind == Some(own.as_str()) && owns_kind(plugin_id, own),
            _ => false,
        });
        if !contributed {
            let what = view.or(kind).unwrap_or_default();
            return responder.reply::<Empty>(Err(plugin_error(format!(
                "plugin {plugin_id:?} does not contribute {what:?}"
            ))));
        }
        let plugin = plugin.clone();
        tokio::spawn(async move {
            let answer =
                tokio::time::timeout(QUERY_TIMEOUT, plugin.call(PluginRequest::Ui(request))).await;
            let result = match answer {
                Ok(Ok(Outcome::UiTree(tree))) => {
                    serde_json::from_str::<Value>(&tree).map(|tree| UiTreeResult { tree }).map_err(
                        |error| plugin_error(format!("the plugin drew invalid JSON: {error}")),
                    )
                }
                Ok(Ok(other)) => Err(plugin_error(format!("the plugin answered with {other:?}"))),
                Ok(Err(error)) => Err(plugin_error(error.to_string())),
                Err(_) => Err(plugin_error("the plugin did not answer in time".into())),
            };
            responder.reply(result);
        });
    }
}

/// A provider reports a skill's path absolute, from the home (`~/…`) or from the
/// working directory it was asked about; the app gets it absolute, or not at all
/// when there is nothing to resolve it against. Asked about no directory, a provider
/// runs its agent in the daemon's own, so that is what such a path starts from.
fn absolute_skill_path(path: &str, home: Option<&Path>, cwd: Option<&str>) -> Option<String> {
    let resolved = if let Some(rest) = path.strip_prefix("~/") {
        home?.join(rest)
    } else if Path::new(path).is_absolute() {
        PathBuf::from(path)
    } else {
        let folder = match cwd {
            Some(cwd) => PathBuf::from(cwd),
            None => std::env::current_dir().ok()?,
        };
        project_file(&folder, Path::new(path))
    };
    Some(resolved.display().to_string())
}

/// Agents also take a project's skills from the folders above the one they run in,
/// up to the root of its repository: the nearest of those that has the file.
fn project_file(folder: &Path, relative: &Path) -> PathBuf {
    let root = folder.ancestors().find(|dir| dir.join(".git").exists()).unwrap_or(folder);
    folder
        .ancestors()
        .take_while(|dir| dir.starts_with(root))
        .map(|dir| dir.join(relative))
        .find(|file| file.is_file())
        .unwrap_or_else(|| folder.join(relative))
}

fn listed<K: std::hash::Hash + Eq, T: Clone>(
    cache: &mut std::collections::HashMap<K, Vec<T>>,
    key: K,
    result: Result<Vec<T>, String>,
) -> Result<Vec<T>, RpcError> {
    let items = result.map_err(|message| RpcError::new(codes::PLUGIN_ERROR, message))?;
    cache.insert(key, items.clone());
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reported_skill_path_becomes_absolute() {
        let home = Path::new("/home/u");
        let resolve = |path, cwd| absolute_skill_path(path, Some(home), cwd);
        assert_eq!(
            resolve("~/.claude/skills/a/SKILL.md", None).unwrap(),
            "/home/u/.claude/skills/a/SKILL.md"
        );
        assert_eq!(resolve("/opt/s/SKILL.md", None).unwrap(), "/opt/s/SKILL.md");
        assert_eq!(
            resolve(".claude/skills/a/SKILL.md", Some("/w")).unwrap(),
            "/w/.claude/skills/a/SKILL.md"
        );
        let daemons = std::env::current_dir().unwrap().join(".claude/skills/a/SKILL.md");
        assert_eq!(
            resolve(".claude/skills/a/SKILL.md", None).unwrap(),
            daemons.display().to_string()
        );
        assert_eq!(absolute_skill_path("~/a/SKILL.md", None, None), None);
    }

    #[test]
    fn a_projects_skill_is_looked_for_up_to_the_root_of_its_repository() {
        let dir = tempfile::tempdir().unwrap();
        let skill = Path::new(".claude/skills/a/SKILL.md");
        let put = |folder: &Path| {
            std::fs::create_dir_all(folder.join(skill).parent().unwrap()).unwrap();
            std::fs::write(folder.join(skill), "a").unwrap();
        };
        let repo = dir.path().join("repo");
        let deep = repo.join("web/src");
        std::fs::create_dir_all(&deep).unwrap();
        // A skill above the repository is not the project's.
        put(dir.path());
        std::fs::write(repo.join(".git"), "gitdir: elsewhere").unwrap();
        assert_eq!(project_file(&deep, skill), deep.join(skill));

        put(&repo);
        assert_eq!(project_file(&deep, skill), repo.join(skill));
        put(&repo.join("web"));
        assert_eq!(project_file(&deep, skill), repo.join("web").join(skill));

        // Outside any repository only the folder itself is looked in.
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(project_file(&plain, skill), plain.join(skill));
    }
}
