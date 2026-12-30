//! The core task: the single owner of all daemon state.

pub(crate) use files::{open_media, read_part};
pub(crate) use thread_events::clip;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use qcc_domain::{
    AgentCommand, AgentSkill, Automation, Delta, EventPayload, ModelInfo, Project, ProviderId,
    ProviderInfo, ProviderLimits, RateLimits, ThreadEnvironment, ThreadEvent, ThreadId,
    ThreadStatus, TurnStatus, UserInput,
};
use qcc_plugin_host::{
    EnvironmentRequest, Notification, Outcome, PluginError, PluginHandle, PluginHost,
    PluginRequest, ProgramPaths, ThreadsAnswer, ThreadsCall, TranscriptionNews,
};
use qcc_protocol::Method;
use qcc_protocol::jsonrpc::{Request, Response, RpcError, codes};
use qcc_protocol::methods::{
    AgentListResult, Settings, THREAD_EVENT, THREAD_UPDATED, ThreadEventNotification, ThreadResult,
    ThreadUpdatedNotification,
};
use qcc_runtime::{Supervisor, UuidMint};
use qcc_store::Store;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;

use crate::terminals::Terminals;
use crate::user_file::UserFile;
use crate::{Config, plugins, settings};

mod agents;
mod archive;
mod attachments;
mod automations;
mod browser;
mod checkpoints;
mod children;
mod clones;
mod comments;
mod configuration;
mod desktop;
mod environments;
mod extensions;
mod files;
mod first_run;
mod fork;
mod limits;
mod listing;
mod mcp;
mod output;
mod prereviews;
mod prompt_helper;
mod push;
mod questions;
mod remote;
mod resume;
mod review_checks;
mod review_comments;
mod review_discussions;
mod review_submissions;
mod reviews;
mod rewind;
mod rpc;
mod secrets;
mod sessions;
mod skills;
mod stops;
mod terminals;
mod thread_events;
mod threads;
mod toggle;
mod voice;
mod waits;

/// Answers one request: on the connection it came from, or, for a step the daemon
/// takes on its own behalf, to the task waiting for it.
pub(crate) struct Responder(Reply);

enum Reply {
    Connection {
        out: UnboundedSender<String>,
        /// Absent for notifications, which get no answer.
        id: Option<Value>,
    },
    Internal(oneshot::Sender<Result<Value, RpcError>>),
}

impl Responder {
    pub(crate) fn new(out: UnboundedSender<String>, id: Option<Value>) -> Self {
        Self(Reply::Connection { out, id })
    }

    /// A responder whose answer arrives on the returned receiver instead of a
    /// connection, so the daemon can run a method as one step of a larger one.
    fn internal() -> (Self, oneshot::Receiver<Result<Value, RpcError>>) {
        let (sender, receiver) = oneshot::channel();
        (Self(Reply::Internal(sender)), receiver)
    }

    /// The connection the request came on, for a method that keeps sending to it.
    /// None for a step the daemon takes on its own.
    pub(crate) fn out(&self) -> Option<UnboundedSender<String>> {
        match &self.0 {
            Reply::Connection { out, .. } => Some(out.clone()),
            Reply::Internal(_) => None,
        }
    }

    pub(crate) fn reply<T: Serialize>(self, result: Result<T, RpcError>) {
        let result = result.and_then(|value| {
            serde_json::to_value(value)
                .map_err(|error| RpcError::new(codes::INTERNAL_ERROR, error.to_string()))
        });
        match self.0 {
            Reply::Connection { out, id } => {
                let Some(id) = id else { return };
                let response = match result {
                    Ok(value) => Response::ok(id, value),
                    Err(error) => Response::err(id, error),
                };
                let _ = out.send(serde_json::to_string(&response).expect("responses serialize"));
            }
            Reply::Internal(sender) => {
                let _ = sender.send(result);
            }
        }
    }
}

pub(crate) enum Action {
    Input,
    Steer,
    Resolve,
    Interrupt,
    Release,
    UpdateMcp,
    /// Stop the task with this id.
    StopTask(String),
    /// Compact the session's context, in a turn of the provider's own.
    Compact,
    /// Release, then start the conversation afresh: the old session's end belongs
    /// to the old conversation.
    Reset,
    Archive {
        force: bool,
    },
    /// Release, then go on with a rewind.
    Rewind(Box<rewind::PendingRewind>),
}

/// A worktree may have dependencies to install before it is ready.
const PREPARE_TIMEOUT: Duration = Duration::from_secs(20 * 60);
const REMOVE_TIMEOUT: Duration = Duration::from_secs(20 * 60);
const QUERY_TIMEOUT: Duration = Duration::from_secs(60);
/// A provider answers what is asked of its agent outside a session — its models,
/// skills, commands and rate limits — often by running the agent; past this the
/// answer is not coming.
const PROVIDER_QUERY_TIMEOUT: Duration = Duration::from_secs(30);

/// How far below a thread the user started agents may spawn agents: a guard
/// against an orchestrator that keeps delegating.
pub(crate) const MAX_SPAWN_DEPTH: usize = 4;

async fn call_environment(
    plugin: PluginHandle,
    environment: String,
    request: EnvironmentRequest,
    limit: Duration,
) -> Result<Outcome, PluginError> {
    let request = PluginRequest::Environment { environment, request };
    match tokio::time::timeout(limit, plugin.call(request)).await {
        Ok(result) => result,
        Err(_) => Err(PluginError::Rejected(format!(
            "the environment did not answer within {} s",
            limit.as_secs()
        ))),
    }
}

/// Whether an extension item kind belongs to a plugin: `<plugin-id>/<name>`.
fn owns_kind(plugin: &str, kind: &str) -> bool {
    kind.strip_prefix(plugin).is_some_and(|rest| rest.len() > 1 && rest.starts_with('/'))
}

fn environment_error(message: impl Into<String>) -> RpcError {
    RpcError::new(codes::ENVIRONMENT_ERROR, message)
}

pub(crate) enum Command {
    Rpc {
        connection: u64,
        method: String,
        params: Value,
        responder: Responder,
    },
    Disconnected {
        connection: u64,
    },
    Deltas {
        plugin: String,
        thread: ThreadId,
        deltas: Vec<Delta>,
    },
    PluginCrashed {
        plugin: String,
        reason: String,
    },
    SessionStartFinished {
        thread: ThreadId,
        resumed: bool,
        result: Result<Outcome, PluginError>,
    },
    CallFinished {
        thread: ThreadId,
        action: Action,
        result: Result<Outcome, PluginError>,
        responder: Option<Responder>,
    },
    /// `prompt` is the message that is waiting for the working directory.
    EnvironmentPrepared {
        thread: ThreadId,
        prompt: Option<UserInput>,
        result: Result<Outcome, PluginError>,
    },
    EnvironmentRemoved {
        thread: ThreadId,
        result: Result<Outcome, PluginError>,
        responder: Responder,
    },
    /// `input` is the message that waits for the checkpoint.
    CheckpointSaved {
        thread: ThreadId,
        environment: String,
        input: UserInput,
        result: Result<Outcome, PluginError>,
    },
    /// `thread.fork` with the files as they are now, once they are saved.
    ForkCheckpointSaved {
        fork: Box<fork::PendingFork>,
        result: Result<Outcome, PluginError>,
        responder: Responder,
    },
    /// The files of a rewind were saved and put back, or could not be.
    RewindFilesRestored {
        rewind: Box<rewind::PendingRewind>,
        result: Result<(qcc_domain::RestoredFiles, Vec<qcc_domain::ChangedFile>), String>,
    },
    /// A plugin's `threads` import. Answered on `reply`, which the plugin's thread
    /// blocks on.
    Threads {
        plugin: String,
        call: ThreadsCall,
        /// The plugin stops waiting soon after; a call this late is not run.
        deadline: Instant,
        reply: std::sync::mpsc::Sender<Result<ThreadsAnswer, String>>,
    },
    ModelsListed {
        provider: ProviderId,
        result: Result<Vec<ModelInfo>, String>,
        responder: Responder,
    },
    CommandsListed {
        key: (ProviderId, Option<String>),
        result: Result<Vec<AgentCommand>, String>,
        responder: Responder,
    },
    SkillsListed {
        key: (ProviderId, Option<String>),
        result: Result<Vec<AgentSkill>, String>,
        responder: Responder,
    },
    /// The time a thread waited for a usage limit to end may have come.
    ResumeDue {
        thread: ThreadId,
        at: u64,
    },
    /// Time to send on what the thread's running items printed.
    FlushOutput {
        thread: ThreadId,
    },
    LimitsRead {
        only: Option<ProviderId>,
        results: Vec<(ProviderId, Result<RateLimits, String>)>,
        responder: Responder,
    },
    /// Archive one thread of a tree being archived: a step of `thread.archive`
    /// with `descendants`.
    ArchiveStep {
        thread: ThreadId,
        force: bool,
        /// The run that follows the archive for its caller, if one does.
        run: Option<u64>,
        reply: oneshot::Sender<archive::StepOutcome>,
    },
    /// Archiving one thread of a `thread.archive` that reports its progress came to
    /// `result`, which `responder` passes on.
    ArchiveSettled {
        run: u64,
        thread: ThreadId,
        result: Result<Value, RpcError>,
        responder: Responder,
    },
    /// Every thread of a tree was archived, or refused, or kept for a refusal under it.
    TreeArchived {
        root: ThreadId,
        members: Vec<ThreadId>,
        report: archive::TreeReport,
        responder: Responder,
    },
    Notify {
        plugin: String,
        notification: Notification,
    },
    /// What a plugin tells of its recognizers.
    Voice {
        plugin: String,
        news: TranscriptionNews,
    },
    WaitTimedOut {
        waiter: u64,
    },
    /// Only the latest timer set counts.
    AutomationTick {
        generation: u64,
    },
    /// The rest of a step that waited for work off the core (the secrets worker).
    Continue(Box<dyn FnOnce(&mut Core) + Send>),
    Shutdown,
}

struct Waiter {
    id: u64,
    connection: u64,
    threads: Vec<ThreadId>,
    any: bool,
    /// Over once the turns end, background work or not (`ThreadWaitParams::turn`).
    turn: bool,
    responder: Responder,
}

/// Someone who asked to stop a task and hears once it ended.
struct StopWaiter {
    thread: ThreadId,
    task: String,
    /// The `task/stopping` event of their request, unless one was under way.
    asked_at: Option<u64>,
    responder: Responder,
}

struct Watch {
    plugin: String,
    thread: ThreadId,
}

/// Per-thread state that does not outlive the daemon process.
#[derive(Default)]
struct Session {
    starting: bool,
    /// The provider was asked to interrupt the turn or release the session and has
    /// not answered yet. Input meanwhile waits in the queue: delivered now, it could
    /// reach a session being torn down, or start a turn the answer then settles.
    stopping: bool,
    /// Deltas that arrived before the start was answered. They are applied after
    /// `session/started`, so the timeline reads in causal order.
    buffered: Vec<Delta>,
    /// An environment the thread moves into once its session is released: prepared
    /// earlier, the old session's last deltas would be taken for the new one's.
    prepare_after_release: Option<ThreadEnvironment>,
    /// The thread's MCP servers changed and its provider takes that only in a new
    /// session: release this one as soon as no turn runs.
    release_when_idle: bool,
    /// The provider is changing the session's MCP servers and has not answered yet.
    mcp_updating: bool,
    /// The thread's MCP servers changed while the session could not take it (it was
    /// starting, stopping or taking an earlier change): send them once it can.
    mcp_stale: bool,
    /// What qcc has to tell the agent with its next message: news since the
    /// session started. A new session is told everything anyway and drops them.
    notes: Vec<String>,
    /// The user asked to compact the context of a thread that had no session: ask
    /// once the one being started is up.
    compact_after_start: bool,
    /// A checkpoint of the files is being saved; the message that starts the next
    /// turn goes to the provider after it.
    checkpointing: bool,
    /// The thread is being rewound: its session released, its files put back.
    rewinding: bool,
    /// The files of the thread's directory are being taken on to another commit.
    updating: bool,
    /// A pre-review is being prepared, or its answer read: a turn of it is due, or what the
    /// last one came to.
    prereviewing: bool,
}

struct Subscriber {
    connection: u64,
    subscription: u64,
    out: UnboundedSender<String>,
}

pub(crate) struct Core {
    config: Config,
    commands: UnboundedSender<Command>,
    store: Store,
    supervisor: Supervisor,
    host: PluginHost,
    installed: Vec<plugins::Installed>,
    load_errors: HashMap<String, String>,
    sessions: HashMap<ThreadId, Session>,
    queued: HashSet<ThreadId>,
    /// Threads moving into an environment: if preparing it fails they stay where
    /// they were instead of failing.
    isolating: HashSet<ThreadId>,
    /// Threads on their way to the archive. They take no input meanwhile.
    archiving: HashSet<ThreadId>,
    archive_runs: HashMap<u64, archive::ArchiveRun>,
    /// The repositories cloned for reviews.
    clones: crate::clones::Clones,
    cloning: clones::Cloning,
    /// What people say of the changes under review.
    discussions: review_discussions::Discussions,
    checks: review_checks::Checks,
    next_archive_run: u64,
    subscribers: HashMap<ThreadId, Vec<Subscriber>>,
    watchers: Vec<Subscriber>,
    /// Threads whose printed output waits for its [`Command::FlushOutput`].
    output_due: HashSet<ThreadId>,
    /// The paired device of each remote connection; any other is the desktop's.
    connection_devices: HashMap<u64, String>,
    browser: browser::Browser,
    terminals: Terminals,
    waiters: Vec<Waiter>,
    next_waiter: u64,
    stop_waiters: Vec<StopWaiter>,
    watches: Vec<Watch>,
    child_reports: children::ChildReports,
    /// Turns that ended since plugins were last told, oldest first.
    turn_ends: Vec<(ThreadId, TurnStatus)>,
    /// Threads whose turn failed since the usage limits were last looked at.
    failed_turns: Vec<ThreadId>,
    /// Threads whose wait for a usage limit the user ended, by calling it off or by
    /// starting the conversation afresh: a later report of that limit must not bring
    /// it back. A new failed turn is a new cut-off.
    called_off_resumes: HashSet<ThreadId>,
    /// When the next thread of a provider may be resumed after a usage limit.
    resume_slots: HashMap<ProviderId, u64>,
    thread_events: thread_events::SeenThreads,
    skills: Vec<plugins::OfferedSkill>,
    /// Oldest first.
    projects: Vec<Project>,
    /// Oldest first.
    automations: Vec<Automation>,
    /// Counts the timers set for automations; a tick of an earlier one is ignored.
    automation_timer: u64,
    settings: Settings,
    settings_file: UserFile<Settings>,
    /// What watchers last heard of the agents.
    agents_told: Option<AgentListResult>,
    desktop: desktop::Stored,
    desktop_file: UserFile<desktop::Stored>,
    programs: ProgramPaths,
    /// What each provider said it offers, until asked to look again.
    models: HashMap<ProviderId, Vec<ModelInfo>>,
    /// The skills each provider's agent said it finds by itself, until asked again,
    /// by the working directory asked about (none: where the agent runs by default).
    agent_skills: HashMap<(ProviderId, Option<String>), Vec<AgentSkill>>,
    /// The slash commands each provider's agent runs, by working directory, like
    /// `agent_skills`.
    agent_commands: HashMap<(ProviderId, Option<String>), Vec<AgentCommand>>,
    paths: crate::paths::PathIndex,
    limits: BTreeMap<ProviderId, ProviderLimits>,
    /// Where the `qcc` CLI lives, put first on agents' `PATH` so they can use it.
    cli_dir: Option<PathBuf>,
    voice: voice::Recordings,
    vault: crate::secrets::Vault,
    secret_values: secrets::KnownValues,
    /// `secret.ask` calls waiting for the user, by the request they made.
    secret_asks: HashMap<qcc_domain::InteractionId, secrets::SecretAsk>,
    remote: crate::remote::Remote,
    push: crate::push::Push,
    /// The thread the user looks at on each connection that says so.
    attention: HashMap<u64, ThreadId>,
    /// The MCP proxy and its sign-ins.
    mcp: crate::mcp::Mcp,
    /// The OAuth MCP servers signed in, as sessions were last given them: what a
    /// change of signing in is compared with.
    mcp_signed_in: std::collections::BTreeSet<String>,
    /// Set when the journal cannot be written. The daemon stops rather than let
    /// memory and disk disagree.
    fatal: Option<anyhow::Error>,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub(crate) fn params<M: Method>(params: Value) -> Result<M::Params, RpcError> {
    // Methods without parameters may omit them.
    let params = if params.is_null() { Value::Object(Default::default()) } else { params };
    serde_json::from_value(params)
        .map_err(|error| RpcError::new(codes::INVALID_PARAMS, format!("{}: {error}", M::NAME)))
}

/// Send a notification on a connection. False once the connection is gone, so
/// callers can drop it from their lists.
pub(crate) fn notify(out: &UnboundedSender<String>, method: &str, params: impl Serialize) -> bool {
    let params = serde_json::to_value(params).expect("notifications serialize");
    let line = serde_json::to_string(&Request::notification(method, params))
        .expect("notifications serialize");
    out.send(line).is_ok()
}

fn thread_not_found(id: &ThreadId) -> RpcError {
    RpcError::new(codes::THREAD_NOT_FOUND, format!("thread {id} does not exist"))
}

impl Core {
    fn provider_of(
        &self,
        provider: &ProviderId,
    ) -> Result<(&PluginHandle, &ProviderInfo), RpcError> {
        self.host.provider(provider).ok_or_else(|| self.provider_missing(provider))
    }

    fn thread_result(&self, id: &ThreadId) -> Result<ThreadResult, RpcError> {
        let thread = self.supervisor.thread(id).cloned();
        thread.map(|thread| ThreadResult { thread }).ok_or_else(|| thread_not_found(id))
    }

    pub(crate) fn start(
        config: &Config,
        commands: UnboundedSender<Command>,
        terminals: Terminals,
    ) -> anyhow::Result<Self> {
        let store = Store::open(config.database())
            .with_context(|| format!("cannot open {}", config.database().display()))?;
        let (settings_file, settings) = settings::open(config.settings());
        let (desktop_file, desktop) = desktop::Stored::open(config.desktop());
        let programs = ProgramPaths::default();
        programs.set(settings.programs.iter().map(|(name, path)| (name.clone(), path.into())));
        let installed = plugins::install(config).context("cannot install plugins")?;
        let (host, load_errors) =
            plugins::load_all(config, &installed, &settings.disabled_plugins, &commands, &programs)
                .context("cannot load plugins")?;
        let skills = plugins::write_skills(config, &host);
        let cli_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(PathBuf::from))
            .filter(|dir| dir.join("qcc").is_file());

        let projects = store.projects()?;
        let automations = store.automations()?;
        let limits = store
            .provider_limits()?
            .into_iter()
            .map(|limits| (limits.provider.clone(), limits))
            .collect();
        let mut supervisor = Supervisor::new(|| Box::new(UuidMint));
        let mut queued = HashSet::new();
        let now = now_ms();
        for thread in store.threads()? {
            // Only a thread that was mid-turn or had something in the background has
            // anything open to settle, and only one with queued messages has a queue to
            // rebuild.
            let history = if thread.status == ThreadStatus::Active
                || thread.queued_inputs > 0
                || !thread.waits.is_empty()
            {
                store.events(&thread.id, 0)?
            } else {
                Vec::new()
            };
            let id = thread.id.clone();
            let settled = supervisor.recover(thread, history.iter().map(|e| &e.payload), now);
            if !settled.is_empty() {
                tracing::info!(thread = %id, "settled a turn interrupted by the last shutdown");
                store.append(&settled)?;
            }
            // Messages that were waiting behind the interrupted turn are still owed.
            if supervisor.engine(&id).is_ok_and(|engine| engine.has_queued_input()) {
                queued.insert(id);
            }
        }

        let (vault, migration) = crate::secrets::Vault::open(
            &config.secrets_dir(),
            config.secrets_backend,
            format!("qcc {}", config.data_dir.display()),
        );
        let remote =
            crate::remote::Remote::open(config.remote(), config.web_dir.clone(), commands.clone());
        let push = {
            let commands = commands.clone();
            let gone = move |device: String, endpoint| {
                let gone = move |core: &mut Core| core.push.gone(&device, &endpoint);
                let _ = commands.send(Command::Continue(Box::new(gone)));
            };
            crate::push::Push::open(
                config.push(),
                config.push_endpoints,
                |device| remote.is_paired(device),
                std::sync::Arc::new(gone),
            )
        };
        let mcp = {
            let commands = commands.clone();
            crate::mcp::Mcp::start(config.mcp_proxy(), vault.submitter(), move || {
                let changed = |core: &mut Core| core.mcp_auth_changed();
                let _ = commands.send(Command::Continue(Box::new(changed)));
            })
        };
        let mut core = Self {
            config: config.clone(),
            commands,
            store,
            supervisor,
            host,
            installed,
            load_errors,
            sessions: HashMap::new(),
            queued,
            archiving: HashSet::new(),
            archive_runs: HashMap::new(),
            clones: crate::clones::Clones::open(config.review_clones()),
            cloning: clones::Cloning::default(),
            discussions: review_discussions::Discussions::default(),
            checks: review_checks::Checks::default(),
            next_archive_run: 0,
            isolating: HashSet::new(),
            subscribers: HashMap::new(),
            watchers: Vec::new(),
            output_due: HashSet::new(),
            connection_devices: HashMap::new(),
            browser: browser::Browser::default(),
            terminals,
            waiters: Vec::new(),
            next_waiter: 0,
            stop_waiters: Vec::new(),
            watches: Vec::new(),
            child_reports: Default::default(),
            turn_ends: Vec::new(),
            failed_turns: Vec::new(),
            called_off_resumes: HashSet::new(),
            resume_slots: HashMap::new(),
            thread_events: None,
            skills,
            models: HashMap::new(),
            agent_skills: HashMap::new(),
            agent_commands: HashMap::new(),
            paths: crate::paths::PathIndex::default(),
            limits,
            projects,
            automations,
            automation_timer: 0,
            settings,
            settings_file,
            agents_told: None,
            desktop,
            desktop_file,
            programs,
            cli_dir,
            voice: voice::Recordings::default(),
            vault,
            secret_values: secrets::KnownValues::default(),
            secret_asks: HashMap::new(),
            remote,
            push,
            attention: HashMap::new(),
            mcp,
            mcp_signed_in: Default::default(),
            fatal: None,
        };
        core.settle_setup();
        core.load_secrets(migration);
        core.mcp_sync();
        core.remote.resume();
        let plugins: Vec<String> =
            core.host.plugins().iter().map(|plugin| plugin.id().to_owned()).collect();
        for plugin in plugins {
            core.post_plugin_settings(&plugin);
        }
        Ok(core)
    }

    pub(crate) async fn run(mut self, mut queue: UnboundedReceiver<Command>) -> anyhow::Result<()> {
        self.drain_queues();
        // Runs missed while the daemon was down are found by the first tick.
        self.arm_automations();
        self.rearm_resumes();
        self.start_cleaning();
        self.end_left_prompts();
        self.end_left_questions();
        self.settle_left_submissions();
        self.settle_left_comments();
        self.settle_left_checks();
        self.settle_checks();
        // Plugins following threads hear of changes from here on.
        self.report_thread_changes();
        while let Some(command) = queue.recv().await {
            if matches!(command, Command::Shutdown) {
                break;
            }
            // Streamed text and output change no thread's state: no need to look at
            // them all.
            let streamed = match &command {
                Command::FlushOutput { .. } | Command::Voice { .. } => true,
                Command::Deltas { deltas, .. } => deltas.iter().all(|delta| {
                    matches!(delta, Delta::ItemTextDelta { .. } | Delta::ItemOutputDelta { .. })
                }),
                _ => false,
            };
            self.handle(command);
            // Before the session goes: a thread on its way out of one takes no resume.
            self.schedule_resumes();
            // Before the queue: a message waiting for the turn goes to the new session.
            self.release_idle();
            self.drain_queues();
            self.settle_prereviews();
            self.settle_review_comments();
            self.settle_checks();
            self.settle_waits();
            self.settle_stops();
            self.report_children();
            self.browser_turns_ended();
            self.announce_turn_ends();
            if !streamed {
                self.report_thread_changes();
            }
            if let Some(error) = self.fatal.take() {
                self.finish_storing().await;
                return Err(error);
            }
        }
        self.shutdown();
        self.finish_storing().await;
        self.fatal.take().map_or(Ok(()), Err)
    }

    /// No provider session survives the daemon. Say so in the journal now instead of
    /// leaving it to the next start.
    fn shutdown(&mut self) {
        let ids: Vec<ThreadId> = self.supervisor.threads().map(|t| t.id.clone()).collect();
        let now = now_ms();
        for id in ids {
            let Ok(engine) = self.supervisor.engine(&id) else {
                continue;
            };
            let mut events = engine.force_settle(now);
            events.extend(engine.session_released(Some("daemon shutdown".into()), now));
            self.commit(events);
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Rpc { connection, method, params, responder } => {
                self.rpc(connection, &method, params, responder);
            }
            Command::Disconnected { connection } => {
                for subscribers in self.subscribers.values_mut() {
                    subscribers.retain(|subscriber| subscriber.connection != connection);
                }
                self.watchers.retain(|watcher| watcher.connection != connection);
                self.connection_devices.remove(&connection);
                self.attention.remove(&connection);
                self.waiters.retain(|waiter| waiter.connection != connection);
                self.secret_asks_disconnected(connection);
                self.browser_disconnected(connection);
                self.voice_disconnected(connection);
            }
            Command::Deltas { plugin, thread, deltas } => self.deltas(&plugin, thread, deltas),
            Command::PluginCrashed { plugin, reason } => self.plugin_crashed(&plugin, &reason),
            Command::SessionStartFinished { thread, resumed, result } => {
                self.session_start_finished(thread, resumed, result);
            }
            Command::CallFinished { thread, action, result, responder } => {
                self.call_finished(thread, action, result, responder);
            }
            Command::EnvironmentPrepared { thread, prompt, result } => {
                self.environment_prepared(thread, prompt, result);
            }
            Command::EnvironmentRemoved { thread, result, responder } => {
                self.environment_removed(thread, result, responder);
            }
            Command::CheckpointSaved { thread, environment, input, result } => {
                self.checkpoint_saved(thread, environment, input, result);
            }
            Command::ForkCheckpointSaved { fork, result, responder } => {
                self.fork_checkpoint_saved(*fork, result, responder);
            }
            Command::RewindFilesRestored { rewind, result } => {
                self.rewind_files_restored(*rewind, result);
            }
            Command::Threads { plugin, call, deadline, reply } => {
                let answer = if Instant::now() > deadline {
                    Err("the daemon was too busy to answer in time".to_owned())
                } else {
                    self.threads_call(&plugin, call)
                };
                let _ = reply.send(answer);
            }
            Command::ModelsListed { provider, result, responder } => {
                self.models_listed(provider, result, responder);
            }
            Command::CommandsListed { key, result, responder } => {
                self.commands_listed(key, result, responder);
            }
            Command::SkillsListed { key, result, responder } => {
                self.skills_listed(key, result, responder);
            }
            Command::FlushOutput { thread } => {
                self.output_due.remove(&thread);
                self.flush_output(&thread);
            }
            Command::ResumeDue { thread, at } => self.resume_due(thread, at),
            Command::LimitsRead { only, results, responder } => {
                self.limits_read(only, results, responder);
            }
            Command::ArchiveStep { thread, force, run, reply } => {
                self.archive_step(thread, force, run, reply);
            }
            Command::ArchiveSettled { run, thread, result, responder } => {
                self.archive_settled(run, &thread, result, responder);
            }
            Command::TreeArchived { root, members, report, responder } => {
                self.tree_archived(root, members, report, responder);
            }
            Command::Notify { plugin, notification } => self.notify_user(&plugin, notification),
            Command::Voice { plugin, news } => self.voice_news(&plugin, news),
            Command::WaitTimedOut { waiter } => {
                if let Some(index) = self.waiters.iter().position(|w| w.id == waiter) {
                    let waiter = self.waiters.remove(index);
                    self.answer_wait(waiter, true);
                }
            }
            Command::AutomationTick { generation } => self.automation_tick(generation),
            Command::Continue(step) => step(self),
            Command::Shutdown => {}
        }
    }

    /// Persist events, then tell the subscribers. Persisting comes first: a client
    /// never sees an event that a restart could lose.
    fn commit(&mut self, events: Vec<ThreadEvent>) {
        // After a failed write memory and disk already disagree: write nothing more,
        // and keep the first error, which is the cause.
        if events.is_empty() || self.fatal.is_some() {
            return;
        }
        if let Err(error) = self.store.append(&events) {
            self.fatal = Some(anyhow::Error::new(error).context("cannot write the journal"));
            return;
        }
        self.time_wakes(&events);
        if !self.watchers.is_empty() {
            let mut changed: Vec<&ThreadId> = Vec::new();
            for event in &events {
                let streamed = matches!(event.payload, EventPayload::ItemTextDelta { .. });
                if !streamed && !changed.contains(&&event.thread_id) {
                    changed.push(&event.thread_id);
                }
            }
            for id in changed {
                let Some(thread) = self.supervisor.thread(id) else {
                    continue;
                };
                self.watchers.retain(|watcher| {
                    let subscription = watcher.subscription;
                    let params = ThreadUpdatedNotification { subscription, thread: thread.clone() };
                    notify(&watcher.out, THREAD_UPDATED, params)
                });
            }
        }
        let mut resolved = Vec::new();
        let mut refused = Vec::new();
        for event in &events {
            match &event.payload {
                EventPayload::TurnCompleted { status, .. } => {
                    self.turn_ends.push((event.thread_id.clone(), *status));
                    if *status == TurnStatus::Failed {
                        self.called_off_resumes.remove(&event.thread_id);
                        self.failed_turns.push(event.thread_id.clone());
                    }
                }
                EventPayload::ConversationReset => {
                    self.called_off_resumes.insert(event.thread_id.clone());
                }
                EventPayload::InteractionResolved { interaction_id, resolution }
                    if self.secret_asks.contains_key(interaction_id) =>
                {
                    resolved.push((interaction_id.clone(), resolution.clone()));
                }
                EventPayload::TaskStopFailed { task, message } => {
                    refused.push((event.thread_id.clone(), task.id.clone(), message.clone()));
                }
                _ => {}
            }
        }
        for event in events {
            let Some(subscribers) = self.subscribers.get_mut(&event.thread_id) else {
                continue;
            };
            subscribers.retain(|subscriber| {
                let subscription = subscriber.subscription;
                let params = ThreadEventNotification { subscription, event: event.clone() };
                notify(&subscriber.out, THREAD_EVENT, params)
            });
        }
        self.settle_secret_asks(resolved);
        for (thread, task, message) in refused {
            self.stop_refused(&thread, &task, &message);
        }
    }
}
