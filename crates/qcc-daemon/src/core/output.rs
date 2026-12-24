//! What running commands print, on its way to the clients that follow their thread. A
//! chatty command prints thousands of times a second; clients hear of it a few times.

use std::time::Duration;

use qcc_domain::ThreadId;
use qcc_protocol::methods::{THREAD_OUTPUT, ThreadOutputNotification};
use qcc_runtime::OutputUpdate;

use super::{Command, Core, notify};

const FLUSH_EVERY: Duration = Duration::from_millis(120);

impl Core {
    /// See that what the thread's items printed is sent on soon, all of it at once.
    pub(super) fn schedule_output(&mut self, id: &ThreadId) {
        let followed = self.subscribers.get(id).is_some_and(|followers| !followers.is_empty());
        let news = self.supervisor.engine(id).is_ok_and(|engine| engine.has_output_updates());
        // What nobody follows waits in the engine, which keeps only the end of it.
        if !followed || !news || !self.output_due.insert(id.clone()) {
            return;
        }
        let (commands, thread) = (self.commands.clone(), id.clone());
        tokio::spawn(async move {
            tokio::time::sleep(FLUSH_EVERY).await;
            let _ = commands.send(Command::FlushOutput { thread });
        });
    }

    pub(super) fn flush_output(&mut self, id: &ThreadId) {
        let Ok(engine) = self.supervisor.engine(id) else {
            return;
        };
        let updates = engine.take_output_updates();
        let Some(subscribers) = self.subscribers.get_mut(id) else {
            return;
        };
        for update in updates {
            let (item_id, text, skipped_lines) = match update {
                OutputUpdate::Append { item_id, text } => (item_id, text, None),
                OutputUpdate::Replace(live) => (live.item_id, live.text, Some(live.skipped_lines)),
            };
            subscribers.retain(|subscriber| {
                let params = ThreadOutputNotification {
                    subscription: subscriber.subscription,
                    item_id: item_id.clone(),
                    text: text.clone(),
                    skipped_lines,
                };
                notify(&subscriber.out, THREAD_OUTPUT, params)
            });
        }
    }
}
