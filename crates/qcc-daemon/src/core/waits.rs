use std::time::Duration;

use qcc_domain::{EventPayload, ThreadEvent, ThreadId, ThreadState, ThreadStatus};
use qcc_plugin_host::{PluginRequest, SettledThread, ThreadSummary};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{Empty, ThreadWaitParams, ThreadWaitResult, WaitedThread};

use super::{Command, Core, Responder, Waiter, thread_not_found};

/// How long a thread counts as not done after what its agent waited on ended, while the
/// turn that takes it up has not opened. Claude Code opened it within 10 ms half the time
/// and within 0.8 s at worst, over 260 such turns; the rest is for a loaded machine. When
/// no turn comes, whoever waits on the thread hears of it this much later.
const WAKE_GRACE: Duration = Duration::from_secs(3);

impl Core {
    pub(super) fn thread_state(&self, id: &ThreadId) -> Option<ThreadState> {
        let held = self.in_transition(id);
        let archiving = self.archiving.contains(id);
        let engine = self.supervisor.engine_ref(id)?;
        let thread = engine.thread();
        Some(if thread.archived {
            ThreadState::Archived
        } else if !thread.pending_interactions.is_empty() {
            ThreadState::Waiting
        } else if held
            || archiving
            || engine.busy()
            || engine.has_queued_input()
            || thread.pending_resume.is_some()
        {
            ThreadState::Working
        } else if thread.status == ThreadStatus::Failed {
            ThreadState::Failed
        } else {
            ThreadState::Idle
        })
    }

    /// Settled, with nothing that brings the agent back by itself
    /// ([`ThreadState::is_done`]), and not about to come back for something that has just
    /// ended. A thread that does not exist is done.
    pub(super) fn is_done(&self, id: &ThreadId) -> bool {
        match (self.thread_state(id), self.supervisor.thread(id)) {
            (Some(state), Some(thread)) => state.is_done(thread) && !self.wake_due(id),
            _ => true,
        }
    }

    /// Whoever waits on the thread to end has something to look at: it is done, or it
    /// cannot go on until the user answers.
    pub(super) fn is_finished(&self, id: &ThreadId) -> bool {
        self.thread_state(id) == Some(ThreadState::Waiting) || self.is_done(id)
    }

    /// Whether the agent is about to take up something that ended in the background
    /// ([`ThreadEngine::wake_due`]).
    ///
    /// [`ThreadEngine::wake_due`]: qcc_runtime::ThreadEngine::wake_due
    pub(super) fn wake_due(&self, id: &ThreadId) -> bool {
        self.supervisor.engine_ref(id).is_some_and(|engine| engine.wake_due().is_some())
    }

    /// Give the turns that `events` make due [`WAKE_GRACE`] to open.
    pub(super) fn time_wakes(&self, events: &[ThreadEvent]) {
        for event in events {
            if !matches!(
                event.payload,
                EventPayload::WaitsChanged { .. } | EventPayload::TurnCompleted { .. }
            ) {
                continue;
            }
            let id = event.thread_id.clone();
            let engine = self.supervisor.engine_ref(&id);
            let Some(wake) = engine.and_then(|engine| engine.wake_due()) else { continue };
            let commands = self.commands.clone();
            tokio::spawn(async move {
                tokio::time::sleep(WAKE_GRACE).await;
                // Whoever waits on the thread is looked at after every command.
                let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                    if let Ok(engine) = core.supervisor.engine(&id) {
                        engine.wake_missed(wake);
                    }
                })));
            });
        }
    }

    /// What a `thread.wait` waits for: the thread finished ([`Core::is_finished`]), or
    /// with `turn` only its turn ended. A thread waiting for the user counts either way.
    /// One that does not exist counts too.
    fn wait_over(&self, id: &ThreadId, turn: bool) -> bool {
        if !turn {
            return self.is_finished(id);
        }
        self.thread_state(id)
            .is_none_or(|state| state.is_settled() || state == ThreadState::Waiting)
    }

    pub(super) fn summary(&self, id: &ThreadId) -> Option<ThreadSummary> {
        let state = self.thread_state(id)?;
        let thread = self.supervisor.thread(id)?.clone();
        Some(ThreadSummary { thread, state })
    }

    pub(super) fn last_message(&self, id: &ThreadId) -> Option<String> {
        match self.store.transcript(id, true) {
            Ok(mut entries) => entries.pop().map(|entry| entry.text),
            Err(error) => {
                tracing::error!(thread = %id, %error, "cannot read the transcript");
                None
            }
        }
    }

    pub(super) fn thread_wait(
        &mut self,
        connection: u64,
        p: ThreadWaitParams,
        responder: Responder,
    ) {
        let ThreadWaitParams { thread_ids, any, turn, timeout_ms } = p;
        if thread_ids.is_empty() {
            return responder.reply::<Empty>(Err(RpcError::new(
                codes::INVALID_PARAMS,
                "name a thread to wait on",
            )));
        }
        if let Some(missing) = thread_ids.iter().find(|id| self.supervisor.thread(id).is_none()) {
            return responder.reply::<Empty>(Err(thread_not_found(missing)));
        }
        self.next_waiter += 1;
        let id = self.next_waiter;
        self.waiters.push(Waiter { id, connection, threads: thread_ids, any, turn, responder });
        if let Some(timeout) = timeout_ms {
            let commands = self.commands.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(timeout)).await;
                let _ = commands.send(Command::WaitTimedOut { waiter: id });
            });
        }
        // Answered right away, after this command, if nothing needs to happen first.
    }

    pub(super) fn answer_wait(&mut self, waiter: Waiter, timed_out: bool) {
        let mut threads = Vec::new();
        for id in &waiter.threads {
            let (Some(state), Some(thread)) =
                (self.thread_state(id), self.supervisor.thread(id).cloned())
            else {
                continue;
            };
            let last_message = self.last_message(id);
            self.child_reported(id, state);
            threads.push(WaitedThread { thread, state, last_message });
        }
        waiter.responder.reply(Ok(ThreadWaitResult { threads, timed_out }));
    }

    pub(super) fn settle_waits(&mut self) {
        if self.waiters.is_empty() && self.watches.is_empty() {
            return;
        }
        let mut index = 0;
        while index < self.waiters.len() {
            let Waiter { threads, any, turn, .. } = &self.waiters[index];
            let (threads, any, turn) = (threads.clone(), *any, *turn);
            let mut over = threads.iter().map(|id| self.wait_over(id, turn));
            let done = if any { over.any(|o| o) } else { over.all(|o| o) };
            if done {
                let waiter = self.waiters.remove(index);
                self.answer_wait(waiter, false);
            } else {
                index += 1;
            }
        }

        let mut index = 0;
        while index < self.watches.len() {
            let thread = self.watches[index].thread.clone();
            let Some(summary) = self.summary(&thread) else {
                self.watches.remove(index);
                continue;
            };
            if !self.is_done(&thread) {
                index += 1;
                continue;
            }
            let watch = self.watches.remove(index);
            let last_message = self.last_message(&thread);
            if let Some(plugin) = self.host.plugin(&watch.plugin) {
                let settled = SettledThread { summary, last_message };
                if plugin.post(PluginRequest::ThreadSettled(Box::new(settled))).is_err() {
                    tracing::warn!(plugin = watch.plugin, "a watching plugin is gone");
                }
            }
        }
    }
}
