//! A thin proxy between the webview and qccd: it passes JSON through and never
//! interprets what the daemon knows about threads.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod editor;
mod notifications;
mod qr;
mod releases;

use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use qcc_client::{Client, ClientError};
use qcc_protocol::jsonrpc::RpcError;
use qcc_protocol::methods::{DaemonStatus, Empty};
use qcc_protocol::{PROTOCOL_VERSION, paths};
use serde::Serialize;
use serde_json::Value;
use tauri::http::{Response, StatusCode, header};
use tauri::webview::{PermissionKind, PermissionResponse};
use tauri::{AppHandle, Emitter, Manager, State};

const NOT_CONNECTED: i32 = -1;
const DAEMON_BIN_ENV: &str = "QCC_DAEMON_BIN";
const STATE_EVENT: &str = "daemon-state";
const NOTIFICATION_EVENT: &str = "daemon-notification";
const RETRY_EVERY: Duration = Duration::from_millis(500);
/// A daemon that keeps dying is not restarted in a tight loop.
const LAUNCH_EVERY: Duration = Duration::from_secs(15);
const MISMATCH_RETRY_EVERY: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum DaemonState {
    Connecting,
    Connected { socket: String },
    Disconnected { error: String },
}

struct Daemon {
    socket: PathBuf,
    client: Mutex<Option<Arc<Client>>>,
    state: Mutex<DaemonState>,
}

impl Daemon {
    fn set_state(&self, app: &AppHandle, state: DaemonState) {
        let mut current = self.state.lock().unwrap();
        if *current != state {
            *current = state.clone();
            let _ = app.emit(STATE_EVENT, state);
        }
    }
}

#[tauri::command]
async fn rpc(
    daemon: State<'_, Arc<Daemon>>,
    method: String,
    params: Value,
) -> Result<Value, RpcError> {
    let client = daemon.client.lock().unwrap().clone();
    let Some(client) = client else {
        return Err(RpcError::new(NOT_CONNECTED, "not connected to qccd"));
    };
    client.call_raw(&method, params).await.map_err(|error| match error {
        ClientError::Rpc(error) => error,
        other => RpcError::new(NOT_CONNECTED, other.to_string()),
    })
}

const PREVIEW_LIMIT: u64 = 20 * 1024 * 1024;

/// The webview cannot read files, so the composer's thumbnails come from here. Only
/// files the user picked reach this, and only images under the size limit are read.
#[tauri::command]
async fn attachment_preview(path: String) -> Option<String> {
    let path = PathBuf::from(path);
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp") {
        return None;
    }
    let read = tauri::async_runtime::spawn_blocking(move || {
        let metadata = std::fs::metadata(&path).ok()?;
        if !metadata.is_file() || metadata.len() > PREVIEW_LIMIT {
            return None;
        }
        std::fs::read(&path).ok()
    });
    let data = read.await.ok()??;
    Some(base64::engine::general_purpose::STANDARD.encode(data))
}

#[tauri::command]
async fn show_notification(
    app: AppHandle,
    title: String,
    body: String,
    thread: Option<String>,
) -> Result<(), String> {
    // Handing it to the system is a blocking call over D-Bus or the OS's API.
    tauri::async_runtime::spawn_blocking(move || notifications::show(app, &title, &body, thread))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn open_in_editor(path: String, command: Option<String>) -> Result<String, String> {
    // Blocking: finding the editor may ask a login shell, and starting it waits a moment
    // to see that it did not fail at once.
    tauri::async_runtime::spawn_blocking(move || {
        editor::open(std::path::Path::new(&path), command.as_deref())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn detect_editor() -> Option<String> {
    let found = tauri::async_runtime::spawn_blocking(editor::detect).await.ok()??;
    Some(found.display().to_string())
}

/// Hands the file or folder to the program the system associates with it (`xdg-open`,
/// `open`, `ShellExecute`). Done here rather than through the opener plugin's JavaScript
/// API, which would need a webview permission to open any path at all.
#[tauri::command]
async fn open_with_default_app(path: String) -> Result<(), String> {
    let path = std::path::PathBuf::from(path);
    if !path.is_absolute() {
        return Err(format!("{} is not an absolute path", path.display()));
    }
    tauri::async_runtime::spawn_blocking(move || {
        tauri_plugin_opener::open_path(&path, None::<&str>)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn latest_release() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(releases::latest)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
fn qr_svg(text: String) -> Result<String, String> {
    qr::svg(&text)
}

#[tauri::command]
async fn directory_exists(path: String) -> bool {
    std::path::Path::new(&path).is_dir()
}

#[tauri::command]
fn daemon_state(daemon: State<'_, Arc<Daemon>>) -> DaemonState {
    daemon.state.lock().unwrap().clone()
}

/// `qcc-plugin://<plugin>/<path>`: the plugin id is the host, so every plugin is an
/// origin of its own, isolated from the app and from other plugins.
const PLUGIN_SCHEME: &str = "qcc-plugin";
/// Only its own files, nothing from the network; the page runs in a sandboxed frame
/// whose only way out is the message bridge.
const BUNDLE_CSP: &str =
    "default-src 'self' 'unsafe-inline' data: blob:; frame-src 'none'; form-action 'none'";

fn plain(status: StatusCode, message: String) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(message.into_bytes())
        .expect("a static response is valid")
}

async fn serve_asset(daemon: &Daemon, plugin: &str, path: &str) -> Response<Vec<u8>> {
    let file = path.trim_start_matches('/');
    let client = daemon.client.lock().unwrap().clone();
    let Some(client) = client else {
        return plain(StatusCode::SERVICE_UNAVAILABLE, "not connected to qccd".into());
    };
    let params = serde_json::json!({ "plugin": plugin, "path": file });
    let asset = match client.call_raw("ui.asset", params).await {
        Ok(asset) => asset,
        Err(error) => return plain(StatusCode::NOT_FOUND, error.to_string()),
    };
    let data = asset["data"].as_str().unwrap_or_default();
    let Ok(body) = base64::engine::general_purpose::STANDARD.decode(data) else {
        return plain(StatusCode::BAD_GATEWAY, "qccd sent an unreadable file".into());
    };
    Response::builder()
        .header(
            header::CONTENT_TYPE,
            asset["content_type"].as_str().unwrap_or("application/octet-stream"),
        )
        .header(header::CONTENT_SECURITY_POLICY, BUNDLE_CSP)
        .header(header::CACHE_CONTROL, "no-store")
        .body(body)
        .unwrap_or_else(|error| plain(StatusCode::BAD_GATEWAY, error.to_string()))
}

/// Start `qccd` detached: it keeps the threads running after the app is closed.
fn launch_daemon() -> std::io::Result<()> {
    let binary = std::env::var_os(DAEMON_BIN_ENV)
        .map(PathBuf::from)
        .or_else(|| {
            let sibling = std::env::current_exe().ok()?.with_file_name("qccd");
            sibling.exists().then_some(sibling)
        })
        .unwrap_or_else(|| PathBuf::from("qccd"));
    let data_dir = paths::default_data_dir();
    std::fs::create_dir_all(&data_dir)?;
    let log =
        std::fs::OpenOptions::new().create(true).append(true).open(data_dir.join("qccd.log"))?;
    let mut child = Command::new(binary)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        // Its own process group: a Ctrl-C aimed at the app does not reach it.
        .process_group(0)
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

async fn protocol_mismatch(client: &Client) -> Option<String> {
    let status = match client.call::<DaemonStatus>(Empty {}).await {
        Ok(status) => status,
        Err(error) => return Some(format!("qccd did not say which version it is: {error}")),
    };
    (status.protocol != PROTOCOL_VERSION).then(|| {
        format!(
            "the running qccd (pid {pid}, version {version}) speaks protocol {theirs}, this app \
             needs {PROTOCOL_VERSION}. Stop it (`kill {pid}`; agents it runs are interrupted) \
             and the app starts the new one",
            pid = status.pid,
            version = status.version,
            theirs = status.protocol,
        )
    })
}

async fn keep_connected(app: AppHandle, daemon: Arc<Daemon>) {
    let mut launched: Option<Instant> = None;
    loop {
        match Client::connect_raw(&daemon.socket).await {
            Ok((client, mut notifications)) => {
                // A daemon from another build answers, but not with the methods this
                // app calls. It is not restarted from here: it may be running agents.
                if let Some(error) = protocol_mismatch(&client).await {
                    daemon.set_state(&app, DaemonState::Disconnected { error });
                    tokio::time::sleep(MISMATCH_RETRY_EVERY).await;
                    continue;
                }
                *daemon.client.lock().unwrap() = Some(client);
                let socket = daemon.socket.display().to_string();
                daemon.set_state(&app, DaemonState::Connected { socket });
                while let Some(notification) = notifications.recv().await {
                    let payload = serde_json::json!({
                        "method": notification.method,
                        "params": notification.params,
                    });
                    let _ = app.emit(NOTIFICATION_EVENT, payload);
                }
                *daemon.client.lock().unwrap() = None;
                let error = "the connection to qccd was lost".to_owned();
                daemon.set_state(&app, DaemonState::Disconnected { error });
            }
            Err(error) => {
                let mut message = error.to_string();
                if launched.is_none_or(|at| at.elapsed() >= LAUNCH_EVERY) {
                    launched = Some(Instant::now());
                    match launch_daemon() {
                        Ok(()) => message = "starting qccd".to_owned(),
                        Err(error) => message = format!("{message}; cannot start qccd: {error}"),
                    }
                }
                if launched.is_some_and(|at| at.elapsed() < Duration::from_secs(3)) {
                    daemon.set_state(&app, DaemonState::Connecting);
                } else {
                    daemon.set_state(&app, DaemonState::Disconnected { error: message });
                }
            }
        }
        tokio::time::sleep(RETRY_EVERY).await;
    }
}

/// With explicit sync on, the NVIDIA driver makes WebKitGTK's DMA-BUF renderer fail on Wayland
/// (`Error 71 (Protocol error)`, a blank window), and the usual cure, disabling that renderer,
/// moves all of WebKit's drawing to the CPU. The driver alone reads this variable, so it does
/// nothing on other GPUs. The web process inherits it from this one.
#[cfg(target_os = "linux")]
fn keep_gpu_rendering_on_nvidia() {
    const VAR: &str = "__NV_DISABLE_EXPLICIT_SYNC";
    if std::env::var_os(VAR).is_none() {
        // Called first thing in `main`, before GTK or any thread of ours exists; glib's `setenv`
        // is the safe call, as `std::env::set_var` is unsafe and the workspace forbids unsafe code.
        let _ = glib::setenv(VAR, "1", false);
    }
}

/// Voice input records in the page. WebKitGTK asks the embedder and, unanswered, refuses; it never
/// asks the user itself. Plugins' views live in iframes of another origin, which the permissions
/// policy keeps off the microphone, so only the app's own page gets it. Nothing else is granted.
fn allow_microphone<R: tauri::Runtime>(
    _: tauri::Webview<R>,
    kind: PermissionKind,
) -> PermissionResponse {
    match kind {
        PermissionKind::Microphone => PermissionResponse::Allow,
        _ => PermissionResponse::Default,
    }
}

/// `QCC_MOCK_MICROPHONE=1` in a debug build: WebKitGTK's mock capture devices, which record a
/// tone, so voice input can be tried on a virtual display without touching a real microphone.
#[cfg(all(target_os = "linux", debug_assertions))]
fn mock_microphone(app: &tauri::App) {
    if std::env::var_os("QCC_MOCK_MICROPHONE").is_none() {
        return;
    }
    let Some(window) = app.get_webview_window("main") else { return };
    let _ = window.with_webview(|webview| {
        use webkit2gtk::{SettingsExt, WebViewExt};
        if let Some(settings) = webview.inner().settings() {
            settings.set_enable_mock_capture_devices(true);
        }
    });
}

/// Out of the cgroup of the terminal or the desktop session the app was started from, so
/// that memory running out there does not take the app along. Before WebKit starts its
/// processes, which stay with the app. The daemon does the same for itself.
fn leave_the_launchers_cgroup() {
    let Some(systemd) = qcc_scope::Systemd::detect() else { return };
    // Desktops name the scope of an application this way.
    if let Err(error) = systemd.isolate_self("app-dev.qcc.desktop", "qcc") {
        eprintln!("the app stays in the cgroup it was started in: {error}");
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    keep_gpu_rendering_on_nvidia();
    leave_the_launchers_cgroup();
    let daemon = Arc::new(Daemon {
        socket: paths::default_socket(),
        client: Mutex::new(None),
        state: Mutex::new(DaemonState::Connecting),
    });
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(daemon.clone())
        .register_asynchronous_uri_scheme_protocol(PLUGIN_SCHEME, |context, request, responder| {
            let daemon = context.app_handle().state::<Arc<Daemon>>().inner().clone();
            let plugin = request.uri().host().unwrap_or_default().to_owned();
            let path = request.uri().path().to_owned();
            tauri::async_runtime::spawn(async move {
                responder.respond(serve_asset(&daemon, &plugin, &path).await);
            });
        })
        .on_permission_request(allow_microphone)
        .setup(move |app| {
            #[cfg(all(target_os = "linux", debug_assertions))]
            mock_microphone(app);
            tauri::async_runtime::spawn(keep_connected(app.handle().clone(), daemon));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            rpc,
            daemon_state,
            attachment_preview,
            show_notification,
            open_in_editor,
            detect_editor,
            directory_exists,
            open_with_default_app,
            latest_release,
            qr_svg
        ])
        .run(tauri::generate_context!())
        .expect("the qcc desktop app runs");
}
