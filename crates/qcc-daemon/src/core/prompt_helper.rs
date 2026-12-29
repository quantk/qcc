//! The agent that writes the prompt of the pre-review with the user. It is a hidden
//! thread in an empty directory of qcc's own: it sees nobody's code and can do nothing but
//! answer. What it writes goes to the client; the settings are the user's to change.

use std::path::Path;
use std::time::Duration;

use qcc_domain::{Thread, ThreadId};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, ReviewEndPromptParams, ReviewWritePromptParams, ThreadResult, ThreadSpawnParams,
};

use super::threads::SpawnOrigin;
use super::{Command, Core, Responder, environment_error, now_ms, thread_not_found};

/// A client ends its thread itself. One that was closed, or lost its connection, did not:
/// the thread goes once its agent has had nothing to do for so long.
const LEFT_AFTER: Duration = Duration::from_secs(60 * 60);

/// How long a session that is just starting is waited for to end it, and how often it is
/// looked at.
const END_PATIENCE: Duration = Duration::from_secs(30);
const END_LOOK: Duration = Duration::from_millis(200);

impl Core {
    /// Told by its directory, which no other thread is made in.
    pub(super) fn writes_prompt(&self, thread: &Thread) -> bool {
        thread.hidden && Path::new(&thread.cwd) == self.config.prompt_helper_dir()
    }

    pub(super) fn review_write_prompt(
        &mut self,
        p: ReviewWritePromptParams,
    ) -> Result<ThreadResult, RpcError> {
        if p.text.trim().is_empty() {
            return Err(RpcError::new(codes::INVALID_PARAMS, "there is nothing to write from"));
        }
        let permission_mode = self.permission_modes(&p.provider)?.into_iter().min();
        let dir = self.config.prompt_helper_dir();
        std::fs::create_dir_all(&dir).map_err(|error| {
            environment_error(format!("cannot make the directory {}: {error}", dir.display()))
        })?;
        let params = ThreadSpawnParams {
            provider: p.provider,
            cwd: dir.display().to_string(),
            environment: None,
            base: None,
            environment_dir: None,
            branch: None,
            reuse_branch: false,
            prompt: Some(p.text),
            attachments: Vec::new(),
            model: p.model,
            effort: p.effort,
            parent: None,
            project: None,
            permission_mode,
            skills_enabled: Vec::new(),
            skills_disabled: Vec::new(),
            started_by: None,
            hidden: true,
            report_to_parent: None,
        };
        let started = self.spawn_thread(params, SpawnOrigin::PromptHelper)?;
        self.end_prompt_when_left(started.thread.id.clone(), LEFT_AFTER);
        Ok(started)
    }

    pub(super) fn review_end_prompt(&mut self, p: ReviewEndPromptParams, responder: Responder) {
        let thread = self.supervisor.thread(&p.thread_id);
        match thread {
            None => responder.reply::<Empty>(Err(thread_not_found(&p.thread_id))),
            Some(thread) if !self.writes_prompt(thread) => {
                responder.reply::<Empty>(Err(RpcError::new(
                    codes::INVALID_PARAMS,
                    format!("thread {} does not write the prompt of reviews", p.thread_id),
                )));
            }
            Some(_) => self.end_prompt(p.thread_id, END_PATIENCE, responder),
        }
    }

    /// Archives the thread, its agent stopped. A session cannot be stopped while it starts,
    /// which is waited out.
    fn end_prompt(&mut self, id: ThreadId, patience: Duration, responder: Responder) {
        let archived = self.supervisor.thread(&id).is_none_or(|thread| thread.archived);
        if archived || self.archiving.contains(&id) {
            return responder.reply(Ok(Empty {}));
        }
        if !self.in_transition(&id) || patience.is_zero() {
            let (archive, done) = Responder::internal();
            self.archive_working(&id, archive);
            tokio::spawn(async move {
                responder.reply(match done.await {
                    Ok(result) => result.map(|_| Empty {}),
                    Err(_) => Err(RpcError::new(codes::INTERNAL_ERROR, "qcc is stopping")),
                });
            });
            return;
        }
        let commands = self.commands.clone();
        tokio::spawn(async move {
            tokio::time::sleep(END_LOOK).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.end_prompt(id, patience.saturating_sub(END_LOOK), responder);
            })));
        });
    }

    fn end_prompt_when_left(&self, id: ThreadId, after: Duration) {
        let commands = self.commands.clone();
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                let Some(thread) = core.supervisor.thread(&id).filter(|t| !t.archived) else {
                    return;
                };
                let last = thread.last_turn_at.unwrap_or(thread.created_at);
                let idle = Duration::from_millis(now_ms().saturating_sub(last));
                if !core.working(&id) && idle >= LEFT_AFTER {
                    core.end_prompt(id, END_PATIENCE, Responder::internal().0);
                } else {
                    let rest = LEFT_AFTER.saturating_sub(idle).max(Duration::from_secs(60));
                    core.end_prompt_when_left(id, rest);
                }
            })));
        });
    }

    /// Those the daemon was stopped under: nobody waits for their answer any more.
    pub(super) fn end_left_prompts(&mut self) {
        let left = self.supervisor.threads().filter(|t| !t.archived && self.writes_prompt(t));
        let left: Vec<ThreadId> = left.map(|thread| thread.id.clone()).collect();
        for id in left {
            self.end_prompt(id, END_PATIENCE, Responder::internal().0);
        }
    }
}
