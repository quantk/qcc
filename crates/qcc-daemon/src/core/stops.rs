//! Stopping one task an agent runs, and telling the agent that it was the user who did.
//!
//! The provider only passes the request on. That the task ended the engine tells by its
//! item and wait, which journals `task/stopped`; the agent is not woken for it. The stopped
//! tasks stay in the thread until its next message, whoever sends it, carries a note on them.

use std::fmt::Write as _;
use std::time::Duration;

use qcc_domain::{InputOrigin, StoppedTask, ThreadId, UserInput, WaitKind};
use qcc_plugin_host::ProviderRequest;
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, SendMode, ThreadReportStoppedParams, ThreadSendResult, ThreadStopTaskParams,
};

use super::thread_events::clip;
use super::{Action, Command, Core, Responder, StopWaiter, now_ms, thread_not_found};

/// An agent kills a process and says so within a second or two.
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(15);
const LABEL_MAX_CHARS: usize = 300;

impl Core {
    pub(super) fn thread_stop_task(&mut self, p: ThreadStopTaskParams, responder: Responder) {
        let ThreadStopTaskParams { thread_id, task_id } = p;
        let Ok(engine) = self.supervisor.engine(&thread_id) else {
            return responder.reply::<Empty>(Err(thread_not_found(&thread_id)));
        };
        let events = match engine.stop_task(&task_id, now_ms()) {
            Ok(events) => events,
            Err(error) => {
                let error = RpcError::new(codes::INVALID_PARAMS, error.to_string());
                return responder.reply::<Empty>(Err(error));
            }
        };
        let asked_at = events.last().map(|event| event.seq);
        self.stop_waiters.push(StopWaiter {
            thread: thread_id.clone(),
            task: task_id.clone(),
            asked_at,
            responder,
        });
        // Being stopped already: heard of along with whoever asked first.
        let Some(asked_at) = asked_at else { return };
        self.commit(events);
        let task = task_id.clone();
        self.call_provider(&thread_id, Action::StopTask(task_id.clone()), None, |thread| {
            ProviderRequest::StopTask { thread, task }
        });
        let commands = self.commands.clone();
        tokio::spawn(async move {
            tokio::time::sleep(CONFIRM_TIMEOUT).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.stop_timed_out(&thread_id, &task_id, asked_at);
            })));
        });
    }

    fn stop_timed_out(&mut self, id: &ThreadId, task: &str, asked_at: u64) {
        // Whoever asked was answered: this attempt is over, and another may be under way.
        let pending = self.stop_waiters.iter().any(|waiter| {
            &waiter.thread == id && waiter.task == task && waiter.asked_at == Some(asked_at)
        });
        if pending {
            self.task_not_stopped(id, task, "the agent did not say that it stopped");
        }
    }

    pub(super) fn task_not_stopped(&mut self, id: &ThreadId, task: &str, message: &str) {
        if let Ok(engine) = self.supervisor.engine(id) {
            let events = engine.task_stop_failed(task, message.to_owned(), now_ms());
            self.commit(events);
        }
    }

    pub(super) fn stop_refused(&mut self, id: &ThreadId, task: &str, message: &str) {
        let error = RpcError::new(codes::PLUGIN_ERROR, message);
        let (refused, waiting) = std::mem::take(&mut self.stop_waiters)
            .into_iter()
            .partition::<Vec<_>, _>(|waiter| &waiter.thread == id && waiter.task == task);
        self.stop_waiters = waiting;
        for waiter in refused {
            waiter.responder.reply::<Empty>(Err(error.clone()));
        }
    }

    /// Answer those whose task is not being stopped any more: a refusal was answered
    /// already, so it ended, by itself or with its session.
    pub(super) fn settle_stops(&mut self) {
        if self.stop_waiters.is_empty() {
            return;
        }
        let supervisor = &self.supervisor;
        let over = |waiter: &StopWaiter| {
            supervisor
                .thread(&waiter.thread)
                .is_none_or(|thread| !thread.stopping.iter().any(|task| task.id == waiter.task))
        };
        let (done, waiting) =
            std::mem::take(&mut self.stop_waiters).into_iter().partition::<Vec<_>, _>(over);
        self.stop_waiters = waiting;
        for waiter in done {
            waiter.responder.reply(Ok(Empty {}));
        }
    }

    /// What to tell the agent, along with its next message, of the tasks the user
    /// stopped since the last one. Nothing with a message that is about them itself.
    pub(super) fn stopped_note(
        &self,
        id: &ThreadId,
        origin: Option<&InputOrigin>,
    ) -> Option<String> {
        if matches!(origin, Some(InputOrigin::TasksStopped { .. })) {
            return None;
        }
        describe(&self.supervisor.thread(id)?.stopped)
    }

    pub(super) fn thread_report_stopped(
        &mut self,
        p: ThreadReportStoppedParams,
    ) -> Result<ThreadSendResult, RpcError> {
        let ThreadReportStoppedParams { thread_id } = p;
        let thread =
            self.supervisor.thread(&thread_id).ok_or_else(|| thread_not_found(&thread_id))?;
        let tasks = thread.stopped.clone();
        let Some(told) = describe(&tasks) else {
            return Err(RpcError::new(
                codes::INVALID_PARAMS,
                "the agent knows of every task that was stopped",
            ));
        };
        if !self.thread_state(&thread_id).is_some_and(|state| state.is_settled()) {
            return Err(RpcError::new(
                codes::THREAD_BUSY,
                "the agent is at work; it is told with its next message",
            ));
        }
        let input = UserInput {
            text: format!("[qcc] A notification from qcc, not a message from the user: {told}"),
            notes: Vec::new(),
            attachments: Vec::new(),
            origin: Some(InputOrigin::TasksStopped { tasks }),
        };
        self.send_input(thread_id, input, SendMode::Queue)
    }
}

/// The stopped tasks in words for the agent.
fn describe(tasks: &[StoppedTask]) -> Option<String> {
    let names: Vec<String> = tasks.iter().map(name).collect();
    let what = match names.as_slice() {
        [] => return None,
        [one] => format!("The user stopped {one}."),
        many => format!("The user stopped {} tasks: {}.", many.len(), many.join("; ")),
    };
    let it = if tasks.len() == 1 { "it" } else { "them" };
    let mut text = format!(
        "{what} That was the user's decision, not a failure: do not start {it} again unless the \
         user asks you to."
    );
    if tasks.iter().any(waits_on_threads) {
        let _ = write!(
            text,
            " Only the waiting on qcc threads was stopped: the threads themselves go on working."
        );
    }
    Some(text)
}

fn name(task: &StoppedTask) -> String {
    let label = clip(task.label.trim().to_owned(), LABEL_MAX_CHARS);
    let kind = match (task.kind, task.background) {
        (WaitKind::Command, true) => "the background command",
        (WaitKind::Command, false) => "the command",
        (WaitKind::Monitor, _) => "the monitor",
        (WaitKind::Agent, _) => "the sub-agent",
        (WaitKind::Timer, _) => "the timer",
        (WaitKind::Schedule, _) => "the schedule",
        (WaitKind::Other, _) => "the task",
    };
    if task.kind == WaitKind::Command {
        format!("{kind} `{label}`")
    } else {
        format!("{kind} \"{label}\"")
    }
}

/// Whether it is a `qcc thread wait`, which leaves the threads as they are when killed.
fn waits_on_threads(task: &StoppedTask) -> bool {
    task.kind == WaitKind::Command
        && task.label.split_once("thread wait").is_some_and(|(before, _)| {
            before.trim_end().rsplit(char::is_whitespace).next().is_some_and(|program| {
                let program = program.trim_matches(['"', '\'']);
                program.ends_with("qcc") || program.contains("QCC_BIN")
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(kind: WaitKind, label: &str, background: bool) -> StoppedTask {
        StoppedTask { id: "1".into(), kind, label: label.into(), item_id: None, background }
    }

    #[test]
    fn the_agent_is_told_what_was_stopped_and_by_whom() {
        assert_eq!(describe(&[]), None);
        let one = describe(&[task(WaitKind::Command, "npm run dev", true)]).unwrap();
        assert_eq!(
            one,
            "The user stopped the background command `npm run dev`. That was the user's \
             decision, not a failure: do not start it again unless the user asks you to."
        );
        let two = describe(&[
            task(WaitKind::Monitor, "Errors in the log", true),
            task(WaitKind::Agent, "Review the migration", false),
        ])
        .unwrap();
        assert!(two.starts_with(
            "The user stopped 2 tasks: the monitor \"Errors in the log\"; the sub-agent \
             \"Review the migration\"."
        ));
    }

    #[test]
    fn stopping_a_wait_on_threads_says_that_they_go_on() {
        for command in [
            "qcc thread wait thr_1",
            "\"$QCC_BIN\" thread wait --any a b",
            "cd x && /bin/qcc thread wait a",
        ] {
            assert!(waits_on_threads(&task(WaitKind::Command, command, true)), "{command}");
        }
        for command in ["qcc thread send a 'b'", "grep 'thread wait' notes.md", "make"] {
            assert!(!waits_on_threads(&task(WaitKind::Command, command, true)), "{command}");
        }
    }
}
