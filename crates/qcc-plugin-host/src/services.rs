//! The outside world as a plugin sees it. Storage and processes are traits, and
//! deltas, `threads` calls and crashes go to closures, so tests and the
//! conformance kit can substitute a scripted world.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use qcc_domain::{Delta, ThreadId};
use qcc_scope::{Scope, Systemd, gate};

use crate::api::{Notification, ThreadsAnswer, ThreadsCall, TranscriptionNews};
use crate::output_files::OutputFiles;

/// Receives the deltas a plugin emits: `(plugin id, thread, deltas)`.
pub type DeltaSink = Arc<dyn Fn(&str, ThreadId, Vec<Delta>) + Send + Sync>;

/// Told when a plugin traps: `(plugin id, message)`. The plugin handles nothing after.
pub type CrashSink = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// Carries out what a plugin asks of threads: `(plugin id, call)`. Called on the
/// plugin's own thread, which waits for the answer.
pub type ThreadsBackend =
    Arc<dyn Fn(&str, ThreadsCall) -> Result<ThreadsAnswer, String> + Send + Sync>;

/// Shows the user what a plugin asks to: `(plugin id, notification)`.
pub type NotificationSink = Arc<dyn Fn(&str, Notification) + Send + Sync>;

/// Hears what a plugin tells of its recognizers: `(plugin id, news)`.
pub type TranscriptionSink = Arc<dyn Fn(&str, TranscriptionNews) + Send + Sync>;

pub struct Services {
    pub deltas: DeltaSink,
    pub kv: Box<dyn KvStore>,
    pub processes: Arc<dyn ProcessBackend>,
    pub http: Arc<dyn HttpBackend>,
    pub threads: ThreadsBackend,
    pub output_files: OutputFiles,
    pub notifications: NotificationSink,
    pub transcription: TranscriptionSink,
    pub on_crash: CrashSink,
}

impl Services {
    /// Deltas go to `deltas`; the key-value store lives in memory, processes are real.
    pub fn new(deltas: DeltaSink) -> Self {
        Self {
            deltas,
            kv: Box::new(MemoryKv::default()),
            processes: Arc::new(OsProcesses::default()),
            http: Arc::new(OsHttp::default()),
            threads: Arc::new(|_, _| Err("no daemon is attached to answer for threads".into())),
            output_files: OutputFiles::default(),
            // Nobody to show them to.
            notifications: Arc::new(|_, _| {}),
            transcription: Arc::new(|_, _| {}),
            on_crash: Arc::new(|_, _| {}),
        }
    }
}

pub const KV_MAX_KEY_BYTES: usize = 120;
pub const KV_MAX_VALUE_BYTES: usize = 1024 * 1024;
/// What one plugin may keep in its store altogether.
pub const KV_MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;
pub const KV_MAX_KEYS: usize = 10_000;

pub trait KvStore: Send {
    fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, String>;
    fn put(&mut self, key: &str, value: &[u8]) -> Result<(), String>;
    fn remove(&mut self, key: &str) -> Result<(), String>;
    fn keys(&mut self, prefix: &str) -> Result<Vec<String>, String>;
}

fn check_kv(key: &str, value_len: usize) -> Result<(), String> {
    if key.is_empty() || key.len() > KV_MAX_KEY_BYTES {
        return Err(format!("key must be 1..={KV_MAX_KEY_BYTES} bytes"));
    }
    if value_len > KV_MAX_VALUE_BYTES {
        return Err(format!("value exceeds {KV_MAX_VALUE_BYTES} bytes"));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Default)]
struct Usage {
    keys: usize,
    bytes: usize,
}

impl Usage {
    /// Account for `key` going from `old` bytes (absent: `None`) to `new`, or refuse
    /// when that would exceed the quota.
    fn replace(&mut self, old: Option<usize>, new: usize) -> Result<(), String> {
        let keys = self.keys + usize::from(old.is_none());
        let bytes = self.bytes - old.unwrap_or(0).min(self.bytes) + new;
        if keys > KV_MAX_KEYS {
            return Err(format!("the store holds {KV_MAX_KEYS} keys already"));
        }
        if bytes > KV_MAX_TOTAL_BYTES {
            return Err(format!("the store would exceed {KV_MAX_TOTAL_BYTES} bytes"));
        }
        *self = Self { keys, bytes };
        Ok(())
    }

    fn remove(&mut self, old: usize) {
        self.keys = self.keys.saturating_sub(1);
        self.bytes = self.bytes.saturating_sub(old);
    }
}

#[derive(Default)]
pub struct MemoryKv {
    entries: BTreeMap<String, Vec<u8>>,
    usage: Usage,
}

impl KvStore for MemoryKv {
    fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.entries.get(key).cloned())
    }

    fn put(&mut self, key: &str, value: &[u8]) -> Result<(), String> {
        check_kv(key, value.len())?;
        self.usage.replace(self.entries.get(key).map(Vec::len), value.len())?;
        self.entries.insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn remove(&mut self, key: &str) -> Result<(), String> {
        if let Some(old) = self.entries.remove(key) {
            self.usage.remove(old.len());
        }
        Ok(())
    }

    fn keys(&mut self, prefix: &str) -> Result<Vec<String>, String> {
        Ok(self.entries.keys().filter(|key| key.starts_with(prefix)).cloned().collect())
    }
}

/// One file per key in a directory. File names are the hex of the key, so any key is
/// a safe file name.
pub struct DirKv {
    dir: PathBuf,
    /// Counted from the directory on the first write, then kept up to date.
    usage: Option<Usage>,
}

impl DirKv {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), usage: None }
    }

    fn usage(&mut self) -> Result<&mut Usage, String> {
        if self.usage.is_none() {
            let mut usage = Usage::default();
            match std::fs::read_dir(&self.dir) {
                Ok(entries) => {
                    for entry in entries.flatten() {
                        let is_key = entry.file_name().to_str().and_then(unhex).is_some();
                        if let (true, Ok(meta)) = (is_key, entry.metadata()) {
                            usage.keys += 1;
                            usage.bytes += usize::try_from(meta.len()).unwrap_or(usize::MAX);
                        }
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            self.usage = Some(usage);
        }
        Ok(self.usage.get_or_insert_default())
    }

    fn write(&self, key: &str, value: &[u8]) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        // Write-then-rename so a crash never leaves a torn value.
        let path = self.path(key);
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, value).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    fn stored(&self, key: &str) -> Option<usize> {
        let len = std::fs::metadata(self.path(key)).ok()?.len();
        Some(usize::try_from(len).unwrap_or(usize::MAX))
    }

    fn path(&self, key: &str) -> PathBuf {
        let name: String = key.bytes().map(|byte| format!("{byte:02x}")).collect();
        self.dir.join(name)
    }
}

fn unhex(name: &str) -> Option<String> {
    if !name.len().is_multiple_of(2) {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..name.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(name.get(i..i + 2)?, 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

impl KvStore for DirKv {
    fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, String> {
        match std::fs::read(self.path(key)) {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn put(&mut self, key: &str, value: &[u8]) -> Result<(), String> {
        check_kv(key, value.len())?;
        let old = self.stored(key);
        let before = *self.usage()?;
        self.usage()?.replace(old, value.len())?;
        let written = self.write(key, value);
        if written.is_err() {
            self.usage = Some(before);
        }
        written
    }

    fn remove(&mut self, key: &str) -> Result<(), String> {
        let old = self.stored(key);
        match std::fs::remove_file(self.path(key)) {
            Ok(()) => {
                if let (Some(old), Some(usage)) = (old, self.usage.as_mut()) {
                    usage.remove(old);
                }
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn keys(&mut self, prefix: &str) -> Result<Vec<String>, String> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        let mut keys: Vec<String> = entries
            .filter_map(|entry| unhex(entry.ok()?.file_name().to_str()?))
            .filter(|key| key.starts_with(prefix))
            .collect();
        keys.sort();
        Ok(keys)
    }
}

/// The longest body a reply may have.
pub const HTTP_MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
pub const HTTP_DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
pub const HTTP_MAX_TIMEOUT: Duration = Duration::from_secs(120);

/// A request a plugin sends, its origin already checked against the permission.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout: Duration,
}

impl std::fmt::Debug for HttpRequest {
    // Header values carry tokens: only their names are shown.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let headers: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &headers)
            .field("body", &self.body.as_ref().map(Vec::len))
            .field("timeout", &self.timeout)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    /// Names in lowercase.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Where the answer to a request goes. Called once, from any thread.
pub type HttpDone = Box<dyn FnOnce(Result<HttpReply, String>) + Send>;

pub trait HttpBackend: Send + Sync {
    /// Send `request` without waiting for it; `done` hears the answer.
    fn send(&self, request: HttpRequest, done: HttpDone);
}

/// Real requests, each on a thread of its own: a plugin has at most a handful in
/// flight, and a blocking client keeps this simple.
#[derive(Clone)]
pub struct OsHttp {
    agent: ureq::Agent,
}

impl Default for OsHttp {
    fn default() -> Self {
        use ureq::tls::{RootCerts, TlsConfig};
        let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
        let agent = ureq::Agent::config_builder()
            // A redirect could lead to an origin the permission does not name.
            .max_redirects(0)
            .http_status_as_error(false)
            .tls_config(tls)
            .user_agent(concat!("qcc/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self { agent }
    }
}

impl HttpBackend for OsHttp {
    fn send(&self, request: HttpRequest, done: HttpDone) {
        let agent = self.agent.clone();
        let spawned = std::thread::Builder::new().name("plugin-http".into()).spawn(move || {
            done(run_http(&agent, request));
        });
        if let Err(error) = spawned {
            tracing::error!(%error, "cannot start a thread for an HTTP request");
        }
    }
}

fn run_http(agent: &ureq::Agent, request: HttpRequest) -> Result<HttpReply, String> {
    let HttpRequest { method, url, headers, body, timeout } = request;
    let mut builder = ureq::http::Request::builder().method(method.as_str()).uri(url.as_str());
    for (name, value) in &headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let request = builder.body(body.unwrap_or_default()).map_err(|error| error.to_string())?;
    let request = agent.configure_request(request).timeout_global(Some(timeout)).build();
    let mut response = agent.run(request).map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))
        })
        .collect();
    let body = response
        .body_mut()
        .with_config()
        .limit(HTTP_MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|error| error.to_string())?;
    Ok(HttpReply { status, headers, body })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnOptions {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: Option<String>,
    /// Set for a process that is to be kept apart with all it starts, see
    /// `spawn-options.workload` in the contract.
    pub workload: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessOutput {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    /// Sent last, after all output.
    Exit {
        /// `None` when a signal ended the process.
        code: Option<i32>,
        /// The system killed a workload because memory ran out.
        out_of_memory: bool,
    },
}

/// Where a process reports to. Called from backend threads.
pub type ProcessSink = Arc<dyn Fn(ProcessOutput) + Send + Sync>;

pub trait ProcessBackend: Send + Sync {
    fn spawn(
        &self,
        options: SpawnOptions,
        sink: ProcessSink,
    ) -> Result<Box<dyn ProcessHandle>, String>;
}

pub trait ProcessHandle: Send {
    fn write_stdin(&mut self, data: &[u8]) -> Result<(), String>;
    fn close_stdin(&mut self) -> Result<(), String>;
    fn kill(&mut self) -> Result<(), String>;
}

/// Variables of the daemon's environment a child may see. Everything else — secrets
/// included — has to be passed explicitly by the plugin.
const INHERITED_ENV: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TERM",
    "TMPDIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_RUNTIME_DIR",
    "SSL_CERT_FILE",
    "NIX_SSL_CERT_FILE",
    // git reaches a server with the keys the user has loaded.
    "SSH_AUTH_SOCK",
    // And with the helpers and ssh of the configuration they chose. It is only a path.
    "GIT_CONFIG_GLOBAL",
];

/// Where the user says a program lives, by the name plugins run it by. Shared by
/// every plugin's process backend and changed while they run.
#[derive(Debug, Clone, Default)]
pub struct ProgramPaths(Arc<std::sync::RwLock<std::collections::HashMap<String, PathBuf>>>);

impl ProgramPaths {
    /// Replace every entry. A plugin is still limited to the names its `process`
    /// permission lists: this only says which file such a name means.
    pub fn set(&self, paths: impl IntoIterator<Item = (String, PathBuf)>) {
        *self.0.write().unwrap_or_else(|p| p.into_inner()) = paths.into_iter().collect();
    }

    pub fn get(&self, program: &str) -> Option<PathBuf> {
        self.0.read().unwrap_or_else(|p| p.into_inner()).get(program).cloned()
    }
}

/// How workloads are kept apart: each in a systemd scope of its own.
#[derive(Debug, Clone)]
pub struct Isolation {
    pub systemd: Systemd,
    /// A program that calls [`qcc_scope::gate::run_if_asked`].
    pub gate: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct OsProcesses {
    paths: ProgramPaths,
    isolation: Option<Isolation>,
}

impl OsProcesses {
    /// Without `isolation` workloads run like any other process.
    pub fn new(paths: ProgramPaths, isolation: Option<Isolation>) -> Self {
        Self { paths, isolation }
    }
}

/// Start a workload in a scope of its own. Without a scope it still runs, as a plain
/// child; only a gate that does not start is an error.
fn spawn_isolated(
    isolation: &Isolation,
    program: &Path,
    label: &str,
    prepare: impl Fn(&mut Command),
) -> std::io::Result<(Child, Option<Scope>)> {
    let mut command = Command::new(&isolation.gate);
    command.arg(gate::ARG).arg(program);
    prepare(&mut command);
    let mut child = command.spawn()?;
    let scope = isolation
        .systemd
        .session_scope(child.id(), &program.to_string_lossy(), label)
        .inspect_err(|error| tracing::info!(label, %error, "running without a scope"))
        .ok();
    if let Some(stdin) = &mut child.stdin {
        // A gate that is gone already is reported by its exit, like any process.
        let _ = stdin.write_all(gate::GO);
    }
    Ok((child, scope))
}

impl ProcessBackend for OsProcesses {
    fn spawn(
        &self,
        options: SpawnOptions,
        sink: ProcessSink,
    ) -> Result<Box<dyn ProcessHandle>, String> {
        let Located { path: program, extra_dir } = locate(&options.program, &self.paths)?;
        if let Some((name, _)) = options.env.iter().find(|(name, _)| loader_variable(name)) {
            return Err(format!("{name} cannot be set for a child process"));
        }
        let prepare = |command: &mut Command| {
            command.args(&options.args).env_clear();
            for name in INHERITED_ENV {
                if let Some(value) = std::env::var_os(name) {
                    command.env(name, value);
                }
            }
            command.envs(options.env.iter().map(|(name, value)| (name, value)));
            if let Some(dir) = &extra_dir {
                let set = options.env.iter().rev().find(|(name, _)| name == "PATH");
                let path = set.map(|(_, path)| path.into()).or_else(|| std::env::var_os("PATH"));
                if let Some(path) = with_dir(path, dir.clone()) {
                    command.env("PATH", path);
                }
            }
            if let Some(cwd) = &options.cwd {
                command.current_dir(cwd);
            }
            command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        };
        let isolated = self.isolation.as_ref().zip(options.workload.as_deref()).and_then(
            |(isolation, label)| spawn_isolated(isolation, &program, label, prepare).ok(),
        );
        let (mut child, scope) = match isolated {
            Some(started) => started,
            None => {
                let mut command = Command::new(&program);
                prepare(&mut command);
                let child = command
                    .spawn()
                    .map_err(|error| format!("cannot run {:?}: {error}", options.program))?;
                (child, None)
            }
        };

        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let child = Arc::new(Mutex::new(child));

        let out = pump(stdout, sink.clone(), ProcessOutput::Stdout);
        let err = pump(stderr, sink.clone(), ProcessOutput::Stderr);
        let waiter = child.clone();
        let killed = Arc::new(AtomicBool::new(false));
        let killed_by_us = killed.clone();
        std::thread::spawn(move || {
            // Output first: the exit event is the last thing a process says.
            let _ = out.join();
            let _ = err.join();
            let code = loop {
                // Poll instead of blocking in `wait` so `kill` can take the lock.
                match waiter.lock().unwrap_or_else(|p| p.into_inner()).try_wait() {
                    Ok(Some(status)) => break status.code(),
                    Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                    Err(_) => break None,
                }
            };
            // An agent behind a wrapper script ends with the wrapper's code, not a signal.
            let unexpected = code != Some(0) && !killed_by_us.load(Ordering::Relaxed);
            let out_of_memory = unexpected && scope.is_some_and(|scope| scope.ran_out_of_memory());
            sink(ProcessOutput::Exit { code, out_of_memory });
        });

        Ok(Box::new(OsProcess { child, stdin, killed }))
    }
}

/// Folders of the home where agents and their runtimes are installed for one user. A shell
/// profile puts them on the `PATH` of a terminal, which a daemon started by a desktop session
/// never read. Versioned folders (nvm, asdf, mise) are not guessed at: `qcc settings program`
/// names those.
const HOME_PROGRAM_DIRS: &[&str] = &[
    ".local/bin",
    ".npm-global/bin",
    ".nix-profile/bin",
    ".local/state/nix/profile/bin",
    ".bun/bin",
    ".opencode/bin",
    ".claude/local",
    ".volta/bin",
    ".yarn/bin",
    ".local/share/pnpm",
    ".deno/bin",
    ".cargo/bin",
];

/// The same for the whole system, where an application started from the macOS Finder does not
/// look.
const SYSTEM_PROGRAM_DIRS: &[&str] =
    if cfg!(target_os = "macos") { &["/opt/homebrew/bin", "/usr/local/bin"] } else { &[] };

/// Where the program a plugin names lives: where the user said, or else on the daemon's own
/// `PATH`, or else in one of the folders programs are usually installed in.
///
/// The permission names a program, and that is the program that runs: left to
/// `Command`, a bare name would be looked up on the `PATH` the plugin passes to the
/// child, and any directory there could provide a program of that name.
pub fn resolve_program(program: &str, paths: &ProgramPaths) -> Result<PathBuf, String> {
    Ok(locate(program, paths)?.path)
}

struct Located {
    path: PathBuf,
    /// The folder the child needs on its `PATH`, when the daemon's own does not have it: a
    /// program installed there often runs others beside it (`#!/usr/bin/env node`).
    extra_dir: Option<PathBuf>,
}

fn locate(program: &str, paths: &ProgramPaths) -> Result<Located, String> {
    let found = |path| Ok(Located { path, extra_dir: None });
    if program.contains('/') {
        return found(PathBuf::from(program));
    }
    if let Some(path) = paths.get(program) {
        return if is_executable(&path) {
            found(path)
        } else {
            Err(format!("cannot run {program:?}: {} is not an executable file", path.display()))
        };
    }
    // What comes with qcc sits beside the daemon, and is of the same build.
    if program.starts_with("qcc-")
        && let Some(path) =
            std::env::current_exe().ok().map(|daemon| daemon.with_file_name(program))
        && is_executable(&path)
    {
        return found(path);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    search(program, &path, home.as_deref()).ok_or_else(|| {
        format!("cannot run {program:?}: not found on PATH or where it is usually installed")
    })
}

fn search(program: &str, path: &OsStr, home: Option<&Path>) -> Option<Located> {
    let in_dir = |dir: &Path| Some(dir.join(program)).filter(|file| is_executable(file));
    if let Some(path) = std::env::split_paths(path).find_map(|dir| in_dir(&dir)) {
        return Some(Located { path, extra_dir: None });
    }
    let home = home.filter(|home| home.is_absolute());
    let of_home = home.into_iter().flat_map(|home| HOME_PROGRAM_DIRS.iter().map(|d| home.join(d)));
    of_home
        .chain(SYSTEM_PROGRAM_DIRS.iter().map(PathBuf::from))
        .find_map(|dir| Some(Located { path: in_dir(&dir)?, extra_dir: Some(dir) }))
}

/// `path` with `dir` searched after it.
fn with_dir(path: Option<OsString>, dir: PathBuf) -> Option<OsString> {
    let dirs = path.iter().flat_map(std::env::split_paths).chain([dir]);
    std::env::join_paths(dirs).ok()
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// Variables that make the dynamic loader run code of the plugin's choosing in a
/// program it was only allowed to start.
fn loader_variable(name: &str) -> bool {
    name.starts_with("LD_") || name.starts_with("DYLD_")
}

fn pump(
    mut stream: impl Read + Send + 'static,
    sink: ProcessSink,
    wrap: fn(Vec<u8>) -> ProcessOutput,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buffer = [0u8; 16 * 1024];
        loop {
            match stream.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => sink(wrap(buffer[..read].to_vec())),
            }
        }
    })
}

struct OsProcess {
    child: Arc<Mutex<Child>>,
    stdin: Option<ChildStdin>,
    killed: Arc<AtomicBool>,
}

impl ProcessHandle for OsProcess {
    fn write_stdin(&mut self, data: &[u8]) -> Result<(), String> {
        let stdin = self.stdin.as_mut().ok_or("stdin is closed")?;
        stdin.write_all(data).and_then(|()| stdin.flush()).map_err(|error| error.to_string())
    }

    fn close_stdin(&mut self) -> Result<(), String> {
        self.stdin = None;
        Ok(())
    }

    fn kill(&mut self) -> Result<(), String> {
        self.stdin = None;
        self.killed.store(true, Ordering::Relaxed);
        self.child
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .kill()
            .map_err(|error| error.to_string())
    }
}

impl Drop for OsProcess {
    fn drop(&mut self) {
        // A plugin that goes away takes its processes with it.
        let _ = self.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exercise(kv: &mut dyn KvStore) {
        assert_eq!(kv.get("a/b").unwrap(), None);
        kv.put("a/b", b"1").unwrap();
        kv.put("a/c", b"2").unwrap();
        kv.put("z", b"").unwrap();
        kv.put("a/b", b"3").unwrap();
        assert_eq!(kv.get("a/b").unwrap().as_deref(), Some(&b"3"[..]));
        assert_eq!(kv.keys("a/").unwrap(), ["a/b", "a/c"]);
        assert_eq!(kv.keys("").unwrap().len(), 3);
        kv.remove("a/b").unwrap();
        kv.remove("a/b").unwrap();
        assert_eq!(kv.keys("a/").unwrap(), ["a/c"]);
        assert!(kv.put("", b"x").is_err());
        assert!(kv.put(&"k".repeat(KV_MAX_KEY_BYTES + 1), b"x").is_err());
        assert!(kv.put("big", &vec![0; KV_MAX_VALUE_BYTES + 1]).is_err());
    }

    fn quota(kv: &mut dyn KvStore) {
        let value = vec![0; KV_MAX_VALUE_BYTES];
        let fits = KV_MAX_TOTAL_BYTES / KV_MAX_VALUE_BYTES;
        for n in 0..fits {
            kv.put(&format!("k{n}"), &value).unwrap();
        }
        assert!(kv.put("one-more", &value).is_err(), "the quota let a value through");
        // Replacing a value counts only the difference; removing frees its share.
        kv.put("k0", &value).unwrap();
        kv.remove("k0").unwrap();
        kv.put("one-more", &value).unwrap();
    }

    #[test]
    fn stores_have_a_quota() {
        quota(&mut MemoryKv::default());
        let dir = tempfile::tempdir().unwrap();
        quota(&mut DirKv::new(dir.path().join("kv")));
        // A reopened store counts what is already there.
        let mut reopened = DirKv::new(dir.path().join("kv"));
        assert!(reopened.put("again", &[0; KV_MAX_VALUE_BYTES]).is_err());
    }

    #[test]
    fn memory_kv() {
        exercise(&mut MemoryKv::default());
    }

    #[test]
    fn dir_kv_persists() {
        let dir = tempfile::tempdir().unwrap();
        exercise(&mut DirKv::new(dir.path().join("kv")));
        let mut reopened = DirKv::new(dir.path().join("kv"));
        assert_eq!(reopened.get("a/c").unwrap().as_deref(), Some(&b"2"[..]));
        assert_eq!(reopened.keys("").unwrap(), ["a/c", "z"]);
    }

    #[test]
    fn os_process_streams_output_then_exit() {
        let (tx, rx) = std::sync::mpsc::channel();
        let sink: ProcessSink = Arc::new(move |output| {
            let _ = tx.send(output);
        });
        let mut process = OsProcesses::default()
            .spawn(
                SpawnOptions {
                    program: "sh".into(),
                    args: vec![
                        "-c".into(),
                        "read line; echo \"got $line $SECRET $QCC\"; exit 3".into(),
                    ],
                    env: vec![("QCC".into(), "yes".into())],
                    cwd: None,
                    workload: None,
                },
                sink,
            )
            .unwrap();
        process.write_stdin(b"hello\n").unwrap();
        let events: Vec<_> =
            rx.iter().take_while(|e| !matches!(e, ProcessOutput::Exit { .. })).collect();
        // The daemon's own environment does not leak: `$SECRET` is empty even if set.
        assert_eq!(events, [ProcessOutput::Stdout(b"got hello  yes\n".to_vec())]);
        process.close_stdin().unwrap();
        assert!(process.write_stdin(b"x").is_err());

        assert!(
            OsProcesses::default()
                .spawn(
                    SpawnOptions {
                        program: "qcc-no-such-program".into(),
                        args: vec![],
                        env: vec![],
                        cwd: None,
                        workload: None,
                    },
                    Arc::new(|_| {}),
                )
                .is_err()
        );
    }

    /// Runs itself again: only a new process can have another environment.
    #[test]
    fn git_reads_the_configuration_the_user_chose() {
        const CHOSEN: &str = "/chosen/gitconfig";
        if std::env::var_os("GIT_CONFIG_GLOBAL").is_none_or(|path| path != CHOSEN) {
            let again = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "services::tests::git_reads_the_configuration_the_user_chose"])
                .env("GIT_CONFIG_GLOBAL", CHOSEN)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&again.stdout);
            assert!(again.status.success() && said.contains("1 passed"), "{said}");
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let _process = OsProcesses::default()
            .spawn(
                SpawnOptions {
                    program: "sh".into(),
                    args: vec!["-c".into(), "echo \"$GIT_CONFIG_GLOBAL\"".into()],
                    env: vec![],
                    cwd: None,
                    workload: None,
                },
                Arc::new(move |output| {
                    let _ = tx.send(output);
                }),
            )
            .unwrap();
        assert_eq!(rx.recv().unwrap(), ProcessOutput::Stdout(format!("{CHOSEN}\n").into_bytes()));
    }

    #[test]
    fn a_plugin_cannot_choose_which_program_a_name_means() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("echo");
        std::fs::write(&fake, "#!/bin/sh\necho fake\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();

        let (tx, rx) = std::sync::mpsc::channel();
        let sink: ProcessSink = Arc::new(move |output| {
            let _ = tx.send(output);
        });
        let path = dir.path().to_str().unwrap().to_owned();
        let _process = OsProcesses::default()
            .spawn(
                SpawnOptions {
                    program: "echo".into(),
                    args: vec!["real".into()],
                    env: vec![("PATH".into(), path)],
                    cwd: None,
                    workload: None,
                },
                sink,
            )
            .unwrap();
        let events: Vec<_> =
            rx.iter().take_while(|e| !matches!(e, ProcessOutput::Exit { .. })).collect();
        assert_eq!(events, [ProcessOutput::Stdout(b"real\n".to_vec())]);

        let preload = OsProcesses::default().spawn(
            SpawnOptions {
                program: "echo".into(),
                args: vec![],
                env: vec![("LD_PRELOAD".into(), "/tmp/evil.so".into())],
                cwd: None,
                workload: None,
            },
            Arc::new(|_| {}),
        );
        assert!(preload.is_err());
    }

    #[test]
    fn the_user_says_where_a_program_lives() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mine = dir.path().join("my-agent");
        std::fs::write(&mine, "#!/bin/sh\necho mine\n").unwrap();
        std::fs::set_permissions(&mine, std::fs::Permissions::from_mode(0o755)).unwrap();

        let paths = ProgramPaths::default();
        assert!(resolve_program("qcc-agent", &paths).is_err());
        paths.set([("qcc-agent".to_owned(), mine.clone())]);
        assert_eq!(resolve_program("qcc-agent", &paths), Ok(mine));
        paths.set([("qcc-agent".to_owned(), dir.path().join("missing"))]);
        let error = resolve_program("qcc-agent", &paths).unwrap_err();
        assert!(error.contains("not an executable file"), "{error}");
    }

    #[test]
    fn a_program_off_the_path_is_found_where_it_is_usually_installed() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let install = |dir: &str| {
            let dir = home.path().join(dir);
            std::fs::create_dir_all(&dir).unwrap();
            let program = dir.join("qcc-agent");
            std::fs::write(&program, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            program
        };
        let path = OsString::from("/nonexistent");
        let search = |path: &OsStr| {
            search("qcc-agent", path, Some(home.path())).map(|found| (found.path, found.extra_dir))
        };
        assert_eq!(search(&path), None);
        let global = install(".npm-global/bin");
        let dir = global.parent().unwrap().to_owned();
        assert_eq!(search(&path), Some((global.clone(), Some(dir.clone()))));
        // What the `PATH` has wins, and needs nothing added to it.
        let chosen = install("chosen");
        let path = chosen.parent().unwrap().as_os_str();
        assert_eq!(search(path), Some((chosen.clone(), None)));
        assert_eq!(
            with_dir(Some("/usr/bin".into()), dir.clone()),
            Some(format!("/usr/bin:{}", dir.display()).into())
        );
    }

    /// A server on a local port that answers each connection with the next of
    /// `replies`, and hands back the requests it read.
    fn local_server(replies: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut buffer = [0u8; 4096];
                while !request.ends_with(b"\r\n\r\n") {
                    let read = stream.read(&mut buffer).unwrap();
                    if read == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..read]);
                }
                seen.push(String::from_utf8_lossy(&request).into_owned());
                stream.write_all(reply.as_bytes()).unwrap();
            }
            seen
        });
        (url, server)
    }

    fn send(
        http: &OsHttp,
        url: String,
        headers: Vec<(String, String)>,
    ) -> Result<HttpReply, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        let request = HttpRequest {
            method: "GET".into(),
            url,
            headers,
            body: None,
            timeout: HTTP_DEFAULT_TIMEOUT,
        };
        http.send(request, Box::new(move |answer| tx.send(answer).unwrap()));
        rx.recv_timeout(Duration::from_secs(10)).unwrap()
    }

    #[test]
    fn http_replies_carry_any_status_and_redirects_are_not_followed() {
        let (url, server) = local_server(vec![
            "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ]);
        let http = OsHttp::default();
        let token = vec![("PRIVATE-TOKEN".to_owned(), "glpat-secret".to_owned())];
        let reply = send(&http, format!("{url}/api/v4/user"), token).unwrap();
        assert_eq!(reply.status, 404);
        assert_eq!(reply.body, b"{}");
        assert!(reply.headers.contains(&("content-type".into(), "application/json".into())));
        let reply = send(&http, format!("{url}/moved"), Vec::new()).unwrap();
        assert_eq!(reply.status, 302);
        let seen = server.join().unwrap();
        assert!(seen[0].starts_with("GET /api/v4/user "), "{}", seen[0]);
        assert!(seen[0].to_ascii_lowercase().contains("private-token: glpat-secret"));
        assert!(send(&http, "http://127.0.0.1:1/".into(), Vec::new()).is_err());
    }

    #[test]
    fn a_request_shows_no_header_values() {
        let request = HttpRequest {
            method: "GET".into(),
            url: "https://gitlab.com/api/v4/user".into(),
            headers: vec![("PRIVATE-TOKEN".into(), "glpat-secret".into())],
            body: None,
            timeout: HTTP_DEFAULT_TIMEOUT,
        };
        let shown = format!("{request:?}");
        assert!(shown.contains("PRIVATE-TOKEN") && !shown.contains("glpat-secret"), "{shown}");
    }

    #[test]
    fn os_process_kill() {
        let (tx, rx) = std::sync::mpsc::channel();
        let sink: ProcessSink = Arc::new(move |output| {
            let _ = tx.send(output);
        });
        let mut process = OsProcesses::default()
            .spawn(
                SpawnOptions {
                    program: "sleep".into(),
                    args: vec!["30".into()],
                    env: vec![],
                    cwd: None,
                    workload: None,
                },
                sink,
            )
            .unwrap();
        process.kill().unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            ProcessOutput::Exit { code: None, out_of_memory: false }
        );
    }
}
