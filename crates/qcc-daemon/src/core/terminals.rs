//! What the threads' terminals need of the core, and what the archive needs of them.

use std::path::PathBuf;

use qcc_domain::ThreadId;
use qcc_protocol::jsonrpc::{RpcError, codes};

use super::{Command, Core, Responder, thread_not_found};

impl Core {
    /// Where the terminals of a thread start. Refused once it is on its way to the archive.
    pub(crate) fn terminal_directory(&self, id: &ThreadId) -> Result<PathBuf, RpcError> {
        let thread = self.supervisor.thread(id).ok_or_else(|| thread_not_found(id))?;
        if thread.archived || self.archiving.contains(id) {
            return Err(RpcError::new(codes::THREAD_ARCHIVED, format!("thread {id} is archived")));
        }
        Ok(PathBuf::from(&thread.cwd))
    }

    /// Why a thread cannot be archived without ending what runs in its terminals.
    pub(super) fn terminals_in_use(&self, id: &ThreadId) -> Option<RpcError> {
        let running = self.terminals.running(id);
        let programs: Vec<String> = running
            .iter()
            .map(|(number, program)| format!("{program} (terminal {number})"))
            .collect();
        (!programs.is_empty()).then(|| {
            RpcError::new(
                codes::THREAD_BUSY,
                format!(
                    "still running in the terminals of thread {id}: {}. Stop it, or archive with \
                     --stop-terminals",
                    programs.join(", ")
                ),
            )
        })
    }

    /// Close the terminals of a thread, which may be at work in its environment, and then
    /// remove that.
    pub(super) fn leave_environment(&mut self, id: ThreadId, force: bool, responder: Responder) {
        let Some(closed) = self.terminals.close_thread(&id) else {
            return self.remove_environment(id, force, responder);
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            closed.join_all().await;
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.remove_environment(id, force, responder);
            })));
        });
    }
}
