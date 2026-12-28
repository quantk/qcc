//! `push.*` and `attention.set`: notifications to paired devices, sent by [`crate::push`].

use qcc_domain::ThreadId;
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{AttentionSetParams, Empty, PushStatusResult, PushSubscribeParams};

use super::Core;

impl Core {
    /// A subscription belongs to a paired device; the desktop app has the system's
    /// notifications.
    fn push_device(&self, connection: u64) -> Result<String, RpcError> {
        self.connection_devices.get(&connection).cloned().ok_or_else(|| {
            RpcError::new(codes::INVALID_PARAMS, "push notifications are for paired devices")
        })
    }

    pub(super) fn push_status(&mut self, connection: u64) -> Result<PushStatusResult, RpcError> {
        let device = self.push_device(connection)?;
        self.push.status(&device)
    }

    pub(super) fn push_subscribe(
        &mut self,
        connection: u64,
        p: PushSubscribeParams,
    ) -> Result<PushStatusResult, RpcError> {
        let device = self.push_device(connection)?;
        // Revoked while this was in the queue: it must not get its subscription back.
        if !self.remote.is_paired(&device) {
            return Err(RpcError::new(codes::INVALID_PARAMS, "this device was revoked"));
        }
        self.push.subscribe(&device, p)
    }

    pub(super) fn push_unsubscribe(
        &mut self,
        connection: u64,
    ) -> Result<PushStatusResult, RpcError> {
        let device = self.push_device(connection)?;
        self.push.unsubscribe(&device)
    }

    pub(super) fn attention_set(&mut self, connection: u64, p: AttentionSetParams) -> Empty {
        match p.thread_id {
            Some(thread) => self.attention.insert(connection, thread),
            None => self.attention.remove(&connection),
        };
        Empty {}
    }

    /// Nothing goes to devices while remote access is off, nor about a thread the user has
    /// before them on this computer or on any device.
    pub(super) fn push_notification(
        &mut self,
        title: &str,
        body: &str,
        thread: Option<&ThreadId>,
        quiet_when_shown: bool,
    ) {
        let shown = || self.attention.values().any(|looked_at| Some(looked_at) == thread);
        if !self.remote.is_enabled() || (quiet_when_shown && shown()) {
            return;
        }
        self.push.send(title, body, thread);
    }
}
