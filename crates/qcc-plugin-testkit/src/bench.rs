//! A bench for plugins that are not agent bridges: orchestration and the
//! like. The plugin runs in the real wasm host; the test plays the daemon, answering
//! what the plugin asks of threads and comments and posting it events.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use qcc_plugin_host::services::{HttpDone, KvStore, ProcessBackend};
use qcc_plugin_host::{
    Grant, HttpBackend, HttpReply, HttpRequest, LiveText, Manifest, Notification, PluginError,
    PluginHandle, PluginHost, PluginRequest, Services, ThreadsAnswer, ThreadsCall,
    TranscriptionNews,
};

pub use qcc_plugin_host::Outcome;

/// A daemon that serves the plugin's `files` calls on the home folder from `root`,
/// a folder of fixtures, and refuses every other call.
pub fn home_folder(
    root: std::path::PathBuf,
) -> impl Fn(&ThreadsCall) -> Result<ThreadsAnswer, String> + Send + Sync + 'static {
    use qcc_plugin_host::FileRoot;
    move |call| match call {
        ThreadsCall::ListFiles { root: FileRoot::Home, dir } => {
            let mut names: Vec<String> = std::fs::read_dir(root.join(dir))
                .map(|entries| {
                    entries.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()
                })
                .unwrap_or_default();
            names.sort();
            Ok(ThreadsAnswer::Names(names))
        }
        ThreadsCall::ReadFile { root: FileRoot::Home, path } => {
            Ok(ThreadsAnswer::File(std::fs::read_to_string(root.join(path)).ok()))
        }
        ThreadsCall::FileHead { root: FileRoot::Home, path, max_bytes } => {
            let text = std::fs::read_to_string(root.join(path)).ok().map(|text| {
                let mut end = text.len().min(*max_bytes as usize);
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text[..end].to_owned()
            });
            Ok(ThreadsAnswer::File(text))
        }
        other => Err(format!("unexpected {other:?}")),
    }
}

/// What the test answers for the daemon: the plugin's `threads` and `comments` calls.
pub type Daemon = Arc<dyn Fn(&ThreadsCall) -> Result<ThreadsAnswer, String> + Send + Sync>;

/// What the test answers for the network: the plugin's `http` requests.
pub type Network = Arc<dyn Fn(&HttpRequest) -> Result<HttpReply, String> + Send + Sync>;

/// Answers requests with the test's [`Network`] at once, and keeps them.
struct BenchHttp {
    network: Network,
    sent: Arc<Mutex<Vec<HttpRequest>>>,
}

impl HttpBackend for BenchHttp {
    fn send(&self, request: HttpRequest, done: HttpDone) {
        let answer = (self.network)(&request);
        self.sent.lock().unwrap().push(request);
        done(answer);
    }
}

pub struct BenchBuilder {
    manifest: Manifest,
    wasm: Vec<u8>,
    grant: Grant,
    kv: Option<Box<dyn KvStore>>,
    daemon: Daemon,
    network: Network,
    processes: Option<Arc<dyn ProcessBackend>>,
}

impl BenchBuilder {
    /// What the user granted. Defaults to everything the manifest requests.
    pub fn grant(mut self, grant: Grant) -> Self {
        self.grant = grant;
        self
    }

    pub fn kv(mut self, kv: impl KvStore + 'static) -> Self {
        self.kv = Some(Box::new(kv));
        self
    }

    /// How the daemon answers. By default every call is refused.
    pub fn daemon(
        mut self,
        daemon: impl Fn(&ThreadsCall) -> Result<ThreadsAnswer, String> + Send + Sync + 'static,
    ) -> Self {
        self.daemon = Arc::new(daemon);
        self
    }

    /// How the network answers the plugin's HTTP requests. By default every
    /// request fails as if no server could be reached.
    pub fn network(
        mut self,
        network: impl Fn(&HttpRequest) -> Result<HttpReply, String> + Send + Sync + 'static,
    ) -> Self {
        self.network = Arc::new(network);
        self
    }

    /// What runs the plugin's programs. By default they are run for real.
    pub fn processes(mut self, processes: Arc<dyn ProcessBackend>) -> Self {
        self.processes = Some(processes);
        self
    }

    pub fn build(self) -> Bench {
        let calls: Arc<Mutex<Vec<ThreadsCall>>> = Arc::default();
        let notifications: Arc<Mutex<Vec<Notification>>> = Arc::default();
        let crash = Arc::new(Mutex::new(None));
        let mut services = Services::new(Arc::new(|_, _, _| {}));
        if let Some(kv) = self.kv {
            services.kv = kv;
        }
        let requests: Arc<Mutex<Vec<HttpRequest>>> = Arc::default();
        services.http = Arc::new(BenchHttp { network: self.network, sent: requests.clone() });
        if let Some(processes) = self.processes {
            services.processes = processes;
        }
        let voice: Arc<Mutex<Vec<TranscriptionNews>>> = Arc::default();
        let told = voice.clone();
        services.transcription = Arc::new(move |_plugin, news| told.lock().unwrap().push(news));
        let (log, daemon) = (calls.clone(), self.daemon);
        services.threads = Arc::new(move |_plugin, call| {
            let answer = daemon(&call);
            log.lock().unwrap().push(call);
            answer
        });
        let shown = notifications.clone();
        services.notifications = Arc::new(move |_plugin, notification| {
            shown.lock().unwrap().push(notification);
        });
        let crash_slot = crash.clone();
        services.on_crash = Arc::new(move |_plugin, reason| {
            *crash_slot.lock().unwrap() = Some(reason.to_owned());
        });
        let mut host = PluginHost::new().expect("wasm engine");
        let plugin =
            host.load(self.manifest, &self.wasm, &self.grant, services).expect("plugin loads");
        Bench { _host: host, plugin, calls, requests, notifications, voice, crash }
    }
}

/// One plugin and the daemon's side, played by the test.
pub struct Bench {
    // Keeps the engine's watchdog alive for as long as the plugin runs.
    _host: PluginHost,
    plugin: PluginHandle,
    calls: Arc<Mutex<Vec<ThreadsCall>>>,
    requests: Arc<Mutex<Vec<HttpRequest>>>,
    notifications: Arc<Mutex<Vec<Notification>>>,
    voice: Arc<Mutex<Vec<TranscriptionNews>>>,
    crash: Arc<Mutex<Option<String>>>,
}

impl Bench {
    /// A plugin shipped in this repository, by its directory name under `plugins/`.
    pub fn bundled(plugin_id: &str) -> BenchBuilder {
        let plugin = qcc_plugins_bundle::plugin(plugin_id)
            .unwrap_or_else(|| panic!("no bundled plugin {plugin_id:?}"));
        Self::plugin(plugin.manifest, plugin.wasm)
    }

    /// Any plugin, from its manifest text and component bytes.
    pub fn plugin(manifest: &str, wasm: &[u8]) -> BenchBuilder {
        BenchBuilder {
            manifest: Manifest::parse(manifest).expect("valid manifest"),
            wasm: wasm.to_vec(),
            grant: Grant::AllRequested,
            kv: None,
            processes: None,
            daemon: Arc::new(|call| Err(format!("the bench does not answer {call:?}"))),
            network: Arc::new(|request| {
                Err(format!("no network on the bench for {}", request.url))
            }),
        }
    }

    pub fn handle(&self) -> &PluginHandle {
        &self.plugin
    }

    /// Ask the plugin and wait for its answer.
    pub fn call(&self, request: PluginRequest) -> Result<Outcome, PluginError> {
        self.plugin.call_blocking(request)
    }

    /// Deliver an event nobody waits on, as the daemon does, and wait until the
    /// plugin has handled it.
    pub fn post(&self, request: PluginRequest) {
        self.plugin.post(request).expect("the plugin runs");
        self.plugin.flush_blocking();
    }

    pub fn calls(&self) -> Vec<ThreadsCall> {
        self.calls.lock().unwrap().clone()
    }

    /// The calls made since the last time they were taken.
    pub fn take_calls(&self) -> Vec<ThreadsCall> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }

    /// Wait until the plugin made a call that `matches`, its timers firing
    /// meanwhile, and return the calls so far. Panics after a few seconds.
    pub fn wait_for_call(
        &self,
        what: &str,
        matches: impl Fn(&ThreadsCall) -> bool,
    ) -> Vec<ThreadsCall> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.plugin.flush_blocking();
            let calls = self.calls();
            if calls.iter().any(&matches) {
                return calls;
            }
            assert!(self.crash().is_none(), "the plugin crashed: {:?}", self.crash());
            assert!(Instant::now() < deadline, "the plugin never {what}: {calls:#?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The HTTP requests the plugin sent, oldest first.
    pub fn requests(&self) -> Vec<HttpRequest> {
        self.requests.lock().unwrap().clone()
    }

    /// The requests sent since the last time they were taken.
    pub fn take_requests(&self) -> Vec<HttpRequest> {
        std::mem::take(&mut *self.requests.lock().unwrap())
    }

    pub fn notifications(&self) -> Vec<Notification> {
        self.notifications.lock().unwrap().clone()
    }

    /// The live texts of recordings since the last time they were taken.
    pub fn take_live(&self) -> Vec<(u64, LiveText)> {
        let news = std::mem::take(&mut *self.voice.lock().unwrap());
        let live = |news| match news {
            TranscriptionNews::Live { recording, text } => Some((recording, text)),
            TranscriptionNews::Changed => None,
        };
        news.into_iter().filter_map(live).collect()
    }

    pub fn crash(&self) -> Option<String> {
        self.crash.lock().unwrap().clone()
    }
}
