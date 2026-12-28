//! Forking a thread from one of its turns: a new thread whose agent session is
//! made from the old one's, up to that turn, by the provider itself; with `files`,
//! in a new directory whose files are as they stood after that turn.

use qcc_domain::{
    ForkOrigin, ProviderInfo, Thread, ThreadId, TurnRecord, fork_blocker, history, turns,
};
use qcc_plugin_host::{EnvironmentRequest, Outcome, PluginError};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, ThreadForkParams, ThreadResult, ThreadSpawnParams, ThreadTurnsParams, ThreadTurnsResult,
    TurnFiles, TurnSummary,
};
use qcc_runtime::ForkStart;

use super::checkpoints::CHECKPOINT_TIMEOUT;
use super::threads::SpawnOrigin;
use super::{Command, Core, Responder, call_environment, environment_error, thread_not_found};

/// A fork waiting for the files of the thread to be saved as they are now.
pub(crate) struct PendingFork {
    params: ThreadForkParams,
    record: TurnRecord,
    environment: String,
}

/// How long a prompt or a reply is in a list of turns.
const LINE_MAX_CHARS: usize = 120;

impl Core {
    fn turn_records(&self, id: &ThreadId) -> Result<(Thread, Vec<TurnRecord>), RpcError> {
        let thread = self.supervisor.thread(id).cloned().ok_or_else(|| thread_not_found(id))?;
        let events = self
            .store
            .events(id, 0)
            .map_err(|error| RpcError::new(codes::INTERNAL_ERROR, error.to_string()))?;
        Ok((thread, turns(&events)))
    }

    /// Why the thread cannot be forked from `record`; `None` when it can.
    pub(super) fn blocker(&self, record: &TurnRecord) -> Option<String> {
        let info = self.host.provider(&record.provider).map(|(_, info)| info);
        let name = info.map_or_else(|| record.provider.to_string(), |info| info.name.clone());
        fork_blocker(record, &name, info.map(|info: &ProviderInfo| &info.capabilities))
    }

    /// Where the files as they stood after `record` come from, if anywhere: its
    /// checkpoint, or for the thread's latest turn while none runs, the files now.
    fn turn_files(
        &self,
        thread: &ThreadId,
        records: &[TurnRecord],
        index: usize,
    ) -> Option<TurnFiles> {
        let record = &records[index];
        if let Some(saved) = &record.checkpoint {
            let known =
                self.host.environment(&saved.environment).is_some_and(|(_, info)| info.checkpoints);
            return known.then(|| TurnFiles::Checkpoint {
                environment: saved.environment.clone(),
                checkpoint: saved.checkpoint.clone(),
            });
        }
        let idle = !self.supervisor.engine_ref(thread).is_some_and(|engine| engine.busy())
            && !self.in_transition(thread);
        // Rewound, the latest turn's files may no longer be what it left.
        if index + 1 != records.len() || !idle || record.rewound.is_some() {
            return None;
        }
        let (_, environment, _, _) = self.checkpoint_source(thread)?;
        Some(TurnFiles::Now { environment })
    }

    pub(super) fn thread_turns(&self, p: ThreadTurnsParams) -> Result<ThreadTurnsResult, RpcError> {
        let thread =
            self.supervisor.thread(&p.thread_id).ok_or_else(|| thread_not_found(&p.thread_id))?;
        let events = self
            .store
            .events(&p.thread_id, 0)
            .map_err(|error| RpcError::new(codes::INTERNAL_ERROR, error.to_string()))?;
        let now = history(&events);
        let records = &now.turns;
        let turns = records
            .iter()
            .enumerate()
            .map(|(index, record)| TurnSummary {
                turn_id: record.turn_id.clone(),
                number: index as u32 + 1,
                status: record.status,
                prompt: record.prompt.as_deref().map(first_line),
                reply: record.reply.as_deref().map(first_line),
                fork_blocker: self.blocker(record),
                files: self.turn_files(&p.thread_id, records, index),
                rewind_blocker: self.rewind_blocker(&now, record, &thread.provider),
                rewound: record.rewound.is_some(),
            })
            .collect();
        Ok(ThreadTurnsResult { turns })
    }

    pub(super) fn thread_fork(&mut self, p: ThreadForkParams, responder: Responder) {
        let (record, files) = match self.fork_point(&p) {
            Ok(found) => found,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        match files {
            None => responder.reply(self.fork_from(p, record, None)),
            Some(TurnFiles::Checkpoint { checkpoint, .. }) => {
                responder.reply(self.fork_from(p, record, Some(checkpoint)));
            }
            Some(TurnFiles::Now { environment }) => {
                let Some((plugin, _, cwd, inspect)) = self.checkpoint_source(&p.thread_id) else {
                    return responder.reply::<Empty>(Err(environment_error(
                        "no environment can save the thread's files now",
                    )));
                };
                let request =
                    EnvironmentRequest::Checkpoint { thread: p.thread_id.clone(), cwd, inspect };
                let fork = PendingFork { params: p, record, environment: environment.clone() };
                let commands = self.commands.clone();
                tokio::spawn(async move {
                    let result =
                        call_environment(plugin, environment, request, CHECKPOINT_TIMEOUT).await;
                    let fork = Box::new(fork);
                    let _ = commands.send(Command::ForkCheckpointSaved { fork, result, responder });
                });
            }
        }
    }

    pub(super) fn fork_checkpoint_saved(
        &mut self,
        fork: PendingFork,
        result: Result<Outcome, PluginError>,
        responder: Responder,
    ) {
        let checkpoint = match result {
            Ok(Outcome::CheckpointSaved(checkpoint)) => checkpoint,
            Ok(other) => {
                return responder.reply::<Empty>(Err(environment_error(format!(
                    "{} answered a checkpoint with {other:?}",
                    fork.environment
                ))));
            }
            Err(error) => {
                return responder.reply::<Empty>(Err(environment_error(error.to_string())));
            }
        };
        let mut params = fork.params;
        params.environment = Some(fork.environment);
        responder.reply(self.fork_from(params, fork.record, Some(checkpoint)));
    }

    /// The turn `p` forks from, and with `files`, where its files come from.
    fn fork_point(
        &self,
        p: &ThreadForkParams,
    ) -> Result<(TurnRecord, Option<TurnFiles>), RpcError> {
        let (source, records) = self.turn_records(&p.thread_id)?;
        let record = match &p.turn_id {
            Some(turn) => records
                .iter()
                .find(|record| &record.turn_id == turn)
                .ok_or_else(|| {
                    RpcError::new(
                        codes::INVALID_PARAMS,
                        format!("thread {} has no ended turn {turn}", source.id),
                    )
                })?
                .clone(),
            None => records
                .iter()
                .rev()
                .find(|record| self.blocker(record).is_none())
                .cloned()
                .ok_or_else(|| {
                    let why = records.last().and_then(|record| self.blocker(record));
                    RpcError::new(
                        codes::INVALID_PARAMS,
                        why.unwrap_or_else(|| {
                            format!("thread {} has no turn to fork from yet", source.id)
                        }),
                    )
                })?,
        };
        if let Some(why) = self.blocker(&record) {
            return Err(RpcError::new(codes::INVALID_PARAMS, why));
        }
        if !p.files {
            return Ok((record, None));
        }
        let index = records.iter().position(|other| other.turn_id == record.turn_id);
        let Some(files) = index.and_then(|index| self.turn_files(&p.thread_id, &records, index))
        else {
            return Err(RpcError::new(
                codes::INVALID_PARAMS,
                "no checkpoint holds the files as they stood after this turn: it ended before \
                 qcc saved checkpoints, its environment could not save one, or a turn runs now",
            ));
        };
        let environment = match &files {
            TurnFiles::Checkpoint { environment, .. } | TurnFiles::Now { environment } => {
                environment
            }
        };
        if p.environment.as_ref().is_some_and(|wanted| wanted != environment) {
            return Err(RpcError::new(
                codes::INVALID_PARAMS,
                format!("the files of this turn can go only into a new {environment} environment"),
            ));
        }
        Ok((record, Some(files)))
    }

    /// Spawn the fork; with `checkpoint`, in a new directory of the environment that
    /// saved it, starting with its files.
    fn fork_from(
        &mut self,
        p: ThreadForkParams,
        record: TurnRecord,
        checkpoint: Option<String>,
    ) -> Result<ThreadResult, RpcError> {
        let source = self
            .supervisor
            .thread(&p.thread_id)
            .cloned()
            .ok_or_else(|| thread_not_found(&p.thread_id))?;
        let (Some(point), Some(session)) = (record.point.clone(), record.session.clone()) else {
            let why = self.blocker(&record).unwrap_or_default();
            return Err(RpcError::new(codes::INVALID_PARAMS, why));
        };
        let environment = match (&checkpoint, p.environment) {
            (Some(_), None) => record.checkpoint.as_ref().map(|saved| saved.environment.clone()),
            (_, environment) => environment,
        };
        let provider = record.provider.clone();
        let same_agent = provider == source.provider;
        // The fork may run with an agent the thread has left since; it runs as
        // strictly as the thread, as far as that agent can.
        let modes = self
            .host
            .provider(&provider)
            .map(|(_, info)| info.capabilities.permission_modes.clone())
            .unwrap_or_default();
        let permission_mode = source.permission_mode.and_then(|mode| mode.fit(&modes));
        let title = source.title.as_ref().map(|title| format!("{title} (fork)"));
        let fork = ForkStart {
            origin: ForkOrigin { thread: source.id.clone(), turn: record.turn_id, seq: record.seq },
            provider_session: session,
            point,
        };
        let params = ThreadSpawnParams {
            provider,
            cwd: source.cwd.clone(),
            environment,
            base: None,
            environment_dir: None,
            branch: None,
            reuse_branch: false,
            prompt: p.prompt,
            attachments: Vec::new(),
            model: source.model.clone().filter(|_| same_agent),
            effort: source.effort.clone().filter(|_| same_agent),
            // Beside the thread, not under it: a fork is held to what the thread is
            // held to, and no more.
            parent: source.parent.clone(),
            project: source.project.clone(),
            permission_mode,
            skills_enabled: source.skills_enabled.clone(),
            skills_disabled: source.skills_disabled.clone(),
            started_by: None,
            hidden: false,
            report_to_parent: None,
        };
        self.spawn_thread(params, SpawnOrigin::Fork(fork, title, checkpoint))
    }
}

fn first_line(text: &str) -> String {
    let line = text.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim();
    if line.chars().count() <= LINE_MAX_CHARS {
        return line.to_owned();
    }
    let mut short: String = line.chars().take(LINE_MAX_CHARS - 1).collect();
    short.push('…');
    short
}
