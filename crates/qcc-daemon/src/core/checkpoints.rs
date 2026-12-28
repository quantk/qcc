//! Checkpoints of a thread's files: saved by its environment before each turn, so a
//! fork can start from the files as they stood after any turn (see `fork.rs`).

use std::time::Duration;

use qcc_domain::{EnvironmentState, EventPayload, ThreadId, UserInput};
use qcc_plugin_host::{EnvironmentRequest, Outcome, PluginError, PluginHandle};

use super::{Command, Core, call_environment, now_ms};

/// Saving is quick for a checkout of any usual size; a turn does not wait longer.
pub(super) const CHECKPOINT_TIMEOUT: Duration = Duration::from_secs(30);

/// Who saves the checkpoints of a thread: the plugin of its environment, the
/// environment's id, the directory, and whether that is the thread's own directory
/// rather than one the environment made.
pub(super) type CheckpointSource = (PluginHandle, String, String, bool);

impl Core {
    /// The environment that saves the thread's checkpoints now: its own, once
    /// ready, or for a thread working in a directory of its own, one that inspects
    /// directories. None when no environment can.
    pub(super) fn checkpoint_source(&self, id: &ThreadId) -> Option<CheckpointSource> {
        let thread = self.supervisor.thread(id)?;
        // It changes no files, and is neither forked nor rewound with them.
        if thread.question.is_some() {
            return None;
        }
        if let Some(environment) = &thread.environment {
            if environment.state != EnvironmentState::Ready {
                return None;
            }
            let (plugin, info) = self.host.environment(&environment.id)?;
            return info
                .checkpoints
                .then(|| (plugin.clone(), environment.id.clone(), thread.cwd.clone(), false));
        }
        let (plugin, info) = self.host.directory_inspector()?;
        info.checkpoints.then(|| (plugin.clone(), info.id.clone(), thread.cwd.clone(), true))
    }

    /// Save a checkpoint, then hand `input` to the agent. Returns `input` back
    /// when no checkpoint is to be saved.
    pub(super) fn checkpoint_before(
        &mut self,
        id: &ThreadId,
        input: UserInput,
    ) -> Option<UserInput> {
        let Some((plugin, environment, cwd, inspect)) = self.checkpoint_source(id) else {
            return Some(input);
        };
        // Input that comes meanwhile queues behind this one, as while a session starts.
        self.sessions.entry(id.clone()).or_default().checkpointing = true;
        let request = EnvironmentRequest::Checkpoint { thread: id.clone(), cwd, inspect };
        let (commands, thread) = (self.commands.clone(), id.clone());
        tokio::spawn(async move {
            let result =
                call_environment(plugin, environment.clone(), request, CHECKPOINT_TIMEOUT).await;
            let _ = commands.send(Command::CheckpointSaved { thread, environment, input, result });
        });
        None
    }

    pub(super) fn checkpoint_saved(
        &mut self,
        id: ThreadId,
        environment: String,
        input: UserInput,
        result: Result<Outcome, PluginError>,
    ) {
        match self.sessions.get_mut(&id) {
            Some(session) if session.checkpointing => session.checkpointing = false,
            _ => return,
        }
        match result {
            Ok(Outcome::CheckpointSaved(checkpoint)) => {
                if let Ok(engine) = self.supervisor.engine(&id) {
                    let saved = EventPayload::CheckpointSaved { environment, checkpoint };
                    let events = engine.record(saved, now_ms());
                    self.commit(events);
                }
            }
            // The turn goes on without one: a fork from the turn before cannot
            // restore its files, which `thread.turns` tells.
            Ok(other) => {
                tracing::warn!(thread = %id, "{environment} answered a checkpoint with {other:?}");
            }
            Err(error) => {
                tracing::debug!(thread = %id, "no checkpoint by {environment}: {error}");
            }
        }
        if self.check_open(&id).is_ok() {
            self.hand_over(&id, input);
        }
    }
}
