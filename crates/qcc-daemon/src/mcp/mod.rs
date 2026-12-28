//! HTTP MCP servers through the daemon: it signs in to those that want OAuth, keeps
//! and refreshes their tokens, and proxies agents' requests to them, adding the
//! token. Agents get a URL on the loopback interface and a token of the proxy's own
//! instead of the server's URL and its token.
//!
//! The state lives behind one lock, shared by the core (which asks how signing in
//! stands, to decide what sessions get) and by the proxy's requests (which need a
//! fresh token). Tokens are kept in the secrets store under `mcp/<server>`.

mod oauth;
mod proxy;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac as _};
use qcc_protocol::methods::{
    McpAuthState, McpAuthStatus, McpLoginResult, McpStatusResult, McpTokenAuthMethod,
};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use tokio::sync::watch;
use url::{Host, Url};

use crate::secrets::Submitter;
use oauth::{AuthServer, Client, Discovery, Pkce, TokenError, Tokens};

/// A token that runs out within this is refreshed before it is used.
const REFRESH_MARGIN: Duration = Duration::from_secs(60);
/// How often tokens are looked at, to refresh those about to run out while no
/// request uses them and to notice those that ran out.
const TICK: Duration = Duration::from_secs(30);
/// Tokens that run out within this are refreshed by the tick.
const TICK_REFRESH_WITHIN: Duration = Duration::from_secs(5 * 60);
/// How long a sign-in waits for the browser to come back.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const TOKEN_PREFIX: &str = "qcc-mcp.";
/// The path the authorization server sends the browser back to.
const CALLBACK_PATH: &str = "/oauth/callback";

/// An HTTP MCP server as the settings have it, with the client secret its sign-in
/// names already read from the secrets.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ServerConfig {
    pub(crate) url: String,
    pub(crate) headers: BTreeMap<String, String>,
    pub(crate) oauth: Option<OAuthConfig>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct OAuthConfig {
    pub(crate) client_id: Option<String>,
    pub(crate) client_secret: Option<String>,
    pub(crate) scopes: Option<String>,
    pub(crate) redirect_uri: Option<String>,
    /// The method the settings fix; `None` lets qcc choose and fall back.
    pub(crate) token_auth_method: Option<McpTokenAuthMethod>,
}

/// What is stored for one server.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Credentials {
    /// The server URL they are for: a server given another URL signs in again.
    url: String,
    server: AuthServer,
    resource: String,
    client: Client,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tokens: Option<Tokens>,
    /// Why the last refresh was refused: the tokens are no good until a sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// A sign-in waiting for the browser.
struct Login {
    name: String,
    state: String,
    verifier: String,
    discovery: Discovery,
    client: Client,
    redirect_uri: String,
    /// The daemon waits for the browser: at the proxy or at `listener`.
    waits: bool,
    /// Held while the sign-in waits; dropping it closes the listener.
    listener: Option<proxy::CallbackListener>,
    started: Instant,
    /// Set once the code was taken, so a second one is refused.
    claimed: bool,
    outcome: watch::Sender<Option<Result<(), String>>>,
}

#[derive(Default)]
struct State {
    servers: BTreeMap<String, ServerConfig>,
    credentials: HashMap<String, Credentials>,
    /// Servers whose stored credentials were asked for.
    loaded: BTreeSet<String>,
    logins: HashMap<String, Login>,
    /// One refresh at a time per server: the second request waits and uses the
    /// first one's token.
    refreshing: HashMap<String, Arc<tokio::sync::Mutex<()>>>,
    /// The servers signed in when the core was last told.
    signed_in: BTreeSet<String>,
}

struct Inner {
    key: [u8; 32],
    /// Discovery and token requests: they follow redirects and time out.
    oauth_http: reqwest::Client,
    /// Agents' requests: no redirects (the agent sees them) and no overall timeout
    /// (an SSE stream stays open).
    upstream_http: reqwest::Client,
    port: Option<u16>,
    state: Mutex<State>,
    store: Submitter,
    changed: Box<dyn Fn() + Send + Sync>,
}

/// The daemon's side of HTTP MCP servers. Cheap to clone.
#[derive(Clone)]
pub(crate) struct Mcp {
    inner: Arc<Inner>,
}

/// Why the proxy has no token for a server.
#[derive(Debug)]
enum TokenProblem {
    SignedOut,
    Unavailable(String),
}

/// The addresses and port to listen on for a redirect URI on this machine: plain
/// `http` to `localhost`, `127.0.0.1` or `[::1]`. `None` for any other, which qcc
/// cannot answer (TLS, another host).
fn loopback(uri: &Url) -> Option<(Vec<IpAddr>, u16)> {
    if uri.scheme() != "http" {
        return None;
    }
    let addrs = match uri.host()? {
        Host::Domain(name) if name.eq_ignore_ascii_case("localhost") => {
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)]
        }
        Host::Ipv4(ip) if ip == Ipv4Addr::LOCALHOST => vec![IpAddr::V4(ip)],
        Host::Ipv6(ip) if ip == Ipv6Addr::LOCALHOST => vec![IpAddr::V6(ip)],
        _ => return None,
    };
    Some((addrs, uri.port_or_known_default()?))
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn store_key(name: &str) -> String {
    format!("mcp/{name}")
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    port: Option<u16>,
}

/// Listen on the loopback interface, on the port of last time if it is free: a
/// client registered by hand has its redirect URI, and with it the port, fixed.
fn bind(saved_at: &PathBuf) -> std::io::Result<std::net::TcpListener> {
    let saved: Saved = std::fs::read(saved_at)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let listener = saved
        .port
        .and_then(|port| std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok())
        .map_or_else(|| std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)), Ok)?;
    let port = listener.local_addr()?.port();
    if saved.port != Some(port) {
        let bytes = serde_json::to_vec(&Saved { port: Some(port) }).expect("the port serializes");
        if let Err(error) = std::fs::write(saved_at, bytes) {
            tracing::warn!(path = %saved_at.display(), %error, "cannot remember the MCP proxy's port");
        }
    }
    listener.set_nonblocking(true)?;
    Ok(listener)
}

/// rustls with ring for every client the daemon makes: the provider ureq already
/// brings, where aws-lc-rs would add a C build.
pub(crate) fn install_crypto() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        #[expect(deprecated, reason = "ring has no post-quantum key exchange; see above")]
        let provider = rustls::crypto::ring::default_provider();
        // Another part of the process may have chosen first; that choice stands.
        let _ = provider.install_default();
    });
}

fn http_clients() -> Result<(reqwest::Client, reqwest::Client), String> {
    install_crypto();
    let user_agent = concat!("qcc/", env!("CARGO_PKG_VERSION"));
    let oauth = reqwest::Client::builder()
        .user_agent(user_agent)
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|error| error.to_string())?;
    let upstream = reqwest::Client::builder()
        .user_agent(user_agent)
        .connect_timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| error.to_string())?;
    Ok((oauth, upstream))
}

impl Mcp {
    /// Start the proxy on the loopback interface. `changed` is called, off the
    /// core, whenever a server's sign-in changes.
    pub(crate) fn start(
        saved_at: PathBuf,
        store: Submitter,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (oauth_http, upstream_http) = match http_clients() {
            Ok(clients) => clients,
            Err(error) => {
                tracing::error!(%error, "no TLS for MCP servers; using plain defaults");
                (reqwest::Client::new(), reqwest::Client::new())
            }
        };
        let listener = match bind(&saved_at) {
            Ok(listener) => Some(listener),
            Err(error) => {
                tracing::error!(%error, "the MCP proxy cannot listen; OAuth MCP servers are left out");
                None
            }
        };
        let port =
            listener.as_ref().and_then(|listener| listener.local_addr().ok()).map(|a| a.port());
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).expect("the system has a source of randomness");
        let mcp = Self {
            inner: Arc::new(Inner {
                key,
                oauth_http,
                upstream_http,
                port,
                state: Mutex::new(State::default()),
                store,
                changed: Box::new(changed),
            }),
        };
        if let Some(listener) = listener {
            match tokio::net::TcpListener::from_std(listener) {
                Ok(listener) => {
                    tracing::info!(port, "the MCP proxy is listening");
                    tokio::spawn(proxy::serve(listener, mcp.clone()));
                }
                Err(error) => tracing::error!(%error, "the MCP proxy cannot listen"),
            }
        }
        tokio::spawn(mcp.clone().tick());
        mcp
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.state.lock().expect("the MCP state is never poisoned")
    }

    fn base_url(&self) -> Option<String> {
        self.inner.port.map(|port| format!("http://127.0.0.1:{port}"))
    }

    pub(crate) fn redirect_uri(&self) -> Option<String> {
        self.base_url().map(|base| format!("{base}{CALLBACK_PATH}"))
    }

    /// The HTTP servers of the settings. Credentials of a server that is gone or no
    /// longer signs in are forgotten; those of a new one are read from the store.
    pub(crate) fn set_servers(&self, servers: BTreeMap<String, ServerConfig>) {
        let mut state = self.state();
        // Every server signed in has been loaded: `loaded` covers `credentials`.
        let dropped: Vec<String> = state
            .loaded
            .iter()
            .filter(|name| servers.get(*name).is_none_or(|server| server.oauth.is_none()))
            .cloned()
            .collect();
        for name in &dropped {
            state.credentials.remove(name);
            state.loaded.remove(name);
            self.delete_stored(name);
        }
        let to_load: Vec<String> = servers
            .iter()
            .filter(|(name, server)| server.oauth.is_some() && !state.loaded.contains(*name))
            .map(|(name, _)| name.clone())
            .collect();
        state.loaded.extend(to_load.iter().cloned());
        // A server given another URL is no longer the one that was signed in to.
        let moved = state.servers.iter().any(|(name, old)| {
            old.oauth.is_some() && servers.get(name).is_some_and(|new| new.url != old.url)
        });
        state.servers = servers;
        drop(state);
        if !to_load.is_empty() {
            self.load(to_load);
        }
        if !dropped.is_empty() || moved {
            self.notice_changes();
        }
    }

    fn load(&self, names: Vec<String>) {
        let mcp = self.clone();
        self.inner.store.submit(Box::new(move |store| {
            let mut found = Vec::new();
            for name in names {
                match store.get(&store_key(&name)) {
                    Ok(Some(json)) => match serde_json::from_str::<Credentials>(&json) {
                        Ok(credentials) => found.push((name, credentials)),
                        Err(error) => {
                            tracing::warn!(server = %name, %error, "stored MCP credentials are not valid")
                        }
                    },
                    Ok(None) => {}
                    Err(error) => {
                        tracing::error!(server = %name, %error, "cannot read MCP credentials")
                    }
                }
            }
            let mut state = mcp.state();
            for (name, credentials) in found {
                // A sign-in that finished meanwhile is newer.
                if state.loaded.contains(&name) {
                    state.credentials.entry(name).or_insert(credentials);
                }
            }
            drop(state);
            mcp.notice_changes();
        }));
    }

    fn save(&self, name: &str, credentials: &Credentials) {
        let key = store_key(name);
        let json = serde_json::to_string(credentials).expect("credentials serialize");
        self.inner.store.submit(Box::new(move |store| {
            if let Err(error) = store.set(&key, &json) {
                tracing::error!(%key, %error, "cannot store MCP credentials");
            }
        }));
    }

    fn delete_stored(&self, name: &str) {
        let key = store_key(name);
        self.inner.store.submit(Box::new(move |store| {
            if let Err(error) = store.delete(&key) {
                tracing::error!(%key, %error, "cannot delete MCP credentials");
            }
        }));
    }

    /// Tell the core that signing in changed.
    fn notice_changes(&self) {
        let mut state = self.state();
        let now = now_ms();
        let signed_in = signed_in(&state, now);
        state.signed_in = signed_in;
        drop(state);
        (self.inner.changed)();
    }

    pub(crate) fn status(&self) -> McpStatusResult {
        let state = self.state();
        let now = now_ms();
        let servers = state
            .servers
            .iter()
            .filter(|(_, server)| server.oauth.is_some())
            .map(|(name, server)| {
                (name.clone(), status_of(server, state.credentials.get(name), now))
            })
            .collect();
        McpStatusResult { servers, redirect_uri: self.redirect_uri() }
    }

    /// The OAuth servers sessions may get: those with a token to use.
    pub(crate) fn signed_in(&self) -> BTreeSet<String> {
        signed_in(&self.state(), now_ms())
    }

    /// The proxy's URL for a server and the `Authorization` value that lets
    /// `subject` in. `None` while the proxy does not listen.
    pub(crate) fn endpoint(&self, name: &str, subject: &str) -> Option<(String, String)> {
        let base = self.base_url()?;
        Some((format!("{base}/mcp/{name}"), format!("Bearer {}", self.proxy_token(subject))))
    }

    fn mac(&self, subject: &str) -> Hmac<Sha256> {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.inner.key).expect("HMAC takes any key length");
        mac.update(subject.as_bytes());
        mac
    }

    /// A token for one caller (a thread, the CLI), checked without keeping a list:
    /// the caller's name and a MAC of it under a key that lives as long as the daemon.
    fn proxy_token(&self, subject: &str) -> String {
        let tag = URL_SAFE_NO_PAD.encode(self.mac(subject).finalize().into_bytes());
        format!("{TOKEN_PREFIX}{subject}.{tag}")
    }

    fn admits(&self, token: &str) -> bool {
        let Some((subject, tag)) =
            token.strip_prefix(TOKEN_PREFIX).and_then(|rest| rest.rsplit_once('.'))
        else {
            return false;
        };
        let Ok(tag) = URL_SAFE_NO_PAD.decode(tag) else { return false };
        self.mac(subject).verify_slice(&tag).is_ok()
    }

    fn server(&self, name: &str) -> Option<ServerConfig> {
        self.state().servers.get(name).cloned()
    }

    /// The method the settings fix for a server's token requests, if they do.
    fn token_auth_method(&self, name: &str) -> Option<McpTokenAuthMethod> {
        self.state().servers.get(name)?.oauth.as_ref()?.token_auth_method
    }

    /// Whether an HTTP server wants OAuth.
    pub(crate) async fn probe(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<bool, String> {
        Ok(oauth::probe(&self.inner.oauth_http, url, headers).await?.is_some())
    }

    /// Begin signing in: discovery, a client, the page to open. With `paste` the
    /// user pastes where the browser ended and nothing listens for it.
    pub(crate) async fn login(&self, name: &str, paste: bool) -> Result<McpLoginResult, String> {
        let server =
            self.server(name).ok_or_else(|| format!("there is no HTTP MCP server {name:?}"))?;
        let config = server.oauth.clone().unwrap_or_default();
        let own = self.redirect_uri();
        let redirect_uri = match (&config.redirect_uri, &own) {
            (Some(uri), _) => uri.clone(),
            (None, Some(own)) => own.clone(),
            (None, None) => {
                return Err("the daemon does not listen for the browser (see its log)".into());
            }
        };
        let login_id = oauth::random_text(16);
        // An unfinished sign-in to the same server gives way, and with it its
        // listener and port.
        let replaced: Vec<String> = (self.state().logins.iter())
            .filter(|(_, login)| login.name == name)
            .map(|(id, _)| id.clone())
            .collect();
        for id in replaced {
            let replaced = format!("a newer sign-in to {name} replaced this one");
            if let Some(listener) = self.finish(&id, Err(replaced)) {
                listener.close().await;
            }
        }
        self.state().logins.retain(|_, login| login.started.elapsed() < LOGIN_TIMEOUT);
        let listener = if paste || Some(&redirect_uri) == own.as_ref() {
            None
        } else {
            let uri = Url::parse(&redirect_uri).map_err(|error| {
                format!("the redirect URI {redirect_uri} is not a URL: {error}")
            })?;
            match loopback(&uri) {
                Some((addrs, port)) => Some(
                    proxy::CallbackListener::bind(&addrs, port, uri.path(), self, &login_id)
                        .await
                        .map_err(|error| cannot_listen(name, &redirect_uri, port, &error))?,
                ),
                None => None,
            }
        };
        let waits = !paste && (listener.is_some() || Some(&redirect_uri) == own.as_ref());
        let discovery =
            oauth::discover(&self.inner.oauth_http, &server.url, &server.headers).await?;
        let scope = config.scopes.clone().or_else(|| discovery.scope.clone());
        let client = match &config.client_id {
            Some(id) => {
                // The way the server took this client last time, for the same secret.
                let auth_method = self.state().credentials.get(name).and_then(|known| {
                    (known.client.id == *id && known.client.secret == config.client_secret)
                        .then(|| known.client.auth_method.clone())
                        .flatten()
                });
                Client {
                    id: id.clone(),
                    secret: config.client_secret.clone(),
                    auth_method,
                    registered_for: None,
                }
            }
            None => {
                let known = self
                    .state()
                    .credentials
                    .get(name)
                    .map(|c| (c.client.clone(), c.server.clone()));
                match known {
                    Some((client, known_server))
                        if client.registered_for.as_deref() == Some(redirect_uri.as_str())
                            && known_server.registration_endpoint
                                == discovery.server.registration_endpoint =>
                    {
                        client
                    }
                    _ => {
                        oauth::register(
                            &self.inner.oauth_http,
                            &discovery.server,
                            &redirect_uri,
                            scope.as_deref(),
                        )
                        .await?
                    }
                }
            }
        };
        let pkce = Pkce::new();
        let state_param = oauth::random_text(24);
        let authorization_url = oauth::AuthorizationRequest {
            server: &discovery.server,
            client_id: &client.id,
            redirect_uri: &redirect_uri,
            challenge: &pkce.challenge,
            state: &state_param,
            scope: scope.as_deref(),
            resource: &discovery.resource,
        }
        .url()?;
        let (outcome, _) = watch::channel(None);
        let mut state = self.state();
        state.logins.insert(
            login_id.clone(),
            Login {
                name: name.to_owned(),
                state: state_param,
                verifier: pkce.verifier,
                discovery,
                client,
                redirect_uri: redirect_uri.clone(),
                waits,
                listener,
                started: Instant::now(),
                claimed: false,
                outcome,
            },
        );
        Ok(McpLoginResult { login_id, authorization_url, redirect_uri, listening: waits })
    }

    /// Finish a sign-in with what the user pasted, or wait for the browser.
    pub(crate) async fn login_finish(
        &self,
        login_id: &str,
        response: Option<&str>,
    ) -> Result<(), String> {
        match response {
            Some(pasted) => {
                let (code, state) = oauth::pasted_code(pasted)?;
                self.complete(login_id, state.as_deref(), &code).await
            }
            None => {
                let mut outcome = {
                    let state = self.state();
                    let login = state.logins.get(login_id).ok_or("there is no such sign-in")?;
                    if !login.waits {
                        return Err(format!(
                            "nothing waits for the browser at {}: paste the address it ends on",
                            login.redirect_uri
                        ));
                    }
                    login.outcome.subscribe()
                };
                let finished =
                    tokio::time::timeout(LOGIN_TIMEOUT, outcome.wait_for(Option::is_some)).await;
                match finished {
                    Ok(Ok(result)) => result.clone().expect("waited for an outcome"),
                    Ok(Err(_)) => Err("the sign-in was dropped".into()),
                    Err(_) => {
                        let error = "the browser did not come back in time".to_owned();
                        self.finish(login_id, Err(error.clone()));
                        Err(error)
                    }
                }
            }
        }
    }

    /// The browser came back with `state` and `code` (or an error). A listener of
    /// one sign-in passes its id as `only`: it takes no other.
    async fn callback(
        &self,
        state: &str,
        code: Result<&str, String>,
        only: Option<&str>,
    ) -> Result<String, String> {
        let found = self
            .state()
            .logins
            .iter()
            .find(|(id, login)| login.state == state && only.is_none_or(|only| only == *id))
            .map(|(id, login)| (id.clone(), login.name.clone()));
        let Some((login_id, name)) = found else {
            return Err("this sign-in is not one qcc started, or it was finished already".into());
        };
        match code {
            Ok(code) => self.complete(&login_id, Some(state), code).await.map(|()| name),
            Err(error) => {
                self.finish(&login_id, Err(error.clone()));
                Err(error)
            }
        }
    }

    async fn complete(
        &self,
        login_id: &str,
        state: Option<&str>,
        code: &str,
    ) -> Result<(), String> {
        let (name, server, mut client, grant_parts) = {
            let mut guard = self.state();
            let login = guard.logins.get_mut(login_id).ok_or("there is no such sign-in")?;
            if state.is_some_and(|state| state != login.state) {
                return Err("the response is for another sign-in (its state differs)".into());
            }
            if login.claimed {
                return Err("this sign-in was finished already".into());
            }
            login.claimed = true;
            (
                login.name.clone(),
                login.discovery.server.clone(),
                login.client.clone(),
                (
                    login.verifier.clone(),
                    login.redirect_uri.clone(),
                    login.discovery.resource.clone(),
                ),
            )
        };
        let (verifier, redirect_uri, resource) = grant_parts;
        let grant = oauth::CodeGrant {
            code,
            verifier: &verifier,
            redirect_uri: &redirect_uri,
            resource: &resource,
        };
        let fixed = self.token_auth_method(&name);
        let result =
            oauth::exchange(&self.inner.oauth_http, &server, &mut client, fixed, grant, now_ms())
                .await;
        let result = match result {
            Ok(tokens) => {
                let url = self.server(&name).map(|server| server.url).unwrap_or_default();
                let credentials = Credentials {
                    url,
                    server,
                    resource,
                    client,
                    tokens: Some(tokens),
                    error: None,
                };
                self.save(&name, &credentials);
                let stored = self.inner.store.settled();
                {
                    let mut state = self.state();
                    state.loaded.insert(name.clone());
                    state.credentials.insert(name.clone(), credentials);
                }
                tracing::info!(server = %name, "signed in to an MCP server");
                self.notice_changes();
                // Whoever hears of success may restart the daemon at once.
                let _ = stored.await;
                Ok(())
            }
            Err(error) => Err(error.to_string()),
        };
        self.finish(login_id, result.clone());
        result
    }

    /// End a sign-in with `result`; its listener, if any, is the caller's to close
    /// or drop.
    fn finish(
        &self,
        login_id: &str,
        result: Result<(), String>,
    ) -> Option<proxy::CallbackListener> {
        let login = self.state().logins.remove(login_id)?;
        login.outcome.send_replace(Some(result));
        login.listener
    }

    /// Forget a server's tokens; its client registration is kept for next time.
    pub(crate) fn logout(&self, name: &str) -> Result<(), String> {
        let mut state = self.state();
        if !state.servers.contains_key(name) {
            return Err(format!("there is no HTTP MCP server {name:?}"));
        }
        if let Some(credentials) = state.credentials.get_mut(name) {
            credentials.tokens = None;
            credentials.error = None;
            let credentials = credentials.clone();
            drop(state);
            self.save(name, &credentials);
        } else {
            drop(state);
        }
        self.notice_changes();
        Ok(())
    }

    /// The access token for a server, refreshed first if it runs out soon, or if
    /// it is still `stale`, a token the server refused. `None` for a server that
    /// does not sign in.
    async fn access_token(
        &self,
        name: &str,
        stale: Option<&str>,
    ) -> Result<Option<String>, TokenProblem> {
        // `Some(token)`: use it; `None`: refresh first.
        let usable = |state: &State| -> Result<Option<Option<String>>, TokenProblem> {
            let Some(server) = state.servers.get(name) else { return Err(TokenProblem::SignedOut) };
            if server.oauth.is_none() {
                return Ok(Some(None));
            }
            let credentials = state.credentials.get(name).filter(|c| c.url == server.url);
            let Some(Credentials { tokens: Some(tokens), error: None, .. }) = credentials else {
                return Err(TokenProblem::SignedOut);
            };
            let refused = stale == Some(tokens.access.as_str());
            let due = tokens
                .expires_at
                .is_some_and(|at| at <= now_ms() + REFRESH_MARGIN.as_millis() as u64);
            match (refused || due, tokens.refresh.is_some()) {
                (false, _) => Ok(Some(Some(tokens.access.clone()))),
                (true, true) => Ok(None),
                (true, false) if refused => Err(TokenProblem::SignedOut),
                // Nothing to refresh with: the token serves until it runs out.
                (true, false) => Ok(Some(Some(tokens.access.clone()))),
            }
        };
        let lock = {
            let mut state = self.state();
            if let Some(token) = usable(&state)? {
                return Ok(token);
            }
            state.refreshing.entry(name.to_owned()).or_default().clone()
        };
        let _refreshing = lock.lock().await;
        // Another request may have refreshed while this one waited.
        let fixed = self.token_auth_method(name);
        let (server, mut client, refresh_token, resource) = {
            let state = self.state();
            if let Some(token) = usable(&state)? {
                return Ok(token);
            }
            let credentials = state.credentials.get(name).ok_or(TokenProblem::SignedOut)?;
            let tokens = credentials.tokens.as_ref().ok_or(TokenProblem::SignedOut)?;
            (
                credentials.server.clone(),
                credentials.client.clone(),
                tokens.refresh.clone().ok_or(TokenProblem::SignedOut)?,
                credentials.resource.clone(),
            )
        };
        let result = oauth::refresh(
            &self.inner.oauth_http,
            &server,
            &mut client,
            fixed,
            &refresh_token,
            &resource,
            now_ms(),
        )
        .await;
        let mut state = self.state();
        let Some(credentials) = state.credentials.get_mut(name) else {
            return Err(TokenProblem::SignedOut);
        };
        match result {
            Ok(tokens) => {
                let access = tokens.access.clone();
                credentials.tokens = Some(tokens);
                credentials.client.auth_method = client.auth_method;
                credentials.error = None;
                let credentials = credentials.clone();
                drop(state);
                self.save(name, &credentials);
                tracing::info!(server = name, "refreshed the token of an MCP server");
                self.notice_changes();
                Ok(Some(access))
            }
            Err(TokenError::Rejected(error)) => {
                tracing::warn!(server = name, %error, "the token of an MCP server cannot be refreshed");
                credentials.error = Some(error);
                let credentials = credentials.clone();
                drop(state);
                self.save(name, &credentials);
                self.notice_changes();
                Err(TokenProblem::SignedOut)
            }
            Err(TokenError::Unavailable(error)) => Err(TokenProblem::Unavailable(error)),
        }
    }

    /// Refresh tokens before they run out, and tell the core about those that ran out.
    async fn tick(self) {
        let mut interval = tokio::time::interval(TICK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            let now = now_ms();
            let (due, changed) = {
                let state = self.state();
                let soon = now + TICK_REFRESH_WITHIN.as_millis() as u64;
                let due: Vec<String> = state
                    .credentials
                    .iter()
                    .filter(|(_, credentials)| credentials.error.is_none())
                    .filter_map(|(name, credentials)| {
                        let tokens = credentials.tokens.as_ref()?;
                        let expiring = tokens.expires_at.is_some_and(|at| at <= soon);
                        (expiring && tokens.refresh.is_some()).then(|| name.clone())
                    })
                    .collect();
                (due, signed_in(&state, now) != state.signed_in)
            };
            for name in due {
                // Within the margin a request would refresh it; this comes earlier.
                let current = self.current_access(&name);
                let _ = self.access_token(&name, current.as_deref()).await;
            }
            if changed {
                self.notice_changes();
            }
        }
    }

    fn current_access(&self, name: &str) -> Option<String> {
        let state = self.state();
        Some(state.credentials.get(name)?.tokens.as_ref()?.access.clone())
    }
}

fn cannot_listen(name: &str, redirect_uri: &str, port: u16, error: &std::io::Error) -> String {
    let instead = format!("or sign in by pasting the address (`qcc mcp login {name} --paste`)");
    if error.kind() == std::io::ErrorKind::AddrInUse {
        format!(
            "cannot wait for the browser at {redirect_uri}: port {port} is in use by another \
             program; free it, {instead}"
        )
    } else {
        format!("cannot wait for the browser at {redirect_uri}: {error}; {instead}")
    }
}

fn status_of(server: &ServerConfig, credentials: Option<&Credentials>, now: u64) -> McpAuthStatus {
    let signed_out = |error: Option<String>| McpAuthStatus {
        state: McpAuthState::SignedOut,
        expires_at: None,
        error,
    };
    let Some(credentials) = credentials.filter(|c| c.url == server.url) else {
        return signed_out(None);
    };
    let Some(tokens) = &credentials.tokens else { return signed_out(None) };
    let ran_out = tokens.refresh.is_none() && tokens.expires_at.is_some_and(|at| at <= now);
    let state = if credentials.error.is_some() || ran_out {
        McpAuthState::Expired
    } else {
        McpAuthState::SignedIn
    };
    McpAuthStatus { state, expires_at: tokens.expires_at, error: credentials.error.clone() }
}

fn signed_in(state: &State, now: u64) -> BTreeSet<String> {
    state
        .servers
        .iter()
        .filter(|(_, server)| server.oauth.is_some())
        .filter(|(name, server)| {
            status_of(server, state.credentials.get(*name), now).state == McpAuthState::SignedIn
        })
        .map(|(name, _)| name.clone())
        .collect()
}

#[cfg(test)]
mod tests;
