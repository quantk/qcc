//! The HTTP side of remote access. The browser app's files are served to anyone who
//! reaches the gateway; the API only over `/ws`, to a device with a valid token, given
//! as `Authorization: Bearer` or as the first message (`{"auth": "<token>"}`): a
//! browser cannot set headers on a WebSocket. No cookies, so no request a page of
//! another site makes carries any authority.

use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Body;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path as UrlPath, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use qcc_domain::is_played_mime;
use qcc_protocol::jsonrpc::{RpcError, codes};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::{oneshot, watch};

use super::auth::{self, Limiter};
use super::{KeyRing, Links};
use crate::core::{Command, open_media, read_part};

/// A WebSocket that has not said its token by then is closed.
const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
/// WebSocket close codes in the range left to applications, mirroring HTTP's.
const CLOSE_UNAUTHORIZED: u16 = 4401;
const CLOSE_TOO_MANY: u16 = 4429;
const CLOSE_GOING_AWAY: u16 = 1001;
/// How often an open WebSocket is pinged. A reverse proxy closes a connection that
/// is quiet for longer than its timeout (nginx: 60 s), and a phone that dropped off
/// the network says nothing; the pings and their pongs keep the first open and
/// reveal the second.
pub(super) const PING_EVERY: Duration = Duration::from_secs(25);

/// What an interactive mockup is run in: a page of the app whose scripts an agent writes.
const MOCKUP_PAGE: &str = "mockup.html";
/// Its scripts run in an origin that is nobody's and reach nothing: the same policy as
/// `MOCKUP_CSP` of the desktop window (`apps/desktop/electron/policy.cts`).
const MOCKUP_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; \
     style-src 'unsafe-inline'; img-src data:; font-src data:; media-src data:; \
     form-action 'none'; base-uri 'none'; sandbox allow-scripts; frame-ancestors 'self'";
/// What the policy above says nothing of: WebRTC, DNS lookups, prerendering. The app runs
/// mockups only in browsers that know this header (`src/state/mockup.ts`).
const CONNECTION_ALLOWLIST: HeaderName = HeaderName::from_static("connection-allowlist");

pub(crate) struct Gateway {
    pub(super) keys: Arc<KeyRing>,
    pub(super) links: Arc<Links>,
    pub(super) port: u16,
    pub(super) access: RwLock<Access>,
    pub(super) web_dir: Option<PathBuf>,
    pub(super) commands: UnboundedSender<Command>,
    pub(super) limiter: Mutex<Limiter>,
    pub(super) ping_every: Duration,
    pub(super) stopped: watch::Receiver<bool>,
}

/// What the user may change while the gateway listens, without opening it again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Access {
    /// Names besides IP addresses the gateway answers to.
    pub(crate) hosts: Vec<String>,
    /// Reverse proxies whose `X-Forwarded-For` names the client.
    pub(crate) trusted_proxies: Vec<IpAddr>,
}

enum Verdict {
    Device(String),
    Wrong,
    TooMany(Duration),
}

impl Gateway {
    pub(super) fn set_access(&self, access: Access) {
        *self.access.write().expect("the access settings are never poisoned") = access;
    }

    fn access(&self) -> std::sync::RwLockReadGuard<'_, Access> {
        self.access.read().expect("the access settings are never poisoned")
    }

    /// No token counts as a wrong one.
    fn verify(&self, token: Option<&str>, address: IpAddr) -> Verdict {
        let mut limiter = self.limiter.lock().expect("the limiter is never poisoned");
        let now = Instant::now();
        if let Some(wait) = limiter.blocked(address, now) {
            return Verdict::TooMany(wait);
        }
        match token.and_then(|token| self.keys.find(token)) {
            Some(device) => {
                limiter.succeeded(address);
                Verdict::Device(device)
            }
            None => {
                tracing::warn!(%address, "a remote device gave a wrong token");
                limiter.failed(address, now);
                Verdict::Wrong
            }
        }
    }

    /// Sent before any request of the connection, through the same queue, so the core
    /// knows the device of each of them.
    fn connected(&self, connection: u64, device: &str, address: IpAddr) {
        let device = device.to_owned();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let connected = move |core: &mut crate::core::Core| {
            core.remote_connected(connection, device, address, now);
        };
        let _ = self.commands.send(Command::Continue(Box::new(connected)));
    }
}

pub(crate) async fn serve(listener: tokio::net::TcpListener, gateway: Arc<Gateway>) {
    let app = Router::new()
        .route("/ws", get(websocket))
        .route("/media/{ticket}", get(media))
        .fallback(static_file)
        .layer(middleware::from_fn_with_state(gateway.clone(), guard))
        .with_state(gateway);
    let service = app.into_make_service_with_connect_info::<SocketAddr>();
    if let Err(error) = axum::serve(listener, service).await {
        tracing::error!(%error, "the remote gateway stopped");
    }
}

fn plain(status: StatusCode, message: &str) -> Response {
    (status, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], format!("{message}\n"))
        .into_response()
}

/// Every request: the gateway is still on, it is addressed by a name of this gateway
/// (DNS rebinding), and a browser's request comes from a page of this gateway.
async fn guard(State(gateway): State<Arc<Gateway>>, request: Request, next: Next) -> Response {
    if *gateway.stopped.borrow() {
        return plain(StatusCode::SERVICE_UNAVAILABLE, "remote access is off");
    }
    if let Some(refused) = refuse_request(&gateway, request.headers()) {
        return refused;
    }
    next.run(request).await
}

fn refuse_request(gateway: &Gateway, headers: &HeaderMap) -> Option<Response> {
    let host = headers.get(header::HOST).and_then(|host| host.to_str().ok()).unwrap_or_default();
    let access = gateway.access();
    if !auth::host_allowed(host, gateway.port, &access.hosts) {
        return Some(plain(
            StatusCode::MISDIRECTED_REQUEST,
            "this host name is not one qcc answers to; add it with `qcc remote enable --host`",
        ));
    }
    let origin = headers.get(header::ORIGIN)?;
    let allowed =
        origin.to_str().is_ok_and(|origin| auth::origin_allowed(origin, host, &access.hosts));
    (!allowed).then(|| plain(StatusCode::FORBIDDEN, "requests from other sites are refused"))
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    value.strip_prefix("Bearer ").map(str::trim)
}

async fn websocket(
    State(gateway): State<Arc<Gateway>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let forwarded_for = headers.get("x-forwarded-for").and_then(|value| value.to_str().ok());
    let address = auth::client_address(peer.ip(), forwarded_for, &gateway.access().trusted_proxies);
    let device = match bearer(&headers) {
        None => None,
        Some(token) => match gateway.verify(Some(token), address) {
            Verdict::Device(device) => Some(device),
            Verdict::Wrong => return plain(StatusCode::UNAUTHORIZED, "the token is not valid"),
            Verdict::TooMany(wait) => {
                let mut response = plain(StatusCode::TOO_MANY_REQUESTS, "too many wrong tokens");
                if let Ok(seconds) = HeaderValue::from_str(&wait.as_secs().max(1).to_string()) {
                    response.headers_mut().insert(header::RETRY_AFTER, seconds);
                }
                return response;
            }
        },
    };
    upgrade.on_upgrade(move |socket| connection(gateway, socket, address, device))
}

async fn close(socket: &mut WebSocket, code: u16, reason: &str) {
    let frame = CloseFrame { code, reason: reason.into() };
    let _ = socket.send(Message::Close(Some(frame))).await;
}

/// The first message, `{"auth": "<token>"}`, names the device.
async fn authenticate(
    gateway: &Gateway,
    socket: &mut WebSocket,
    address: IpAddr,
) -> Option<String> {
    let first = tokio::time::timeout(AUTH_TIMEOUT, socket.recv()).await;
    let token = match first {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|value| value.get("auth")?.as_str().map(str::to_owned)),
        _ => None,
    };
    let verdict = gateway.verify(token.as_deref(), address);
    match verdict {
        Verdict::Device(device) => Some(device),
        Verdict::Wrong => {
            close(socket, CLOSE_UNAUTHORIZED, "the token is not valid").await;
            None
        }
        Verdict::TooMany(_) => {
            close(socket, CLOSE_TOO_MANY, "too many wrong tokens; try again later").await;
            None
        }
    }
}

/// What a device may not do: pair others or turn remote access off, read secret values,
/// use terminals, and take the token of the MCP proxy, which is for programs on this
/// computer. What is typed, shown and handed out there would cross the network in the clear.
fn refuse(method: &str) -> Option<RpcError> {
    let refused = method.starts_with("remote.")
        || method.starts_with("terminal.")
        || method == "secret.reveal"
        || method == "mcp.endpoint";
    refused.then(|| {
        RpcError::new(codes::METHOD_NOT_FOUND, format!("{method} is not available remotely"))
    })
}

async fn connection(
    gateway: Arc<Gateway>,
    mut socket: WebSocket,
    address: IpAddr,
    device: Option<String>,
) {
    let device = match device {
        Some(device) => device,
        None => match authenticate(&gateway, &mut socket, address).await {
            Some(device) => device,
            None => return,
        },
    };
    let welcome = json!({ "auth": "ok", "device": device }).to_string();
    if socket.send(Message::Text(welcome.into())).await.is_err() {
        return;
    }
    let connection = crate::server::next_connection();
    gateway.connected(connection, &device, address);
    tracing::info!(%device, %address, "a remote device connected");

    let (out, mut outgoing) = unbounded_channel::<String>();
    let mut keys = gateway.keys.changed.subscribe();
    let mut stopped = gateway.stopped.clone();
    let mut ping = tokio::time::interval_at(
        tokio::time::Instant::now() + gateway.ping_every,
        gateway.ping_every,
    );
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // A ping went out and nothing came back since.
    let mut unanswered = false;
    loop {
        tokio::select! {
            message = socket.recv() => {
                // A pong or anything else: the device is there.
                unanswered = false;
                match message {
                    Some(Ok(Message::Text(text))) => {
                        let dispatched = crate::server::dispatch(
                            &text, connection, &out, &gateway.commands, None, refuse,
                        );
                        if !dispatched {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
            }
            Some(line) = outgoing.recv() => {
                if socket.send(Message::Text(line.into())).await.is_err() {
                    break;
                }
            }
            Ok(()) = keys.changed() => {
                if !gateway.keys.contains(&device) {
                    close(&mut socket, CLOSE_UNAUTHORIZED, "this device was revoked").await;
                    break;
                }
            }
            _ = stopped.changed() => {
                close(&mut socket, CLOSE_GOING_AWAY, "remote access was turned off").await;
                break;
            }
            _ = ping.tick() => {
                if unanswered {
                    tracing::info!(%device, %address, "a remote device stopped answering pings");
                    close(&mut socket, CLOSE_GOING_AWAY, "no answer to ping").await;
                    break;
                }
                if socket.send(Message::Ping(Default::default())).await.is_err() {
                    break;
                }
                unanswered = true;
            }
        }
    }
    let _ = gateway.commands.send(Command::Disconnected { connection });
    tracing::info!(%device, %address, "a remote device disconnected");
}

/// How much of a played file is read at once.
const MEDIA_PART: u32 = 256 * 1024;

/// A video or a sound behind a link of [`Links`], with byte ranges so a player can seek.
/// The file is looked up again for every request, so what is no longer readable through
/// the thread is no longer played.
async fn media(
    State(gateway): State<Arc<Gateway>>,
    UrlPath(ticket): UrlPath<String>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let not_found = || plain(StatusCode::NOT_FOUND, "not found");
    let link = gateway.links.find(&ticket, Instant::now());
    let Some(link) = link.filter(|link| gateway.keys.contains(&link.device)) else {
        return not_found();
    };
    let (root_to, root) = oneshot::channel();
    let thread_id = link.thread_id.clone();
    let ask = move |core: &mut crate::core::Core| {
        let _ = root_to.send(core.thread_root(&thread_id).ok());
    };
    let _ = gateway.commands.send(Command::Continue(Box::new(ask)));
    let Ok(Some(root)) = root.await else {
        return not_found();
    };
    let path = link.path.clone();
    let opened = tokio::task::spawn_blocking(move || open_media(&root, &path)).await;
    let Ok(Ok(media)) = opened else {
        return not_found();
    };
    if !is_played_mime(media.mime) {
        return not_found();
    }

    let range = headers.get(header::RANGE).and_then(|range| range.to_str().ok());
    let (status, start, length) = match parse_range(range, media.size) {
        ByteRange::All => (StatusCode::OK, 0, media.size),
        ByteRange::Part { start, length } => (StatusCode::PARTIAL_CONTENT, start, length),
        ByteRange::Outside => {
            let mut response = plain(StatusCode::RANGE_NOT_SATISFIABLE, "no such bytes");
            if let Ok(value) = HeaderValue::from_str(&format!("bytes */{}", media.size)) {
                response.headers_mut().insert(header::CONTENT_RANGE, value);
            }
            return response;
        }
    };
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        media_body(gateway, link.device, media.file, start, length)
    };
    let mut response = Response::new(body);
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(media.mime));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox"));
    headers.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    if status == StatusCode::PARTIAL_CONTENT {
        let range = format!("bytes {start}-{}/{}", start + length - 1, media.size);
        if let Ok(value) = HeaderValue::from_str(&range) {
            headers.insert(header::CONTENT_RANGE, value);
        }
    }
    response
}

/// The bytes as the browser takes them, stopped when the device is revoked or remote
/// access is turned off.
fn media_body(
    gateway: Arc<Gateway>,
    device: String,
    file: std::fs::File,
    start: u64,
    length: u64,
) -> Body {
    let parts = futures_util::stream::unfold(
        (gateway, device, Some(file), start, length),
        |(gateway, device, file, offset, left)| async move {
            let mut file = file?;
            if left == 0 || *gateway.stopped.borrow() || !gateway.keys.contains(&device) {
                return None;
            }
            let wanted = u32::try_from(left).map_or(MEDIA_PART, |left| left.min(MEDIA_PART));
            let read = tokio::task::spawn_blocking(move || {
                read_part(&mut file, offset, wanted).map(|bytes| (bytes, file))
            })
            .await;
            let (part, file, offset, left) = match read {
                Ok(Ok((bytes, file))) if !bytes.is_empty() => {
                    let count = bytes.len() as u64;
                    (Ok(bytes), Some(file), offset + count, left - count)
                }
                // The file got shorter: the promised length cannot be kept.
                _ => (Err(std::io::Error::other("the file changed")), None, offset, left),
            };
            Some((part, (gateway, device, file, offset, left)))
        },
    );
    Body::from_stream(parts)
}

#[derive(Debug, PartialEq, Eq)]
enum ByteRange {
    All,
    Part { start: u64, length: u64 },
    Outside,
}

/// What a `Range` header asks of a file of `size` bytes. One that is not a single range of
/// bytes asks for all of it, as HTTP allows.
fn parse_range(header: Option<&str>, size: u64) -> ByteRange {
    let Some((from, to)) =
        header.and_then(|h| h.strip_prefix("bytes=")).and_then(|r| r.split_once('-'))
    else {
        return ByteRange::All;
    };
    let number = |text: &str| {
        text.bytes().all(|b| b.is_ascii_digit()).then(|| text.parse::<u64>().ok()).flatten()
    };
    match (number(from), number(to)) {
        (None, Some(last)) if from.is_empty() => match last.min(size) {
            0 => ByteRange::Outside,
            length => ByteRange::Part { start: size - length, length },
        },
        (Some(start), end) if end.is_some() || to.is_empty() => {
            if start >= size {
                return ByteRange::Outside;
            }
            let end = end.map_or(size - 1, |end| end.min(size - 1));
            if end < start {
                ByteRange::All
            } else {
                ByteRange::Part { start, length: end - start + 1 }
            }
        }
        _ => ByteRange::All,
    }
}

async fn static_file(
    State(gateway): State<Arc<Gateway>>,
    method: Method,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return plain(StatusCode::METHOD_NOT_ALLOWED, "only GET");
    }
    let Some(dir) = &gateway.web_dir else {
        return plain(
            StatusCode::NOT_FOUND,
            "the browser app is not installed next to qccd; see `qcc remote status`",
        );
    };
    let Some(relative) = relative_path(uri.path()) else {
        return plain(StatusCode::NOT_FOUND, "not found");
    };
    let (path, body) = match read(dir, &relative).await {
        Some(found) => found,
        // Paths without an extension are the app's own routes.
        None if Path::new(&relative).extension().is_none() => match read(dir, "index.html").await {
            Some(found) => found,
            None => return plain(StatusCode::NOT_FOUND, "not found"),
        },
        None => return plain(StatusCode::NOT_FOUND, "not found"),
    };
    let host = headers.get(header::HOST).and_then(|host| host.to_str().ok()).unwrap_or_default();
    respond(&path, body, host)
}

/// The path below the app's folder, or None for one that would lead out of it or
/// that a file name the build makes never looks like.
fn relative_path(path: &str) -> Option<String> {
    let path = path.trim_start_matches('/');
    if path.is_empty() {
        return Some("index.html".into());
    }
    let allowed = |c: char| c.is_ascii_alphanumeric() || "-_.~@+/".contains(c);
    let segments_ok =
        path.split('/').all(|segment| !segment.is_empty() && !segment.starts_with('.'));
    (path.chars().all(allowed) && segments_ok).then(|| path.to_owned())
}

async fn read(dir: &Path, relative: &str) -> Option<(String, Vec<u8>)> {
    let path = dir.join(relative);
    let metadata = tokio::fs::metadata(&path).await.ok()?;
    if !metadata.is_file() {
        return None;
    }
    let body = tokio::fs::read(&path).await.ok()?;
    Some((relative.to_owned(), body))
}

fn content_type(path: &str) -> &'static str {
    let extension = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or_default();
    match extension {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn respond(path: &str, body: Vec<u8>, host: &str) -> Response {
    let kind = content_type(path);
    // Vite names what it builds by content, so those never change; the rest may.
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut response = Response::new(Body::from(body));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    if path == MOCKUP_PAGE {
        headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
        headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(MOCKUP_CSP));
        headers.insert(CONNECTION_ALLOWLIST, HeaderValue::from_static("()"));
    } else if kind.starts_with("text/html") {
        // The app's own files and its WebSocket only, as in the desktop window; the
        // host was checked by the guard, so it is safe to name.
        let csp = format!(
            "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
             style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; \
             connect-src 'self' ws://{host} wss://{host}; worker-src 'self' blob:; \
             frame-src {host}/{MOCKUP_PAGE}; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
        );
        if let Ok(csp) = HeaderValue::from_str(&csp) {
            headers.insert(header::CONTENT_SECURITY_POLICY, csp);
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_ranges_stay_inside_the_file() {
        let part = |start, length| ByteRange::Part { start, length };
        for (header, size, range) in [
            ("bytes=0-", 10, part(0, 10)),
            ("bytes=2-4", 10, part(2, 3)),
            ("bytes=9-", 10, part(9, 1)),
            ("bytes=5-500", 10, part(5, 5)),
            ("bytes=-3", 10, part(7, 3)),
            ("bytes=-30", 10, part(0, 10)),
            ("bytes=10-", 10, ByteRange::Outside),
            ("bytes=-0", 10, ByteRange::Outside),
            ("bytes=0-", 0, ByteRange::Outside),
            ("bytes=4-2", 10, ByteRange::All),
            ("bytes=0-1,4-5", 10, ByteRange::All),
            ("bytes=-", 10, ByteRange::All),
            ("bytes=a-", 10, ByteRange::All),
            ("bytes=1-a", 10, ByteRange::All),
            ("items=0-1", 10, ByteRange::All),
        ] {
            assert_eq!(parse_range(Some(header), size), range, "{header} of {size}");
        }
        assert_eq!(parse_range(None, 10), ByteRange::All);
    }

    #[test]
    fn paths_stay_inside_the_apps_folder() {
        assert_eq!(relative_path("/").as_deref(), Some("index.html"));
        assert_eq!(relative_path("/assets/index-x1.js").as_deref(), Some("assets/index-x1.js"));
        assert_eq!(relative_path("/../etc/passwd"), None);
        assert_eq!(relative_path("/assets/../../x"), None);
        assert_eq!(relative_path("/.git/config"), None);
        assert_eq!(relative_path("/a//b"), None);
        assert_eq!(relative_path("/%2e%2e/x"), None);
        assert_eq!(relative_path("/a\\b"), None);
    }

    fn header<'a>(response: &'a Response, name: &str) -> &'a str {
        response.headers().get(name).map_or("", |value| value.to_str().unwrap())
    }

    #[test]
    fn a_mockup_runs_apart_from_the_app_and_without_the_network() {
        let mockup = respond("mockup.html", Vec::new(), "10.0.0.2:7470");
        assert_eq!(header(&mockup, "content-security-policy"), MOCKUP_CSP);
        assert_eq!(header(&mockup, "connection-allowlist"), "()");
        assert_eq!(header(&mockup, "x-frame-options"), "SAMEORIGIN");
        assert!(MOCKUP_CSP.contains("sandbox allow-scripts;"));

        let app = respond("index.html", Vec::new(), "10.0.0.2:7470");
        let policy = header(&app, "content-security-policy");
        assert!(policy.contains("frame-src 10.0.0.2:7470/mockup.html;"), "{policy}");
        assert!(policy.contains("script-src 'self' 'wasm-unsafe-eval';"), "{policy}");
        assert_eq!(header(&app, "x-frame-options"), "DENY");
    }

    #[test]
    fn a_mockup_has_the_policy_it_has_in_the_desktop_window() {
        let desktop = include_str!("../../../../apps/desktop/electron/policy.cts");
        let list = desktop.split_once("export const MOCKUP_CSP = [").unwrap().1;
        let list = list.split_once(']').unwrap().0;
        let desktop: Vec<&str> = list
            .lines()
            .filter_map(|line| line.trim().strip_prefix('"')?.strip_suffix("\","))
            .collect();
        let gateway: Vec<&str> =
            MOCKUP_CSP.split("; ").filter(|each| !each.starts_with("frame-ancestors")).collect();
        assert_eq!(gateway, desktop);
    }

    mod keepalive {
        use futures_util::{SinkExt as _, StreamExt as _};
        use tokio_tungstenite::tungstenite::Message as Frame;

        use super::super::super::{KeyRing, StoredDevice, auth};
        use super::*;

        type Client = tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >;

        const PING_EVERY: Duration = Duration::from_millis(200);

        /// Keeps the test's gateway and what it talks to alive.
        struct Running {
            server: tokio::task::JoinHandle<()>,
            _stop: watch::Sender<bool>,
            _commands: tokio::sync::mpsc::UnboundedReceiver<Command>,
        }

        impl Drop for Running {
            fn drop(&mut self) {
                self.server.abort();
            }
        }

        /// A gateway that pings often, and a device connected to it.
        async fn connected() -> (Client, Running) {
            let token = auth::new_token();
            let device = qcc_protocol::methods::RemoteDevice {
                id: "d1".into(),
                name: "phone".into(),
                created_at: 0,
                last_seen_at: None,
                last_address: None,
            };
            let keys =
                KeyRing::new(&[StoredDevice { device, token_sha256: auth::token_hash(&token) }]);
            let (commands, received) = unbounded_channel();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let (stop, stopped) = watch::channel(false);
            let gateway = Gateway {
                keys: Arc::new(keys),
                links: Arc::default(),
                port: address.port(),
                access: RwLock::default(),
                web_dir: None,
                commands,
                limiter: Mutex::new(Limiter::new(Duration::from_secs(60), 10, 50)),
                ping_every: PING_EVERY,
                stopped,
            };
            let server = tokio::spawn(serve(listener, Arc::new(gateway)));
            let (mut client, _) =
                tokio_tungstenite::connect_async(format!("ws://{address}/ws")).await.unwrap();
            client.send(Frame::text(json!({ "auth": token }).to_string())).await.unwrap();
            let welcome = client.next().await.unwrap().unwrap();
            assert!(welcome.to_text().unwrap().contains("\"ok\""), "{welcome:?}");
            (client, Running { server, _stop: stop, _commands: received })
        }

        #[tokio::test]
        async fn a_device_that_answers_pings_stays_connected() {
            let (mut client, _gateway) = connected().await;
            let mut pings = 0;
            let until = tokio::time::Instant::now() + PING_EVERY * 6;
            while let Ok(frame) = tokio::time::timeout_at(until, client.next()).await {
                match frame.unwrap().unwrap() {
                    Frame::Ping(_) => pings += 1,
                    other => panic!("only pings while nothing happens: {other:?}"),
                }
            }
            assert!(pings >= 3, "{pings} pings");
        }

        #[tokio::test]
        async fn a_device_that_does_not_answer_is_closed() {
            let (mut client, _gateway) = connected().await;
            // Not reading, the client sends no pongs.
            tokio::time::sleep(PING_EVERY * 4).await;
            let mut frames = Vec::new();
            while let Some(Ok(frame)) = client.next().await {
                frames.push(frame);
            }
            let Some(Frame::Close(Some(close))) = frames.last() else {
                panic!("closed with a reason: {frames:?}");
            };
            assert_eq!(u16::from(close.code), CLOSE_GOING_AWAY);
            assert_eq!(close.reason.as_str(), "no answer to ping");
        }
    }

    #[test]
    fn devices_cannot_manage_remote_access_or_take_secrets_and_tokens() {
        assert!(refuse("remote.pair").is_some());
        assert!(refuse("secret.reveal").is_some());
        assert!(refuse("terminal.open").is_some());
        assert!(refuse("terminal.agent").is_some());
        assert!(refuse("mcp.endpoint").is_some());
        assert!(refuse("mcp.status").is_none());
        assert!(refuse("thread.list").is_none());
    }
}
