//! `remote.*`: the network gateway, run by [`crate::remote`].

use std::net::IpAddr;

use qcc_protocol::Method;
use qcc_protocol::jsonrpc::RpcError;
use qcc_protocol::methods::{
    RemoteDisable, RemoteEnable, RemotePair, RemoteRevoke, RemoteRevokeParams, RemoteStatus,
    RemoteStatusResult,
};
use serde_json::Value;

use super::{Core, Responder, now_ms, params};

impl Core {
    /// Answers a `remote.*` method, or hands the responder back for one it does not know.
    pub(super) fn remote_rpc(
        &mut self,
        method: &str,
        raw: Value,
        responder: Responder,
    ) -> Option<Responder> {
        match method {
            RemoteStatus::NAME => {
                let result = params::<RemoteStatus>(raw).map(|_| self.remote.status());
                responder.reply(result);
            }
            RemoteEnable::NAME => match params::<RemoteEnable>(raw) {
                Ok(params) => {
                    let reply = Box::new(move |result| responder.reply(result));
                    self.remote.enable(params, reply);
                }
                Err(error) => responder.reply::<()>(Err(error)),
            },
            RemoteDisable::NAME => {
                let result = params::<RemoteDisable>(raw).and_then(|_| self.remote.disable());
                responder.reply(result);
            }
            RemotePair::NAME => {
                let result: Result<_, RpcError> =
                    params::<RemotePair>(raw).and_then(|p| self.remote.pair(p, now_ms()));
                responder.reply(result);
            }
            RemoteRevoke::NAME => {
                let result = params::<RemoteRevoke>(raw).and_then(|p| self.remote_revoke(p));
                responder.reply(result);
            }
            _ => return Some(responder),
        }
        None
    }

    fn remote_revoke(&mut self, p: RemoteRevokeParams) -> Result<RemoteStatusResult, RpcError> {
        let id = self.remote.device(&p.device)?.id.clone();
        let status = self.remote.revoke(RemoteRevokeParams { device: id.clone() })?;
        self.desktop_forget(&id);
        if let Err(error) = self.push.forget(&id) {
            tracing::warn!(device = %id, error = error.message, "cannot save that a revoked device gets no notifications");
        }
        Ok(status)
    }

    pub(crate) fn remote_connected(
        &mut self,
        connection: u64,
        device: String,
        address: IpAddr,
        now: u64,
    ) {
        self.remote.seen(&device, address, now);
        self.connection_devices.insert(connection, device);
    }

    pub(crate) fn remote_rebound(&mut self, rebind: crate::remote::Rebind) {
        self.remote.rebound(rebind);
    }

    pub(crate) fn remote_retry(&mut self, generation: u64) {
        self.remote.retry(generation);
    }
}
