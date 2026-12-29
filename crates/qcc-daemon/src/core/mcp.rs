//! The core's side of the qcc MCP servers: what each session gets, signing in to
//! servers that want OAuth, and what threads are told about servers not signed in.

use std::collections::BTreeMap;

use qcc_domain::{Delta, McpServer, McpServerStatus, McpState, McpTransport, ThreadId};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, MCP_AUTH_UPDATED, McpAuthUpdatedNotification, McpEndpointParams, McpEndpointResult,
    McpLoginFinishParams, McpLoginParams, McpLogoutParams, McpOAuth, McpProbeParams,
    McpProbeResult, SettingsSetParams,
};

use super::{Core, Responder, notify};
use crate::mcp::{OAuthConfig, ServerConfig};

/// Whose proxy token `mcp.endpoint` gives when no thread asks.
const CLI_SUBJECT: &str = "cli";

/// What a thread's status of a server not signed in says.
pub(super) fn sign_in_hint(name: &str) -> String {
    format!("qcc is not signed in to it: run `qcc mcp login {name}`")
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(codes::INVALID_PARAMS, message)
}

fn failed(message: String) -> RpcError {
    RpcError::new(codes::INTERNAL_ERROR, message)
}

impl Core {
    /// The qcc MCP servers a thread's session gets: those on in the settings that
    /// the thread does not keep off. One that signs in with OAuth is reached through
    /// the proxy with the thread's own proxy token, and only while qcc is signed in.
    pub(super) fn thread_mcp(&self, id: &ThreadId) -> Vec<McpServer> {
        let Some(thread) = self.supervisor.thread(id) else { return Vec::new() };
        if self.writes_prompt(thread) {
            return Vec::new();
        }
        self.settings
            .mcp_servers
            .iter()
            .filter(|(name, server)| !server.disabled && !thread.mcp_disabled.contains(name))
            .filter_map(|(name, server)| {
                if server.oauth.is_none() {
                    return Some(McpServer {
                        name: name.clone(),
                        transport: server.transport.clone(),
                    });
                }
                if !self.mcp_signed_in.contains(name) {
                    return None;
                }
                let (url, authorization) = self.mcp.endpoint(name, id.as_str())?;
                let headers = BTreeMap::from([("Authorization".to_owned(), authorization)]);
                Some(McpServer {
                    name: name.clone(),
                    transport: McpTransport::Http { url, headers },
                })
            })
            .collect()
    }

    /// Hand the proxy the HTTP servers of the settings, client secrets read.
    pub(super) fn mcp_sync(&mut self) {
        let servers = self
            .settings
            .mcp_servers
            .iter()
            .filter_map(|(name, server)| {
                let McpTransport::Http { url, headers } = &server.transport else { return None };
                let oauth = server.oauth.as_ref().map(|oauth| OAuthConfig {
                    client_id: oauth.client_id.clone(),
                    client_secret: oauth
                        .client_secret
                        .as_ref()
                        .and_then(|secret| self.secret_values.global(secret)),
                    scopes: oauth.scopes.clone(),
                    redirect_uri: oauth.redirect_uri.clone(),
                    token_auth_method: oauth.token_auth_method,
                });
                Some((
                    name.clone(),
                    ServerConfig { url: url.clone(), headers: headers.clone(), oauth },
                ))
            })
            .collect();
        self.mcp.set_servers(servers);
        self.mcp_signed_in = self.mcp.signed_in();
    }

    /// Signing in changed: sessions get or lose servers, threads are told, and the
    /// app hears.
    pub(super) fn mcp_auth_changed(&mut self) {
        let threads: Vec<ThreadId> = self
            .supervisor
            .threads()
            .filter(|thread| !thread.archived)
            .map(|thread| thread.id.clone())
            .collect();
        let before: Vec<(ThreadId, Vec<McpServer>)> =
            threads.iter().map(|id| (id.clone(), self.thread_mcp(id))).collect();
        self.mcp_signed_in = self.mcp.signed_in();
        for (id, servers) in before {
            self.mcp_changed(&id, &servers);
        }
        self.mcp_statuses_everywhere();
        let servers = self.mcp.status().servers;
        self.watchers.retain(|watcher| {
            let params = McpAuthUpdatedNotification {
                subscription: watcher.subscription,
                servers: servers.clone(),
            };
            notify(&watcher.out, MCP_AUTH_UPDATED, params)
        });
    }

    /// [`Self::mcp_statuses`] for every thread.
    pub(super) fn mcp_statuses_everywhere(&mut self) {
        let threads: Vec<ThreadId> = self
            .supervisor
            .threads()
            .filter(|thread| !thread.archived)
            .map(|thread| thread.id.clone())
            .collect();
        for id in threads {
            self.mcp_statuses(&id);
        }
    }

    /// The agent never hears of a server qcc is not signed in to, so qcc says how it
    /// stands in its place, in a thread with a session; once signed in, the agent's
    /// own word replaces it.
    pub(super) fn mcp_statuses(&mut self, id: &ThreadId) {
        if !self.supervisor.engine_ref(id).is_some_and(|engine| engine.session_live()) {
            return;
        }
        let Some(thread) = self.supervisor.thread(id) else { return };
        let waiting: Vec<&String> = self
            .settings
            .mcp_servers
            .iter()
            .filter(|(name, server)| {
                server.oauth.is_some()
                    && !server.disabled
                    && !thread.mcp_disabled.contains(name)
                    && !self.mcp_signed_in.contains(*name)
            })
            .map(|(name, _)| name)
            .collect();
        let mut deltas = Vec::new();
        for status in &thread.mcp_servers {
            let ours = status.state == McpState::NeedsAuth
                && status.error.as_deref() == Some(sign_in_hint(&status.name).as_str());
            if ours && !waiting.contains(&&status.name) {
                deltas.push(Delta::McpRemoved { name: status.name.clone() });
            }
        }
        for name in waiting {
            let status = McpServerStatus {
                name: name.clone(),
                state: McpState::NeedsAuth,
                error: Some(sign_in_hint(name)),
            };
            if !thread.mcp_servers.contains(&status) {
                deltas.push(Delta::McpStatus { server: status });
            }
        }
        self.apply_deltas(id, deltas);
    }

    pub(super) fn mcp_probe(&self, p: McpProbeParams, responder: Responder) {
        let mcp = self.mcp.clone();
        tokio::spawn(async move {
            let result = mcp.probe(&p.url, &p.headers).await;
            responder.reply(result.map(|oauth| McpProbeResult { oauth }).map_err(failed));
        });
    }

    pub(super) fn mcp_login(&mut self, p: McpLoginParams, responder: Responder) {
        let McpLoginParams { name, paste } = p;
        let Some(server) = self.settings.mcp_servers.get(&name) else {
            return responder
                .reply::<Empty>(Err(invalid(format!("there is no MCP server {name:?}"))));
        };
        if !matches!(server.transport, McpTransport::Http { .. }) {
            return responder.reply::<Empty>(Err(invalid(format!(
                "the MCP server {name} is a program: only HTTP servers sign in"
            ))));
        }
        // A server that turned out to want a token signs in from now on.
        if server.oauth.is_none() {
            let mut settings = self.settings.clone();
            if let Some(server) = settings.mcp_servers.get_mut(&name) {
                server.oauth = Some(McpOAuth::default());
            }
            if let Err(error) = self.settings_set(SettingsSetParams { settings }) {
                return responder.reply::<Empty>(Err(error));
            }
        }
        let mcp = self.mcp.clone();
        tokio::spawn(async move {
            responder.reply(mcp.login(&name, paste).await.map_err(failed));
        });
    }

    pub(super) fn mcp_login_finish(&self, p: McpLoginFinishParams, responder: Responder) {
        let mcp = self.mcp.clone();
        tokio::spawn(async move {
            let result = mcp.login_finish(&p.login_id, p.response.as_deref()).await;
            responder.reply(result.map(|()| Empty {}).map_err(failed));
        });
    }

    pub(super) fn mcp_logout(&mut self, p: McpLogoutParams) -> Result<Empty, RpcError> {
        self.mcp.logout(&p.name).map_err(invalid)?;
        Ok(Empty {})
    }

    pub(super) fn mcp_endpoint(&self, p: McpEndpointParams) -> Result<McpEndpointResult, RpcError> {
        let McpEndpointParams { name, thread_id } = p;
        let server = self
            .settings
            .mcp_servers
            .get(&name)
            .ok_or_else(|| invalid(format!("there is no MCP server {name:?}")))?;
        if !matches!(server.transport, McpTransport::Http { .. }) {
            return Err(invalid(format!("the MCP server {name} is a program, not an HTTP server")));
        }
        if server.disabled {
            return Err(invalid(format!("the MCP server {name} is turned off")));
        }
        let subject = match &thread_id {
            Some(id) => {
                self.supervisor.thread(id).ok_or_else(|| super::thread_not_found(id))?;
                id.as_str()
            }
            None => CLI_SUBJECT,
        };
        let (url, authorization) = self
            .mcp
            .endpoint(&name, subject)
            .ok_or_else(|| failed("the MCP proxy does not listen (see the daemon's log)".into()))?;
        Ok(McpEndpointResult {
            url,
            headers: BTreeMap::from([("Authorization".into(), authorization)]),
        })
    }
}
