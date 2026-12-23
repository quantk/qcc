//! Secrets: the store's index, the values the core redacts from timelines, and
//! the user's answers to `qcc secret ask`.
//!
//! Values cross this module in three places only: `secret.set` and `secret.answer`
//! bring one to the store, `secret.reveal` takes the named ones to the caller.
//! None is logged, journaled or put in an error message.

use std::collections::HashMap;
use std::time::Duration;

use qcc_domain::{
    InteractionId, InteractionRequest, InteractionResolution, ProjectId, Redactor, SECRET_DECLINED,
    SECRET_STORED, SecretInfo, SecretScope, ThreadId, check_secret_name,
};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, RevealedSecret, SECRETS_UPDATED, SecretAnswerParams, SecretAskOutcome, SecretAskParams,
    SecretAskResult, SecretDeleteParams, SecretListResult, SecretResult, SecretRevealParams,
    SecretRevealResult, SecretSetParams, SecretsUpdatedNotification,
};

use qcc_plugin_host::SecretValue;

use super::{Command, Core, Responder, notify, now_ms, thread_not_found};
use crate::secrets::{Migration, SecretStore};

/// A `secret.ask` waiting for the user.
pub(super) struct SecretAsk {
    thread: ThreadId,
    connection: u64,
    name: String,
    scope: SecretScope,
    responder: Responder,
    /// The user's value is on its way to the store: a second answer is refused.
    storing: bool,
}

/// The values the core knows, by store key, to redact.
#[derive(Default)]
pub(super) struct KnownValues(HashMap<String, (String, String)>);

impl KnownValues {
    fn redactor(&self) -> Redactor {
        Redactor::new(self.0.values().cloned())
    }

    /// The value of a global secret.
    pub(super) fn global(&self, name: &str) -> Option<String> {
        self.0.get(&SecretScope::Global.key(name)).map(|(_, value)| value.clone())
    }
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(codes::INVALID_PARAMS, message)
}

fn store_error(what: &str, error: &str) -> RpcError {
    RpcError::new(codes::INTERNAL_ERROR, format!("cannot {what}: {error}"))
}

/// How long a stopping daemon waits for the secrets worker: a keyring asking to be
/// unlocked may never answer.
const STORE_TIMEOUT: Duration = Duration::from_secs(5);

impl Core {
    /// Let the secrets worker write what is queued before the process goes.
    pub(super) fn finish_storing(&self) -> impl Future<Output = ()> + Send + use<> {
        let settled = self.vault.submitter().settled();
        async {
            if tokio::time::timeout(STORE_TIMEOUT, settled).await.is_err() {
                tracing::error!("the secrets store does not answer; unsaved values are lost");
            }
        }
    }

    /// Run `job` on the secrets worker, then `then` on the core with its result.
    fn vault_job<T: Send + 'static>(
        &self,
        job: impl FnOnce(&dyn SecretStore) -> T + Send + 'static,
        then: impl FnOnce(&mut Core, T) + Send + 'static,
    ) {
        let commands = self.commands.clone();
        self.vault.submit(Box::new(move |store| {
            let result = job(store);
            let _ = commands.send(Command::Continue(Box::new(move |core| then(core, result))));
        }));
    }

    /// Move values left in the file into the keyring, then read every value the
    /// index names, so they can be redacted from now on.
    pub(super) fn load_secrets(&mut self, migration: Option<Migration>) {
        let keys: Vec<(String, String)> = self
            .vault
            .secrets
            .iter()
            .map(|secret| (secret.scope.key(&secret.name), secret.name.clone()))
            .collect();
        self.vault_job(
            move |store| {
                if let Some(migration) = migration {
                    match migration.run(store) {
                        Ok(moved) => {
                            tracing::info!(moved, "moved secrets from the file into the keyring")
                        }
                        Err(error) => {
                            tracing::error!(%error, "cannot move secrets into the keyring")
                        }
                    }
                }
                let mut values = HashMap::new();
                for (key, name) in keys {
                    match store.get(&key) {
                        Ok(Some(value)) => {
                            values.insert(key, (name, value));
                        }
                        Ok(None) => tracing::warn!(%key, "a secret in the index has no value"),
                        Err(error) => tracing::error!(%key, %error, "cannot read a secret"),
                    }
                }
                values
            },
            |core, values| {
                core.secret_values.0.extend(values);
                core.secrets_redact();
                core.mcp_sync();
            },
        );
    }

    fn secrets_redact(&mut self) {
        self.supervisor.set_redactor(self.secret_values.redactor());
    }

    fn secrets_changed(&mut self) {
        self.secrets_redact();
        self.mcp_sync();
        let backend = self.vault.backend.clone();
        let secrets = self.vault.secrets.clone();
        self.watchers.retain(|watcher| {
            let params = SecretsUpdatedNotification {
                subscription: watcher.subscription,
                backend: backend.clone(),
                secrets: secrets.clone(),
            };
            notify(&watcher.out, SECRETS_UPDATED, params)
        });
    }

    fn secret_stored(&mut self, scope: SecretScope, name: String, value: String) -> SecretInfo {
        let key = scope.key(&name);
        self.secret_values.0.insert(key, (name.clone(), value));
        let info = self.vault.stored(scope, name, now_ms());
        self.secrets_changed();
        info
    }

    fn check_scope(&self, scope: &SecretScope) -> Result<(), RpcError> {
        match scope {
            SecretScope::Global => Ok(()),
            SecretScope::Project { project } => self.project(project).map(|_| ()),
        }
    }

    pub(super) fn secret_list(&self) -> SecretListResult {
        SecretListResult {
            backend: self.vault.backend.clone(),
            secrets: self.vault.secrets.clone(),
        }
    }

    pub(super) fn secret_set(&mut self, p: SecretSetParams, responder: Responder) {
        let SecretSetParams { name, scope, value } = p;
        let checked = check_secret_name(&name).map_err(invalid).and_then(|()| {
            if value.is_empty() {
                return Err(invalid("a secret's value may not be empty"));
            }
            self.check_scope(&scope)
        });
        if let Err(error) = checked {
            return responder.reply::<Empty>(Err(error));
        }
        let key = scope.key(&name);
        self.vault_job(
            move |store| store.set(&key, &value).map(|()| value),
            move |core, stored| match stored {
                Ok(value) => {
                    let secret = core.secret_stored(scope, name, value);
                    responder.reply(Ok(SecretResult { secret }));
                }
                Err(error) => {
                    responder.reply::<Empty>(Err(store_error("store the secret", &error)))
                }
            },
        );
    }

    pub(super) fn secret_delete(&mut self, p: SecretDeleteParams, responder: Responder) {
        let SecretDeleteParams { name, scope } = p;
        if self.vault.find(&scope, &name).is_none() {
            return responder
                .reply::<Empty>(Err(invalid(format!("there is no {scope} secret {name}"))));
        }
        self.delete_secret(scope, name, Some(responder));
    }

    fn delete_secret(&mut self, scope: SecretScope, name: String, responder: Option<Responder>) {
        let key = scope.key(&name);
        self.vault_job(
            move |store| store.delete(&key).map(|()| key),
            move |core, deleted| match deleted {
                Ok(key) => {
                    core.secret_values.0.remove(&key);
                    core.vault.forget(&scope, &name);
                    core.secrets_changed();
                    if let Some(responder) = responder {
                        responder.reply(Ok(Empty {}));
                    }
                }
                Err(error) => {
                    tracing::error!(%scope, name, %error, "cannot delete a secret");
                    if let Some(responder) = responder {
                        responder.reply::<Empty>(Err(store_error("delete the secret", &error)));
                    }
                }
            },
        );
    }

    /// A deleted project takes its secrets with it.
    pub(super) fn delete_project_secrets(&mut self, project: &ProjectId) {
        let scope = SecretScope::Project { project: project.clone() };
        let names: Vec<String> = self
            .vault
            .secrets
            .iter()
            .filter(|secret| secret.scope == scope)
            .map(|secret| secret.name.clone())
            .collect();
        for name in names {
            self.delete_secret(scope.clone(), name, None);
        }
    }

    /// Where a name is looked up: the project's secret first, then the global one.
    fn lookup(&self, project: Option<&ProjectId>, name: &str) -> Option<SecretScope> {
        let project = project.map(|project| SecretScope::Project { project: project.clone() });
        project
            .into_iter()
            .chain([SecretScope::Global])
            .find(|scope| self.vault.find(scope, name).is_some())
    }

    pub(super) fn secret_reveal(&mut self, p: SecretRevealParams, responder: Responder) {
        let SecretRevealParams { names, project, thread_id } = p;
        let project = match thread_id {
            Some(id) => match self.supervisor.thread(&id) {
                Some(thread) => thread.project.clone(),
                None => return responder.reply::<Empty>(Err(thread_not_found(&id))),
            },
            None => project,
        };
        if names.is_empty() {
            return responder.reply::<Empty>(Err(invalid("name a secret")));
        }
        let mut found = Vec::new();
        let mut missing = Vec::new();
        for name in names {
            match self.lookup(project.as_ref(), &name) {
                Some(scope) => found.push((name, scope)),
                None => missing.push(name),
            }
        }
        if !missing.is_empty() {
            let place = match &project {
                Some(project) => format!("in project {project} or among the global secrets"),
                None => "among the global secrets".to_owned(),
            };
            return responder.reply::<Empty>(Err(invalid(format!(
                "no secret {} {place}; `qcc secret list` shows what there is, `qcc secret ask` \
                 asks the user for one",
                missing.join(", ")
            ))));
        }
        self.vault_job(
            move |store| {
                let mut secrets = Vec::new();
                for (name, scope) in found {
                    match store.get(&scope.key(&name))? {
                        Some(value) => secrets.push(RevealedSecret { name, scope, value }),
                        None => return Err(format!("the value of {name} ({scope}) is missing")),
                    }
                }
                Ok(secrets)
            },
            |_, read| match read {
                Ok(secrets) => responder.reply(Ok(SecretRevealResult { secrets })),
                Err(error) => {
                    responder.reply::<Empty>(Err(store_error("read the secrets", &error)))
                }
            },
        );
    }

    /// A plugin's `secrets.get`, the name already checked against its permission.
    /// Answered from the values the core keeps to redact, since the core never
    /// waits on the keyring while a plugin waits on the core.
    pub(super) fn plugin_secret(
        &self,
        plugin: &str,
        name: &str,
        thread: Option<&ThreadId>,
    ) -> Result<Option<SecretValue>, String> {
        let project = match thread {
            Some(id) => self
                .supervisor
                .thread(id)
                .ok_or_else(|| format!("thread {id} does not exist"))?
                .project
                .clone(),
            None => None,
        };
        let Some(scope) = self.lookup(project.as_ref(), name) else {
            return Ok(None);
        };
        match self.secret_values.0.get(&scope.key(name)) {
            Some((_, value)) => {
                tracing::info!(plugin, name, %scope, "a plugin reads a secret");
                Ok(Some(SecretValue::new(value.clone())))
            }
            None => Err(format!("the value of {name} ({scope}) is not read from the store yet")),
        }
    }

    pub(super) fn secret_ask(&mut self, connection: u64, p: SecretAskParams, responder: Responder) {
        let SecretAskParams { thread_id, name, prompt, scope } = p;
        let Some(thread) = self.supervisor.thread(&thread_id) else {
            return responder.reply::<Empty>(Err(thread_not_found(&thread_id)));
        };
        if thread.archived {
            return responder.reply::<Empty>(Err(RpcError::new(
                codes::THREAD_ARCHIVED,
                format!("thread {thread_id} is archived"),
            )));
        }
        let scope = scope.unwrap_or_else(|| match &thread.project {
            Some(project) => SecretScope::Project { project: project.clone() },
            None => SecretScope::Global,
        });
        if let Err(error) =
            check_secret_name(&name).map_err(invalid).and_then(|()| self.check_scope(&scope))
        {
            return responder.reply::<Empty>(Err(error));
        }
        let request =
            InteractionRequest::Secret { name: name.clone(), prompt, scope: scope.clone() };
        let Ok(engine) = self.supervisor.engine(&thread_id) else {
            return responder.reply::<Empty>(Err(thread_not_found(&thread_id)));
        };
        let (id, events) = engine.request_interaction(request, now_ms());
        self.secret_asks.insert(
            id,
            SecretAsk { thread: thread_id, connection, name, scope, responder, storing: false },
        );
        self.commit(events);
    }

    pub(super) fn secret_answer(&mut self, p: SecretAnswerParams, responder: Responder) {
        let SecretAnswerParams { thread_id, interaction_id, value } = p;
        let Some(ask) =
            self.secret_asks.get_mut(&interaction_id).filter(|ask| ask.thread == thread_id)
        else {
            return responder.reply::<Empty>(Err(RpcError::new(
                codes::INTERACTION_NOT_PENDING,
                format!("thread {thread_id} is not waiting for a secret as {interaction_id}"),
            )));
        };
        if ask.storing {
            return responder.reply::<Empty>(Err(RpcError::new(
                codes::INTERACTION_NOT_PENDING,
                "the secret is being stored already",
            )));
        }
        let Some(value) = value else {
            self.resolve_secret_ask(&thread_id, interaction_id, SECRET_DECLINED);
            return responder.reply(Ok(Empty {}));
        };
        if value.is_empty() {
            return responder.reply::<Empty>(Err(invalid("a secret's value may not be empty")));
        }
        ask.storing = true;
        let (scope, name) = (ask.scope.clone(), ask.name.clone());
        let key = scope.key(&name);
        self.vault_job(
            move |store| store.set(&key, &value).map(|()| value),
            move |core, stored| match stored {
                Ok(value) => {
                    core.secret_stored(scope, name, value);
                    // The request may have been cancelled meanwhile; the value stays.
                    core.resolve_secret_ask(&thread_id, interaction_id, SECRET_STORED);
                    responder.reply(Ok(Empty {}));
                }
                Err(error) => {
                    if let Some(ask) = core.secret_asks.get_mut(&interaction_id) {
                        ask.storing = false;
                    }
                    responder.reply::<Empty>(Err(store_error("store the secret", &error)));
                }
            },
        );
    }

    fn resolve_secret_ask(&mut self, thread: &ThreadId, id: InteractionId, option: &str) {
        let resolution = InteractionResolution::Selected { option_id: option.to_owned() };
        self.resolve_own_interaction(thread, id, resolution);
    }

    fn resolve_own_interaction(
        &mut self,
        thread: &ThreadId,
        id: InteractionId,
        resolution: InteractionResolution,
    ) {
        let Ok(engine) = self.supervisor.engine(thread) else { return };
        if let Ok(resolved) = engine.resolve_interaction(id, resolution, now_ms()) {
            self.commit(resolved.events);
        }
    }

    /// `interaction.resolve` on a secret request: only a refusal can come that way,
    /// a value has to go through `secret.answer`. None when it is not one.
    pub(super) fn resolve_secret_by_interaction(
        &mut self,
        thread: &ThreadId,
        id: &InteractionId,
        resolution: &InteractionResolution,
    ) -> Option<Result<Empty, RpcError>> {
        let ask = self.secret_asks.get(id).filter(|ask| &ask.thread == thread)?;
        let declined = match resolution {
            InteractionResolution::Cancelled => true,
            InteractionResolution::Selected { option_id } => option_id == SECRET_DECLINED,
            InteractionResolution::Text { .. } | InteractionResolution::Answers { .. } => false,
        };
        if !declined || ask.storing {
            return Some(Err(invalid(
                "a secret request is answered with `qcc secret answer` (secret.answer), \
                 which keeps the value out of the timeline",
            )));
        }
        self.resolve_secret_ask(thread, id.clone(), SECRET_DECLINED);
        Some(Ok(Empty {}))
    }

    /// The asker's connection is gone: nobody waits for the answer any more.
    pub(super) fn secret_asks_disconnected(&mut self, connection: u64) {
        let gone: Vec<(ThreadId, InteractionId)> = self
            .secret_asks
            .iter()
            .filter(|(_, ask)| ask.connection == connection && !ask.storing)
            .map(|(id, ask)| (ask.thread.clone(), id.clone()))
            .collect();
        for (thread, id) in gone {
            self.resolve_own_interaction(&thread, id, InteractionResolution::Cancelled);
        }
    }

    /// Answer the asks whose requests these events resolved, however they were.
    pub(super) fn settle_secret_asks(
        &mut self,
        resolved: Vec<(InteractionId, InteractionResolution)>,
    ) {
        for (id, resolution) in resolved {
            let Some(ask) = self.secret_asks.remove(&id) else { continue };
            let outcome = match resolution {
                InteractionResolution::Selected { option_id } if option_id == SECRET_STORED => {
                    SecretAskOutcome::Stored
                }
                InteractionResolution::Selected { .. }
                | InteractionResolution::Text { .. }
                | InteractionResolution::Answers { .. } => SecretAskOutcome::Declined,
                InteractionResolution::Cancelled => SecretAskOutcome::Cancelled,
            };
            let SecretAsk { name, scope, responder, .. } = ask;
            responder.reply(Ok(SecretAskResult { outcome, name, scope }));
        }
    }
}
