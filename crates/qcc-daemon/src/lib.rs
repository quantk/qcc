//! qccd: the daemon.
//!
//! One [`core`] task owns all state — the supervisor, the journal and the plugin
//! handles — and processes commands one at a time, so there are no locks and no
//! ordering questions. Connections and plugin calls run as separate tasks that talk
//! to it through a channel.

mod brief;
mod clones;
mod comment_draft;
mod core;
mod discover;
mod handover;
mod mcp;
mod paths;
mod plugins;
mod prereview;
mod project_key;
mod projects;
mod push;
mod remote;
mod review_note;
mod review_threads;
mod schedule;
mod secrets;
mod server;
mod settings;
mod terminals;
mod user_file;

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context;
pub use push::PushEndpoints;
pub use qcc_plugin_host::services::Isolation;
pub use secrets::SecretsBackend;

#[derive(Debug, Clone)]
pub struct Config {
    /// Journal, installed plugins and plugin data.
    pub data_dir: PathBuf,
    pub socket: PathBuf,
    /// Compiled plugins and other things that can be thrown away.
    pub cache_dir: PathBuf,
    /// Where the agents keep their files, for plugins' `home-files`. None: `$HOME`.
    pub home: Option<PathBuf>,
    /// Where secret values are kept.
    pub secrets_backend: SecretsBackend,
    /// The browser app that remote access serves. None: the one installed beside the
    /// daemon, if any.
    pub web_dir: Option<PathBuf>,
    /// None: the user's login shell.
    pub terminal_shell: Option<PathBuf>,
    /// Keeps the agents' sessions apart from the daemon and from each other. None: they
    /// run as its plain children.
    pub isolation: Option<Isolation>,
    /// Which push services notifications to paired devices may be sent through.
    pub push_endpoints: PushEndpoints,
    /// What time it is for the cleaning up after reviews.
    pub clock: Clock,
}

/// The system's time, which tests of things that take days move on.
#[derive(Debug, Clone, Default)]
pub struct Clock(Arc<AtomicU64>);

impl Clock {
    /// Every copy of this clock is that much later from now on.
    pub fn advance(&self, by: Duration) {
        self.0.fetch_add(by.as_millis() as u64, Ordering::Relaxed);
    }

    pub(crate) fn now_ms(&self) -> u64 {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        now.as_millis() as u64 + self.0.load(Ordering::Relaxed)
    }
}

impl Config {
    pub fn home(&self) -> Option<PathBuf> {
        let home = || std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
        self.home.clone().or_else(home)
    }

    pub fn plugins_dir(&self) -> PathBuf {
        self.data_dir.join("plugins")
    }

    /// Per-plugin permission grants of plugins that are not bundled.
    pub fn grants_dir(&self) -> PathBuf {
        self.data_dir.join("grants")
    }

    pub fn plugin_data_dir(&self, plugin: &str) -> PathBuf {
        self.data_dir.join("plugin-data").join(plugin)
    }

    /// Where an environment plugin makes the working directories of its threads.
    pub fn environment_root(&self, environment: &str) -> PathBuf {
        self.data_dir.join("environments").join(environment)
    }

    /// Skills plugins offer to agents, written out as `<plugin>/<name>/SKILL.md`.
    pub fn skills_dir(&self) -> PathBuf {
        self.data_dir.join("skills")
    }

    pub fn settings(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    /// What the user chose for the desktop app, and the blocks it last published.
    pub fn desktop(&self) -> PathBuf {
        self.data_dir.join("desktop.json")
    }

    /// Copies of the files attached to messages, a folder per thread.
    pub fn attachments_dir(&self) -> PathBuf {
        self.data_dir.join("attachments")
    }

    /// The secrets' index (names, scopes, times) and, without a keyring, their values.
    pub fn secrets_dir(&self) -> PathBuf {
        self.data_dir.join("secrets")
    }

    /// What the shells of the threads' terminals read at their start.
    pub fn shell_integration(&self) -> PathBuf {
        self.data_dir.join("shell-integration")
    }

    /// The port the MCP proxy listened on last.
    pub fn mcp_proxy(&self) -> PathBuf {
        self.data_dir.join("mcp-proxy.json")
    }

    /// Remote access: whether it is on, where it listens, the paired devices.
    pub fn remote(&self) -> PathBuf {
        self.data_dir.join("remote.json")
    }

    /// Web Push: the daemon's private key and the subscriptions of paired devices.
    pub fn push(&self) -> PathBuf {
        self.data_dir.join("push.json")
    }

    /// Where repositories are cloned for reviews, unless the settings name a folder.
    pub fn review_clones_dir(&self) -> PathBuf {
        self.data_dir.join("reviews")
    }

    /// Where the agent that writes the prompt of reviews runs: an empty directory.
    pub fn prompt_helper_dir(&self) -> PathBuf {
        self.data_dir.join("review-prompt")
    }

    /// Which repositories were cloned for reviews, wherever they are.
    pub fn review_clones(&self) -> PathBuf {
        self.data_dir.join("review-clones.json")
    }

    pub fn database(&self) -> PathBuf {
        self.data_dir.join("qcc.db")
    }
}

/// Run a daemon until `shutdown` resolves. `ready` fires once the socket accepts
/// connections.
pub async fn serve(
    config: Config,
    ready: impl FnOnce() + Send,
    shutdown: impl Future<Output = ()> + Send,
) -> anyhow::Result<()> {
    std::fs::create_dir_all(&config.data_dir)
        .with_context(|| format!("cannot create {}", config.data_dir.display()))?;
    let listener = server::bind(&config.socket).await?;

    let (commands, queue) = tokio::sync::mpsc::unbounded_channel();
    let terminals = terminals::Terminals::new(&config, commands.clone());
    let core = core::Core::start(&config, commands.clone(), terminals.clone())?;
    let mut core_task = tokio::spawn(core.run(queue));
    tracing::info!(socket = %config.socket.display(), "qccd is listening");
    ready();

    // The core ending on its own (a journal it cannot write, a panic) stops the
    // daemon too: without it every connection would be refused anyway.
    let finished = tokio::select! {
        () = server::accept(&listener, commands.clone(), &terminals) => None,
        () = shutdown => {
            tracing::info!("shutting down");
            None
        }
        finished = &mut core_task => Some(finished),
    };

    let finished = match finished {
        Some(finished) => finished,
        None => {
            let _ = commands.send(core::Command::Shutdown);
            core_task.await
        }
    };
    terminals.close_all().await;
    let _ = std::fs::remove_file(&config.socket);
    // Bound until here, so a successor cannot start and read what the core has yet
    // to write.
    drop(listener);
    finished.context("core task panicked")?
}
