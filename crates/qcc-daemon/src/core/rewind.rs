//! Rewinding a thread to one of its turns, in place: its next session is made from
//! the session of that turn at the turn's point (as a fork's is), and with `files`
//! the files of its directory are put back from the turn's checkpoint once the files
//! as they are have been saved as a checkpoint of their own, which undoing puts back.

use std::path::Path;

use qcc_domain::{
    ChangedFile, EventPayload, History, ProviderInfo, RestoredFiles, ThreadId, TurnRecord,
    UndoableRewind, history, rewind_blocker,
};
use qcc_plugin_host::{EnvironmentRequest, Outcome, PluginError, PluginHandle, ProviderRequest};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{Empty, RewindPreview, ThreadRewindParams, ThreadRewindResult};

use super::checkpoints::CHECKPOINT_TIMEOUT;
use super::{
    Action, Command, Core, Responder, call_environment, environment_error, now_ms, thread_not_found,
};

/// What a rewind goes back to.
#[derive(Clone)]
enum Target {
    Turn { record: TurnRecord, number: u32 },
    Undo(UndoableRewind),
}

/// Where the files go back from, and who puts them back.
#[derive(Clone)]
struct FilesPlan {
    plugin: PluginHandle,
    environment: String,
    cwd: String,
    inspect: bool,
    checkpoint: String,
}

/// A rewind checked against the thread as it is.
#[derive(Clone)]
struct Plan {
    target: Target,
    /// How many ended turns come after the target.
    later_turns: u32,
    /// The files to put back: none asked for, or why they cannot be.
    files: Result<Option<FilesPlan>, String>,
    sharing: Vec<ThreadId>,
}

/// A rewind under way: the session is being released or the files put back.
pub(crate) struct PendingRewind {
    thread: ThreadId,
    plan: Plan,
    responder: Responder,
}

impl Core {
    pub(super) fn thread_rewind(&mut self, p: ThreadRewindParams, responder: Responder) {
        let plan = match self.rewind_plan(&p) {
            Ok(plan) => plan,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        if let Err(why) = &plan.files {
            return responder.reply::<Empty>(Err(RpcError::new(codes::INVALID_PARAMS, why)));
        }
        let thread = p.thread_id;
        let session = self.sessions.entry(thread.clone()).or_default();
        // Input that comes meanwhile waits in the queue for the rewound conversation.
        session.rewinding = true;
        let live = self.supervisor.engine_ref(&thread).is_some_and(|engine| engine.session_live());
        let pending = Box::new(PendingRewind { thread: thread.clone(), plan, responder });
        if live {
            // The agent goes before its files change under it.
            self.sessions.entry(thread.clone()).or_default().stopping = true;
            self.call_provider(&thread, Action::Rewind(pending), None, |thread| {
                ProviderRequest::Stop { thread }
            });
        } else {
            self.rewind_files(*pending);
        }
    }

    /// After the session was released for a rewind.
    pub(super) fn rewind_released(&mut self, pending: PendingRewind) {
        if let Ok(engine) = self.supervisor.engine(&pending.thread) {
            let now = now_ms();
            let mut events = engine.force_settle(now);
            events.extend(engine.session_released(Some("rewound".into()), now));
            self.commit(events);
        }
        if let Some(session) = self.sessions.get_mut(&pending.thread) {
            // What the old session was to hear means nothing to the next one.
            session.notes.clear();
            session.compact_after_start = false;
        }
        self.rewind_files(pending);
    }

    fn rewind_files(&mut self, pending: PendingRewind) {
        let Ok(Some(files)) = pending.plan.files.clone() else {
            return self.finish_rewind(pending, None);
        };
        let (commands, thread) = (self.commands.clone(), pending.thread.clone());
        tokio::spawn(async move {
            let result = save_and_restore(thread, files).await;
            let _ =
                commands.send(Command::RewindFilesRestored { rewind: Box::new(pending), result });
        });
    }

    pub(super) fn rewind_files_restored(
        &mut self,
        pending: PendingRewind,
        result: Result<(RestoredFiles, Vec<ChangedFile>), String>,
    ) {
        match result {
            Ok(files) => self.finish_rewind(pending, Some(files)),
            Err(error) => {
                self.rewind_done(&pending.thread);
                pending.responder.reply::<Empty>(Err(environment_error(error)));
            }
        }
    }

    fn finish_rewind(
        &mut self,
        pending: PendingRewind,
        files: Option<(RestoredFiles, Vec<ChangedFile>)>,
    ) {
        let PendingRewind { thread, plan, responder } = pending;
        let (restored, changed) = files.unzip();
        let saved = restored.as_ref().map(|files| files.saved.clone());
        let previous = self.supervisor.thread(&thread).cloned();
        let payload = match plan.target {
            Target::Turn { record, number } => EventPayload::ThreadRewound {
                turn_id: record.turn_id,
                number,
                turn_seq: record.seq,
                // Checked by the plan: a turn without them cannot be rewound to.
                provider_session: record.session.unwrap_or_default(),
                point: record.point.unwrap_or_default(),
                previous_session: previous.as_ref().and_then(|t| t.provider_session.clone()),
                previous_fork_at: previous.as_ref().and_then(|t| t.fork_at.clone()),
                files: restored,
            },
            Target::Undo(rewind) => EventPayload::RewindUndone {
                rewind_seq: rewind.seq,
                provider_session: rewind.previous_session,
                fork_at: rewind.previous_fork_at,
                files: restored,
            },
        };
        if let Ok(engine) = self.supervisor.engine(&thread) {
            let events = engine.record(payload, now_ms());
            self.commit(events);
        }
        self.rewind_done(&thread);
        let result = self.thread_result(&thread).map(|result| ThreadRewindResult {
            thread: result.thread,
            files: changed.unwrap_or_default(),
            saved,
        });
        responder.reply(result);
    }

    fn rewind_done(&mut self, thread: &ThreadId) {
        if let Some(session) = self.sessions.get_mut(thread) {
            session.rewinding = false;
        }
    }

    pub(super) fn thread_rewind_preview(&mut self, p: ThreadRewindParams, responder: Responder) {
        let plan = match self.rewind_plan(&p) {
            Ok(plan) => plan,
            Err(error) if error.code == codes::THREAD_NOT_FOUND => {
                return responder.reply::<Empty>(Err(error));
            }
            Err(error) => {
                let number = self.undoable(&p.thread_id).map(|rewind| rewind.number);
                return responder.reply(Ok(RewindPreview {
                    number: number.unwrap_or_default(),
                    later_turns: 0,
                    blocker: Some(error.message),
                    files_blocker: None,
                    files: Vec::new(),
                    checkpoint: None,
                    cwd: None,
                    sharing: Vec::new(),
                }));
            }
        };
        let number = match &plan.target {
            Target::Turn { number, .. } => *number,
            Target::Undo(rewind) => rewind.number,
        };
        let mut preview = RewindPreview {
            number,
            later_turns: plan.later_turns,
            blocker: None,
            files_blocker: plan.files.as_ref().err().cloned(),
            files: Vec::new(),
            checkpoint: None,
            cwd: None,
            sharing: plan.sharing,
        };
        let Ok(Some(files)) = plan.files else {
            return responder.reply(Ok(preview));
        };
        preview.checkpoint = Some(files.checkpoint.clone());
        preview.cwd = Some(files.cwd.clone());
        let request = EnvironmentRequest::Restore {
            thread: p.thread_id,
            cwd: files.cwd,
            inspect: files.inspect,
            checkpoint: files.checkpoint,
            dry_run: true,
        };
        tokio::spawn(async move {
            let result =
                call_environment(files.plugin, files.environment, request, CHECKPOINT_TIMEOUT)
                    .await;
            match restored(result) {
                Ok(changed) => preview.files = changed,
                Err(error) => preview.files_blocker = Some(error),
            }
            responder.reply(Ok(preview));
        });
    }

    fn undoable(&self, id: &ThreadId) -> Option<UndoableRewind> {
        self.store.events(id, 0).ok().and_then(|events| history(&events).undoable)
    }

    /// Check a rewind against the thread as it is now.
    fn rewind_plan(&self, p: &ThreadRewindParams) -> Result<Plan, RpcError> {
        let id = &p.thread_id;
        let thread = self.supervisor.thread(id).cloned().ok_or_else(|| thread_not_found(id))?;
        self.check_open(id)?;
        let busy = self
            .supervisor
            .engine_ref(id)
            .is_some_and(|engine| engine.busy() || engine.has_queued_input())
            || self.in_transition(id)
            || self.sessions.get(id).is_some_and(|session| session.rewinding);
        if busy {
            return Err(RpcError::new(
                codes::THREAD_BUSY,
                "a turn is running; stop it, or wait for it to end, before rewinding",
            ));
        }
        let events = self
            .store
            .events(id, 0)
            .map_err(|error| RpcError::new(codes::INTERNAL_ERROR, error.to_string()))?;
        let now = history(&events);
        let invalid = |message: String| RpcError::new(codes::INVALID_PARAMS, message);
        let (target, later_turns) = if p.undo {
            let rewind = now.undoable.clone().ok_or_else(|| {
                invalid(
                    "nothing to undo: the thread was not rewound, or a turn has started since"
                        .to_owned(),
                )
            })?;
            let later = now.turns.iter().filter(|turn| turn.rewound == Some(rewind.seq)).count();
            (Target::Undo(rewind), later)
        } else {
            let turn = p.turn_id.as_ref().ok_or_else(|| invalid("name the turn".to_owned()))?;
            let index = now
                .turns
                .iter()
                .position(|record| &record.turn_id == turn)
                .ok_or_else(|| invalid(format!("thread {id} has no ended turn {turn}")))?;
            let record = now.turns[index].clone();
            if let Some(why) = self.rewind_blocker(&now, &record, &thread.provider) {
                return Err(invalid(why));
            }
            let later = now.turns.len() - index - 1;
            (Target::Turn { record, number: index as u32 + 1 }, later)
        };
        let wants_files = match &target {
            Target::Turn { .. } => p.files,
            Target::Undo(rewind) => rewind.files.is_some(),
        };
        let sharing = self.sharing(id, &thread.cwd);
        let files = if wants_files { self.files_plan(id, &target, &sharing) } else { Ok(None) };
        Ok(Plan { target, later_turns: later_turns as u32, files, sharing })
    }

    pub(super) fn rewind_blocker(
        &self,
        now: &History,
        record: &TurnRecord,
        provider: &qcc_domain::ProviderId,
    ) -> Option<String> {
        let info = self.host.provider(&record.provider).map(|(_, info)| info);
        let name = info.map_or_else(|| record.provider.to_string(), |info| info.name.clone());
        let capabilities = info.map(|info: &ProviderInfo| &info.capabilities);
        rewind_blocker(now, record, provider, &name, capabilities)
    }

    /// Where the files of `target` go back from, or why they cannot.
    fn files_plan(
        &self,
        id: &ThreadId,
        target: &Target,
        sharing: &[ThreadId],
    ) -> Result<Option<FilesPlan>, String> {
        let (environment, checkpoint) = match target {
            Target::Turn { record, .. } => {
                let Some(saved) = &record.checkpoint else {
                    return Err(if record.rewound.is_none() && record.latest {
                        "the files are as this reply left them, with whatever changed since: \
                         there is no checkpoint after it to put back"
                            .to_owned()
                    } else {
                        "no checkpoint holds the files as they stood after this reply: it ended \
                         before qcc saved checkpoints, or its environment could not save one"
                            .to_owned()
                    });
                };
                (saved.environment.clone(), saved.checkpoint.clone())
            }
            Target::Undo(rewind) => {
                let Some(files) = &rewind.files else { return Ok(None) };
                (files.environment.clone(), files.saved.clone())
            }
        };
        let Some((plugin, source, cwd, inspect)) = self.checkpoint_source(id) else {
            return Err("no environment can save and put back this thread's files now (is the \
                        Checkpoints before turns setting of Git worktree off?)"
                .to_owned());
        };
        if source != environment {
            return Err(format!("the files were saved by {environment}, not {source}"));
        }
        if let Some(busy) = sharing.iter().find(|other| self.working(other)) {
            return Err(format!(
                "thread {busy} is working in this directory now; wait for it to finish"
            ));
        }
        Ok(Some(FilesPlan { plugin, environment, cwd, inspect, checkpoint }))
    }

    pub(super) fn working(&self, id: &ThreadId) -> bool {
        self.supervisor.engine_ref(id).is_some_and(|engine| engine.busy()) || self.in_transition(id)
    }

    /// Other open threads working in the same git checkout as `cwd`: they see the same
    /// files. Threads in a parent directory's repository or in another worktree do not.
    pub(super) fn sharing(&self, id: &ThreadId, cwd: &str) -> Vec<ThreadId> {
        let cwd = Path::new(cwd);
        let root = checkout_root(cwd);
        self.supervisor
            .threads()
            .filter(|other| &other.id != id && !other.archived)
            .filter(|other| checkout_root(Path::new(&other.cwd)) == root)
            .map(|other| other.id.clone())
            .collect()
    }
}

/// The root of the git checkout `path` is in: its nearest ancestor holding `.git`, a
/// directory in a repository and a file in a linked worktree. Without one, the path itself.
fn checkout_root(path: &Path) -> &Path {
    path.ancestors().find(|dir| dir.join(".git").exists()).unwrap_or(path)
}

/// Save the files as they are, then put the checkpoint back.
async fn save_and_restore(
    thread: ThreadId,
    files: FilesPlan,
) -> Result<(RestoredFiles, Vec<ChangedFile>), String> {
    let FilesPlan { plugin, environment, cwd, inspect, checkpoint } = files;
    let save = EnvironmentRequest::Checkpoint { thread: thread.clone(), cwd: cwd.clone(), inspect };
    let saved =
        match call_environment(plugin.clone(), environment.clone(), save, CHECKPOINT_TIMEOUT).await
        {
            Ok(Outcome::CheckpointSaved(saved)) => saved,
            Ok(other) => return Err(format!("{environment} answered a checkpoint with {other:?}")),
            Err(error) => {
                return Err(format!(
                    "the files as they are could not be saved first, so nothing was changed: \
                     {error}"
                ));
            }
        };
    let restore = EnvironmentRequest::Restore {
        thread,
        cwd,
        inspect,
        checkpoint: checkpoint.clone(),
        dry_run: false,
    };
    let result = call_environment(plugin, environment.clone(), restore, CHECKPOINT_TIMEOUT).await;
    let changed = restored(result)?;
    let files =
        RestoredFiles { environment, restored: checkpoint, saved, changed: changed.len() as u32 };
    Ok((files, changed))
}

fn restored(result: Result<Outcome, PluginError>) -> Result<Vec<ChangedFile>, String> {
    match result {
        Ok(Outcome::FilesRestored(files)) => Ok(files),
        Ok(other) => Err(format!("the environment answered a restore with {other:?}")),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::checkout_root;

    #[test]
    fn a_checkout_ends_at_its_own_git_entry() {
        let dir = tempfile::tempdir().unwrap();
        let outer = dir.path().join("home");
        let worktree = outer.join("tasks/x/repo");
        let inside = worktree.join("src");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(outer.join(".git")).unwrap();
        std::fs::write(worktree.join(".git"), "gitdir: elsewhere\n").unwrap();
        assert_eq!(checkout_root(&inside), worktree);
        assert_eq!(checkout_root(&worktree), worktree);
        assert_eq!(checkout_root(&outer.join("tasks")), outer);
        let bare = dir.path().join("plain");
        std::fs::create_dir(&bare).unwrap();
        assert_eq!(checkout_root(&bare), bare);
    }
}
