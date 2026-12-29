use std::path::PathBuf;

use clap::Parser;
use qcc_daemon::{Config, Isolation, PushEndpoints, SecretsBackend};
use qcc_protocol::paths;
use qcc_scope::Systemd;
use tokio::signal::unix::{SignalKind, signal};

/// The qcc daemon: owns threads, the event journal and the plugins.
#[derive(Parser)]
#[command(name = "qccd", version)]
struct Args {
    /// Journal, installed plugins and plugin data [default: ~/.local/share/qcc].
    #[arg(long, env = paths::DATA_DIR_ENV)]
    data_dir: Option<PathBuf>,

    /// Unix socket to listen on [default: $XDG_RUNTIME_DIR/qcc/qccd.sock].
    #[arg(long, env = paths::SOCKET_ENV)]
    socket: Option<PathBuf>,

    /// Where secret values are kept: `auto` (the system keyring if it answers, else
    /// a file in the data directory) or `file`.
    #[arg(long, env = "QCC_SECRETS_BACKEND", default_value = "auto", value_parser = parse_backend)]
    secrets_backend: SecretsBackend,

    /// The browser app served when remote access is on (`qcc remote enable`): a folder
    /// with its `index.html` [default: `web` beside qccd, or `../share/qcc/web`].
    #[arg(long, env = "QCC_WEB_DIR")]
    web_dir: Option<PathBuf>,

    /// The shell of the threads' terminals [default: the user's login shell].
    #[arg(long, env = "QCC_TERMINAL_SHELL")]
    terminal_shell: Option<PathBuf>,

    /// Log filter in `tracing` syntax, for example `debug` or `qcc_daemon=trace`.
    #[arg(long, env = "QCC_LOG", default_value = "info")]
    log: String,
}

fn main() -> anyhow::Result<()> {
    qcc_scope::gate::run_if_asked();
    qcc_scope::launch::run_if_asked();
    qcc_scope::app::run_if_asked();
    qcc_scope::stdio_only::run_if_asked();
    let args = Args::parse();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(&args.log))
        .with_writer(std::io::stderr)
        .init();

    let isolation = isolate();

    // An explicit data directory keeps its socket to itself, so two daemons with
    // different data never fight over the default socket.
    let socket = match (&args.socket, &args.data_dir) {
        (Some(socket), _) => socket.clone(),
        (None, Some(data_dir)) => data_dir.join("qccd.sock"),
        (None, None) => paths::default_socket(),
    };
    let config = Config {
        data_dir: args.data_dir.unwrap_or_else(paths::default_data_dir),
        socket,
        cache_dir: paths::default_cache_dir(),
        home: None,
        secrets_backend: args.secrets_backend,
        web_dir: args.web_dir,
        terminal_shell: args.terminal_shell,
        isolation,
        push_endpoints: PushEndpoints::Public,
        clock: qcc_daemon::Clock::default(),
    };

    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(async {
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;
        let shutdown = async move {
            tokio::select! {
                _ = interrupt.recv() => {}
                _ = terminate.recv() => {}
            }
        };
        qcc_daemon::serve(config, || {}, shutdown).await
    })
}

/// Leave the cgroup of whatever started the daemon (a terminal, the app), and say how to
/// do the same for the agents. Every way to start the daemon comes through here.
fn isolate() -> Option<Isolation> {
    let Some(systemd) = Systemd::detect() else {
        tracing::debug!("no user systemd to make scopes: agents share the daemon's cgroup");
        return None;
    };
    if let Err(error) = systemd.isolate_self("qccd", "qcc daemon") {
        tracing::info!(%error, "the daemon stays in the cgroup it was started in");
    }
    // The link leads to the running file even after an update has replaced it.
    Some(Isolation { systemd, gate: "/proc/self/exe".into() })
}

fn parse_backend(value: &str) -> Result<SecretsBackend, String> {
    match value {
        "auto" => Ok(SecretsBackend::Auto),
        "file" => Ok(SecretsBackend::File),
        _ => Err("auto or file".into()),
    }
}
