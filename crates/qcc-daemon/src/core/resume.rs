//! Going on by itself after a usage limit.
//!
//! A turn that ends in failure while its provider's account has an exhausted usage
//! window, one that says when it starts over, was cut off by that limit. The thread
//! then waits (`resume/scheduled`, journaled, so it survives a restart) and, once the
//! window has reset, gets a short message in the same provider session. The provider
//! decides nothing here: the core reads what the provider reported about the account.
//!
//! Threads that hit one limit are resumed one after another, not all at once, or
//! their first turns would use the fresh window up again.

use std::time::Duration;

use qcc_domain::{ProviderId, ThreadId, TurnStatus};
use qcc_protocol::jsonrpc::RpcError;
use qcc_protocol::methods::{
    SendMode, ThreadCancelResumeParams, ThreadResult, ThreadSendParams, ThreadSetAutoResumeParams,
};

use super::{Command, Core, now_ms, thread_not_found};

/// Past the reset: the service's clock and ours differ a little, and a request sent
/// at the very second may still be refused.
const RESET_GRACE_MS: u64 = 10_000;

/// Between two resumes of threads of one provider.
const STAGGER_MS: u64 = 30_000;

/// How long after a failed turn a report of limits still counts as its cause. Some
/// agents report the limit only after the turn that hit it.
const LATE_REPORT_MS: u64 = 60_000;

/// The longest a timer sleeps: it runs on the monotonic clock, which stands still
/// while the computer sleeps, so the wall clock is looked at again this often.
const MAX_SLEEP: Duration = Duration::from_secs(60);

const RESUME_TEXT: &str = "Continue. The usage limit that interrupted you has reset; qcc resumed \
                           this thread automatically.";

impl Core {
    fn resumes_after_limit(&self, id: &ThreadId) -> bool {
        self.supervisor
            .thread(id)
            .is_some_and(|thread| thread.auto_resume.unwrap_or(self.settings.resume_after_limit))
    }

    /// Threads whose turn failed since the last look: a usage limit may be why.
    pub(super) fn schedule_resumes(&mut self) {
        for id in std::mem::take(&mut self.failed_turns) {
            self.consider_resume(&id);
        }
    }

    /// A provider reported its limits: a thread whose turn failed just before may have
    /// been cut off by them.
    pub(super) fn consider_resumes_of(&mut self, provider: &ProviderId) {
        let now = now_ms();
        let recent: Vec<ThreadId> = self
            .supervisor
            .threads()
            .filter(|thread| &thread.provider == provider)
            .filter(|thread| thread.last_turn_status == Some(TurnStatus::Failed))
            .filter(|thread| {
                thread.last_turn_at.is_some_and(|at| now.saturating_sub(at) <= LATE_REPORT_MS)
            })
            .map(|thread| thread.id.clone())
            .collect();
        for id in recent {
            self.consider_resume(&id);
        }
    }

    fn consider_resume(&mut self, id: &ThreadId) {
        if !self.resumes_after_limit(id)
            || self.called_off_resumes.contains(id)
            || self.check_open(id).is_err()
        {
            return;
        }
        let Some(thread) = self.supervisor.thread(id) else { return };
        if thread.last_turn_status != Some(TurnStatus::Failed) {
            return;
        }
        let now = now_ms();
        let Some((window, reset)) =
            self.limits.get(&thread.provider).and_then(|limits| limits.exhausted(now))
        else {
            return;
        };
        let label = match &window.scope {
            Some(scope) => format!("{} {scope}", window.label),
            None => window.label.clone(),
        };
        let at = reset + RESET_GRACE_MS;
        self.set_resume(id, at, label);
    }

    fn set_resume(&mut self, id: &ThreadId, at: u64, window: String) {
        let busy = self.in_transition(id);
        let Ok(engine) = self.supervisor.engine(id) else { return };
        // Someone else's message is on its way: it is the continuation.
        if engine.busy() || engine.has_queued_input() || busy {
            return;
        }
        let events = engine.schedule_resume(at, window, now_ms());
        let changed = !events.is_empty();
        self.commit(events);
        if changed {
            self.arm_resume(id.clone(), at);
        }
    }

    /// Look at the wait again at `wake`, as the wait is when it ends at `at`.
    fn arm_resume_at(&self, thread: ThreadId, at: u64, wake: u64) {
        let delay = Duration::from_millis(wake.saturating_sub(now_ms())).min(MAX_SLEEP);
        let commands = self.commands.clone();
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let _ = commands.send(Command::ResumeDue { thread, at });
        });
    }

    fn arm_resume(&self, thread: ThreadId, at: u64) {
        self.arm_resume_at(thread, at, at);
    }

    /// After a start: waits journaled before the daemon stopped go on.
    pub(super) fn rearm_resumes(&mut self) {
        let waiting: Vec<(ThreadId, u64)> = self
            .supervisor
            .threads()
            .filter_map(|thread| Some((thread.id.clone(), thread.pending_resume.as_ref()?.at)))
            .collect();
        for (id, at) in waiting {
            self.arm_resume(id, at);
        }
    }

    pub(super) fn resume_due(&mut self, id: ThreadId, at: u64) {
        let Some(pending) = self.supervisor.thread(&id).and_then(|t| t.pending_resume.clone())
        else {
            return;
        };
        // A later wait replaced this one; its own timer follows.
        if pending.at != at {
            return;
        }
        let now = now_ms();
        if now < at {
            return self.arm_resume(id, at);
        }
        let Some(provider) = self.supervisor.thread(&id).map(|t| t.provider.clone()) else {
            return;
        };
        // The window was not over yet, or another one ran out meanwhile.
        if let Some((window, reset)) =
            self.limits.get(&provider).and_then(|limits| limits.exhausted(now))
        {
            let label = window.label.clone();
            let next = reset + RESET_GRACE_MS;
            if let Ok(engine) = self.supervisor.engine(&id) {
                let events = engine.schedule_resume(next, label, now);
                self.commit(events);
            }
            return self.arm_resume(id, next);
        }
        if let Some(slot) = self.resume_slots.get(&provider).copied().filter(|slot| *slot > now) {
            return self.arm_resume_at(id, at, slot);
        }
        self.resume_slots.insert(provider, now + STAGGER_MS);
        let sent = self.send_message(ThreadSendParams {
            thread_id: id.clone(),
            text: RESUME_TEXT.to_owned(),
            delivery: SendMode::Queue,
            context: Vec::new(),
            attachments: Vec::new(),
            from: None,
        });
        if let Err(error) = sent {
            tracing::warn!(thread = %id, %error, "cannot resume the thread after the usage limit");
            self.drop_resume(&id);
        }
    }

    fn drop_resume(&mut self, id: &ThreadId) {
        if let Ok(engine) = self.supervisor.engine(id) {
            let events = engine.cancel_resume(now_ms());
            self.commit(events);
        }
    }

    pub(super) fn thread_set_auto_resume(
        &mut self,
        p: ThreadSetAutoResumeParams,
    ) -> Result<ThreadResult, RpcError> {
        let ThreadSetAutoResumeParams { thread_id, enabled } = p;
        self.check_open(&thread_id)?;
        let engine =
            self.supervisor.engine(&thread_id).map_err(|_| thread_not_found(&thread_id))?;
        let events = engine.set_auto_resume(enabled, now_ms());
        self.commit(events);
        if !self.resumes_after_limit(&thread_id) {
            self.drop_resume(&thread_id);
        } else {
            // Switched on after the limit already hit: the wait starts now.
            self.called_off_resumes.remove(&thread_id);
            self.consider_resume(&thread_id);
        }
        self.thread_result(&thread_id)
    }

    pub(super) fn thread_cancel_resume(
        &mut self,
        p: ThreadCancelResumeParams,
    ) -> Result<ThreadResult, RpcError> {
        let ThreadCancelResumeParams { thread_id } = p;
        self.check_open(&thread_id)?;
        self.drop_resume(&thread_id);
        self.called_off_resumes.insert(thread_id.clone());
        self.thread_result(&thread_id)
    }
}
