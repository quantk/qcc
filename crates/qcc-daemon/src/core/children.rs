//! Telling a parent's agent that the threads it gave work to finished, so it can
//! start them and end its turn instead of waiting on them or polling.
//!
//! A child is followed from when its parent gives it work (starts it with a prompt,
//! or sends it a message) until the parent hears how it ended: from a
//! `thread.wait` answer or from a message qcc sends it. The message goes only
//! while the parent is settled, so a parent that waits on the child within its turn
//! hears of it once, from the wait; and it goes a moment after the first child
//! finished, so children that end together are told in one message.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use qcc_domain::{InputOrigin, Thread, ThreadId, ThreadState, TurnStatus, UserInput};
use qcc_protocol::methods::SendMode;

use super::thread_events::clip;
use super::{Command, Core};

/// How long a finished child waits for others to finish before its parent is told.
const GATHER: Duration = Duration::from_secs(2);
const LAST_MESSAGE_MAX_CHARS: usize = 1_500;

#[derive(Default)]
pub(super) struct ChildReports {
    /// The children whose parent is still to hear how they end.
    followed: HashMap<ThreadId, Phase>,
    /// When the next look at reports that are due is set for.
    wake_at: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Working,
    /// Finished at this moment; the parent has not heard yet.
    Due(Instant),
    /// The parent heard that the child waits for the user. It is followed on,
    /// since the work goes on once the user answers.
    Told,
}

impl Phase {
    /// The phase after a look at the child, `finished` or not, at `now`.
    fn next(self, finished: bool, now: Instant) -> Self {
        match (self, finished) {
            (_, false) => Self::Working,
            (Self::Working, true) => Self::Due(now),
            (phase, true) => phase,
        }
    }
}

impl Core {
    /// Whether the thread tells its parent when it finishes, if it has one.
    fn reports_to_parent(&self, thread: &Thread) -> bool {
        thread.parent.is_some()
            && thread.report_to_parent.unwrap_or_else(|| self.settings.reports_children())
    }

    /// The parent gave the thread work: tell the parent once it is finished.
    pub(super) fn follow_child(&mut self, child: &ThreadId) {
        if self.supervisor.thread(child).is_some_and(|thread| self.reports_to_parent(thread)) {
            self.child_reports.followed.insert(child.clone(), Phase::Working);
        }
    }

    /// A `thread.wait` answer told whoever waited where the thread stands.
    pub(super) fn child_reported(&mut self, child: &ThreadId, state: ThreadState) {
        if !self.child_reports.followed.contains_key(child) || !self.is_finished(child) {
            return;
        }
        if state == ThreadState::Waiting {
            self.child_reports.followed.insert(child.clone(), Phase::Told);
        } else {
            self.child_reports.followed.remove(child);
        }
    }

    /// Look at the children being followed and tell each parent whose children
    /// finished, once it is settled and the others had a moment to finish too.
    pub(super) fn report_children(&mut self) {
        if self.child_reports.followed.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut due: HashMap<ThreadId, Vec<(ThreadId, Instant)>> = HashMap::new();
        let followed: Vec<(ThreadId, Phase)> =
            self.child_reports.followed.iter().map(|(id, phase)| (id.clone(), *phase)).collect();
        for (child, phase) in followed {
            let thread = self.supervisor.thread(&child);
            let Some(parent) = thread.and_then(|thread| thread.parent.clone()) else {
                self.child_reports.followed.remove(&child);
                continue;
            };
            let phase = phase.next(self.is_finished(&child), now);
            self.child_reports.followed.insert(child.clone(), phase);
            if let Phase::Due(since) = phase {
                due.entry(parent).or_default().push((child, since));
            }
        }

        let mut next_look: Option<Instant> = None;
        for (parent, children) in due {
            if self.check_open(&parent).is_err() {
                for (child, _) in &children {
                    self.child_reports.followed.remove(child);
                }
                continue;
            }
            // Whoever waits on a child hears of it from the wait.
            let children: Vec<(ThreadId, Instant)> = children
                .into_iter()
                .filter(|(child, _)| !self.waiters.iter().any(|w| w.threads.contains(child)))
                .collect();
            let Some(first) = children.iter().map(|(_, since)| *since).min() else { continue };
            // A parent at work hears once its turn is over; that is a change of its own.
            if !self.thread_state(&parent).is_some_and(ThreadState::is_settled) {
                continue;
            }
            let ready = first + GATHER;
            if ready > now {
                next_look = Some(next_look.map_or(ready, |at| at.min(ready)));
                continue;
            }
            let mut children: Vec<ThreadId> =
                children.into_iter().map(|(child, _)| child).collect();
            children.sort_by_key(|child| self.supervisor.thread(child).map(|t| t.created_at));
            self.send_child_report(&parent, &children);
        }
        if let Some(at) = next_look {
            self.look_at_reports_at(at);
        }
    }

    fn look_at_reports_at(&mut self, at: Instant) {
        if self.child_reports.wake_at.is_some_and(|set| set <= at) {
            return;
        }
        self.child_reports.wake_at = Some(at);
        let commands = self.commands.clone();
        tokio::spawn(async move {
            tokio::time::sleep_until(at.into()).await;
            // The look itself follows every command.
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                if core.child_reports.wake_at.is_some_and(|set| set <= Instant::now()) {
                    core.child_reports.wake_at = None;
                }
            })));
        });
    }

    fn send_child_report(&mut self, parent: &ThreadId, children: &[ThreadId]) {
        let mut reported = Vec::new();
        let mut text = String::new();
        for child in children {
            let (Some(state), Some(thread)) =
                (self.thread_state(child), self.supervisor.thread(child).cloned())
            else {
                continue;
            };
            let last_message = self.last_message(child);
            let index = reported.len() + 1;
            let _ = write!(text, "\n\n{index}. {}", describe(&thread, state));
            if let Some(message) = last_message.filter(|message| !message.trim().is_empty()) {
                let message = clip(message.trim().to_owned(), LAST_MESSAGE_MAX_CHARS);
                let _ =
                    write!(text, "\n   Last message:\n   > {}", message.replace('\n', "\n   > "));
            }
            reported.push((child.clone(), state));
        }
        if reported.is_empty() {
            return;
        }
        let count = match reported.len() {
            1 => "A thread you started has".to_owned(),
            n => format!("{n} threads you started have"),
        };
        let text = format!(
            "[qcc] A notification from qcc, not a message from the user: {count} finished.{text}\n\n\
             `qcc thread show <id>` reads a thread, `qcc thread changes <id>` and \
             `qcc thread diff <id>` show what it changed, `qcc thread send <id> \"…\"` gives it \
             more work."
        );
        let threads = reported.iter().map(|(child, _)| child.clone()).collect();
        let input = UserInput {
            text,
            notes: Vec::new(),
            attachments: Vec::new(),
            origin: Some(InputOrigin::ChildrenFinished { threads }),
        };
        if let Err(error) = self.send_input(parent.clone(), input, SendMode::Queue) {
            tracing::warn!(thread = %parent, %error, "cannot tell the parent its children finished");
        }
        for (child, state) in reported {
            if state == ThreadState::Waiting {
                self.child_reports.followed.insert(child, Phase::Told);
            } else {
                self.child_reports.followed.remove(&child);
            }
        }
    }
}

/// One line on a finished child: its id, title, where it stands and where its work is.
fn describe(thread: &Thread, state: ThreadState) -> String {
    let title = thread.title.as_deref().unwrap_or("untitled");
    let stands = match state {
        ThreadState::Waiting => {
            let request = thread
                .pending_interactions
                .first()
                .map(|pending| pending.request.summary())
                .unwrap_or_default();
            format!("waits for the user to answer in qcc: {request}")
        }
        ThreadState::Failed => "failed".to_owned(),
        ThreadState::Archived => "archived".to_owned(),
        ThreadState::Idle | ThreadState::Working => match thread.last_turn_status {
            Some(TurnStatus::Completed) | None => "done, last turn completed".to_owned(),
            Some(TurnStatus::Failed) => "done, last turn failed".to_owned(),
            Some(TurnStatus::Interrupted) => "done, last turn interrupted".to_owned(),
        },
    };
    let mut line = format!("{} {title:?}: {stands}", thread.id);
    if let Some(environment) = &thread.environment {
        if let Some(branch) = &environment.branch {
            let _ = write!(line, "\n   Branch {branch}, in {}", thread.cwd);
        } else {
            let _ = write!(line, "\n   Works in {}", thread.cwd);
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_child_is_due_once_it_finishes_and_until_the_parent_hears() {
        let start = Instant::now();
        let later = start + Duration::from_secs(5);
        let due = Phase::Working.next(true, start);
        assert_eq!(due, Phase::Due(start));
        // Still finished later: still due from when it finished.
        assert_eq!(due.next(true, later), Phase::Due(start));
        // Back at work before the parent heard: nothing to tell for now.
        assert_eq!(due.next(false, later), Phase::Working);
        assert_eq!(Phase::Told.next(true, later), Phase::Told);
        assert_eq!(Phase::Told.next(false, later), Phase::Working);
    }
}
