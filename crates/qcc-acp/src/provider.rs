//! Shared Agent Client Protocol plugin runner.
//!
//! Each ACP provider plugin defines one or more [`Agent`] descriptors and delegates [`Plugin`]
//! callbacks to [`Acp`].

use std::collections::HashMap;

use qcc_plugin_sdk::home::{Home, HostHome};
use qcc_plugin_sdk::prelude::*;
use qcc_plugin_sdk::stdio::{ProbeParser, Probes, Sessions, exit_reason};

use crate::bridge::{Bridge, Config, McpStdioBridge, Prompt};
use crate::catalog::{Catalog, Fs, Place};
use crate::dialect::{Dialect, Launch, Launched};
use crate::listing::{Listing, Listings};
use crate::models::{self, ModelTable, ModelsListing};

pub type ExtraArgs = fn(Option<PermissionMode>) -> &'static [&'static str];
pub type PermissionEnv =
    fn(PermissionMode, Option<u64>, &mut Vec<(String, String)>) -> Option<String>;

pub struct SessionUsage {
    pub before: u64,
    /// Followed by the session id; prints what `parse` reads.
    pub args: &'static [&'static str],
    pub parse: fn(&[u8]) -> Result<TokenUsage, String>,
}

/// Static description of an ACP-speaking CLI agent.
pub struct Agent {
    pub id: &'static str,
    pub name: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// Extra CLI arguments appended for a session's permission mode.
    pub extra_args: Option<ExtraArgs>,
    /// The arguments that make it print its version, for what has to be decided before a session
    /// can tell it: how to list the models, the rules of `permission_env`.
    pub version_args: Option<&'static [&'static str]>,
    /// How to list its models without a session, by its major version (`None`: not known).
    pub models: Option<fn(Option<u64>) -> ModelsListing>,
    /// The modes qcc offers. The bridge answers the agent's permission requests by the mode;
    /// `permission_env` makes the agent ask about what the mode wants asked.
    pub permission_modes: &'static [PermissionMode],
    /// Sets the agent's own rules for a mode in its environment, for its major version as last
    /// learned; returns a warning for the user.
    pub permission_env: Option<PermissionEnv>,
    /// Warning shown in the timeline whenever a session starts (for example, a flag the agent
    /// always requires that widens trust).
    pub start_warning: Option<&'static str>,
    /// Maps a qcc [`PermissionMode`] to the session's ACP `mode` config option value.
    pub session_mode: Option<fn(PermissionMode) -> Option<&'static str>>,
    /// The variable that sets the password of the agent's local server, given a fresh random one
    /// per process: other programs on the machine must not drive the agent through it.
    pub server_password_env: Option<&'static str>,
    /// For an agent whose prompt `usage` counts only the turn's last model request, in versions
    /// whose major (of `agentInfo.version`) is below `before`: how to read what the whole session
    /// spent.
    pub session_usage: Option<SessionUsage>,
    /// ACP's `session/fork` takes no point: it copies the whole session as it is now.
    pub fork: bool,
    /// The prompt that makes the agent compact its context (ACP has no request for it). `None`:
    /// it cannot.
    pub compact_command: Option<&'static str>,
    /// How the titles of the sessions it has not named yet start.
    pub untitled_prefix: Option<&'static str>,
    pub icon: Option<&'static str>,
    /// For listing skills and commands without a session.
    pub catalog: Option<&'static Catalog>,
    /// How to install its program, and where that is described.
    pub install: &'static str,
    pub url: Option<&'static str>,
    /// How to learn the folders the user worked in with it. `None`: it cannot be.
    pub folders: Option<&'static Folders>,
    /// It sends what a command prints while the command runs, for every command.
    pub live_output: bool,
    pub dialect: Dialect,
}

/// Where the folders the user worked in with an agent are read. What both say is
/// given; a folder told twice is one for the daemon.
pub struct Folders {
    /// What the agent's files say.
    pub files: Option<fn(&dyn Home) -> Vec<AgentFolder>>,
    /// What its CLI prints, for what no file read here tells.
    pub command: Option<FoldersCommand>,
}

pub struct FoldersCommand {
    pub args: &'static [&'static str],
    pub env: &'static [(&'static str, &'static str)],
    /// Reads the whole of what it printed.
    pub parse: fn(&str) -> Result<Vec<AgentFolder>, String>,
}

/// The answer of a [`FoldersCommand`], with what the files said.
struct FoldersProbe {
    agent: &'static str,
    parse: fn(&str) -> Result<Vec<AgentFolder>, String>,
    output: String,
    read: Vec<AgentFolder>,
}

impl ProbeParser for FoldersProbe {
    fn on_line(&mut self, line: &str) -> Option<Result<Outcome, String>> {
        self.output.push_str(line);
        self.output.push('\n');
        None
    }

    fn exited(&mut self, code: Option<i32>, stderr: Option<&str>) -> Result<Outcome, String> {
        let told = match code {
            Some(0) => (self.parse)(&self.output),
            _ => Err(exit_reason(self.agent, code, stderr)),
        };
        folders_of(told, std::mem::take(&mut self.read)).map(Outcome::Folders)
    }
}

/// What a command told, added to what the files said. Its failure is the answer's
/// only when the files said nothing.
fn folders_of(
    told: Result<Vec<AgentFolder>, String>,
    mut read: Vec<AgentFolder>,
) -> Result<Vec<AgentFolder>, String> {
    match told {
        Ok(told) => {
            read.extend(told);
            Ok(read)
        }
        Err(error) if read.is_empty() => Err(error),
        Err(error) => {
            log::warn(format!("some folders may be missing: {error}"));
            Ok(read)
        }
    }
}

struct HostFs {
    cwd: Option<String>,
}

impl HostFs {
    fn root(&self, place: Place) -> Option<files::Root> {
        match place {
            Place::Home => Some(files::Root::Home),
            Place::Project => self.cwd.clone().map(files::Root::WorkingDir),
        }
    }
}

impl Fs for HostFs {
    fn list(&self, place: Place, dir: &str) -> Vec<String> {
        let Some(root) = self.root(place) else { return Vec::new() };
        files::list(&root, dir).unwrap_or_else(|error| {
            log::debug(format!("cannot list {dir}: {error}"));
            Vec::new()
        })
    }

    fn read(&self, place: Place, path: &str) -> Option<String> {
        let root = self.root(place)?;
        files::read(&root, path).ok().flatten()
    }
}

/// Shared [`Plugin`] implementation driving one or more [`Agent`] definitions.
pub struct Acp {
    agents: &'static [Agent],
    providers: Vec<AcpProvider>,
}

impl Acp {
    #[must_use]
    pub fn new(agents: &'static [Agent]) -> Self {
        Self { agents, providers: Vec::new() }
    }

    pub fn providers(&mut self) -> Vec<&mut dyn Provider> {
        if self.providers.is_empty() {
            self.providers = self
                .agents
                .iter()
                .map(|agent| AcpProvider {
                    agent,
                    sessions: Sessions::default(),
                    probes: Probes::default(),
                    listings: Listings::default(),
                    models: ModelTable::default(),
                    envs: HashMap::new(),
                    usage_reads: HashMap::new(),
                    version: None,
                    version_reads: HashMap::new(),
                })
                .collect();
        }
        self.providers.iter_mut().map(|provider| provider as &mut dyn Provider).collect()
    }

    pub fn on_process(&mut self, mut event: ProcessEvent) {
        for provider in &mut self.providers {
            let unclaimed = provider
                .probes
                .on_process(event)
                .and_then(|event| provider.listings.on_process(event))
                .and_then(|event| provider.on_usage_read(event))
                .and_then(|event| provider.on_version_read(event));
            match unclaimed {
                Some(unclaimed) => event = unclaimed,
                None => return,
            }
        }
        let process = event.process();
        if let Some(provider) = self.providers.iter_mut().find(|p| p.sessions.owns(process)) {
            provider.sessions.on_process(event);
            provider.learn_version();
            provider.read_usage();
        }
    }

    pub fn on_timer(&mut self, timer: u64) {
        for provider in &mut self.providers {
            if provider.probes.on_timer(timer) || provider.listings.on_timer(timer) {
                return;
            }
        }
    }
}

struct AcpProvider {
    agent: &'static Agent,
    sessions: Sessions<Bridge>,
    probes: Probes,
    /// Model listings that go through a session (`Dialect::models_from_session`).
    listings: Listings,
    /// Filled by the model listing, read by the sessions.
    models: ModelTable,
    /// Each session's environment, for the programs run about it.
    envs: HashMap<String, Vec<(String, String)>>,
    /// Running `session_usage` reads by process: the thread and the output so far.
    usage_reads: HashMap<u64, (String, Vec<u8>)>,
    /// The agent's major version, once a version read or a session told it.
    version: Option<u64>,
    /// Running version reads by process: the output so far. Each is a model listing's first step
    /// (a fraction of a second); the listing answers the request deferred with the read's process
    /// id.
    version_reads: HashMap<u64, Vec<u8>>,
}

impl Provider for AcpProvider {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: self.agent.id.into(),
            name: self.agent.name.into(),
            icon: self.agent.icon.map(Into::into),
            capabilities: ProviderCapabilities {
                resume: true,
                // The protocol has no way to add input to a running prompt.
                steer: false,
                permission_modes: self.agent.permission_modes.to_vec(),
                // ACP has no way to turn a server off; qcc's are left out instead.
                mcp_live: false,
                compact: self.agent.compact_command.is_some(),
                // Read from the agent's folders: ACP tells them only in a session.
                list_skills: self.agent.catalog.is_some(),
                list_commands: self.agent.catalog.is_some(),
                context_usage: false,
                // As images when the agent and the model say they take them, by path otherwise.
                images: true,
                rate_limits: false,
                // `session/fork` copies the whole session: only from its latest turn.
                fork: if self.agent.fork { ForkSupport::Latest } else { ForkSupport::None },
                // ACP agents do not expose a switchable native memory setting here.
                native_memory: NativeMemory::None,
                read_native_memory: false,
                list_folders: self.agent.folders.is_some(),
                live_output: self.agent.live_output,
            },
            program: Some(AgentProgram {
                name: self.agent.program.into(),
                install: self.agent.install.into(),
                url: self.agent.url.map(Into::into),
            }),
        }
    }

    fn start(&mut self, mut start: SessionStart) -> Result<SessionStarted, String> {
        let (skills, listed) = std::mem::take(&mut start.skills)
            .into_iter()
            .partition::<Vec<_>, _>(self.agent.dialect.loads_skill);
        start.skills = listed;
        let context = session_context(&start);
        let mut env = start.env;
        let mut warnings = Vec::new();
        if let Some(warning) = self.agent.start_warning {
            warnings.push(warning.to_owned());
        }
        if let (Some(mode), Some(apply)) = (start.permission_mode, self.agent.permission_env) {
            warnings.extend(apply(mode, self.version, &mut env));
        }
        if let Some(name) = self.agent.server_password_env {
            env.retain(|(set, _)| set != name);
            env.push((name.to_owned(), password()?));
        }
        let mut args: Vec<String> = self.agent.args.iter().map(|arg| (*arg).to_owned()).collect();
        if let Some(extra) = self.agent.extra_args {
            args.extend(extra(start.permission_mode).iter().map(|arg| (*arg).to_owned()));
        }
        let launched = (self.agent.dialect.launch)(&Launch {
            mode: start.permission_mode,
            resume: start.resume.is_some(),
            listing: false,
            extra_dirs: &start.extra_dirs,
            skills: &skills,
        })?;
        add(&mut args, &mut env, &launched);
        let process = process::spawn(&process::SpawnOptions {
            program: self.agent.program.into(),
            args,
            env: env.clone(),
            cwd: Some(start.cwd.clone()),
            workload: Some(start.thread.clone()),
        })?;
        let mcp_stdio = mcp_stdio_bridge(&env);
        self.envs.insert(start.thread.clone(), env);
        let session_mode =
            self.agent.session_mode.and_then(|map| start.permission_mode.and_then(map));
        let (bridge, handshake) = Bridge::new(Config {
            agent: self.agent.name,
            cwd: start.cwd,
            model: start.model,
            effort: start.effort,
            session_mode,
            resume: start.resume.clone(),
            fork: start.fork_at.is_some(),
            mode: start.permission_mode,
            // ACP has no extra directories: the agent is told of them instead.
            context,
            mcp_servers: start.mcp_servers,
            mcp_stdio,
            compact_command: self.agent.compact_command,
            untitled_prefix: self.agent.untitled_prefix,
            models: self.models.clone(),
            last_request_usage_before: self.agent.session_usage.as_ref().map(|usage| usage.before),
            dialect: self.agent.dialect,
        });
        self.sessions.insert(&start.thread, process, bridge);

        deltas::emit(&start.thread, &[Delta::SessionReset])?;
        let warnings: Vec<Delta> = warnings.into_iter().map(Delta::ProviderWarning).collect();
        deltas::emit(&start.thread, &warnings)?;
        self.sessions.apply(&start.thread, handshake)?;
        if let Some(prompt) = &start.prompt {
            // Held by the bridge until the agent finished its handshake.
            let prompt = Prompt {
                text: prompt.clone(),
                notes: start.prompt_notes,
                attachments: start.prompt_attachments,
            };
            self.sessions.run(&start.thread, |bridge| bridge.prompt_with(prompt))?;
        }
        // A new session or fork is named by the agent after the handshake; the bridge reports it
        // with `session-identity`.
        Ok(SessionStarted { provider_session: start.resume.filter(|_| start.fork_at.is_none()) })
    }

    fn input(&mut self, input: ThreadInput) -> Result<(), String> {
        let prompt =
            Prompt { text: input.text, notes: input.notes, attachments: input.attachments };
        self.sessions.run(&input.thread, |bridge| bridge.prompt_with(prompt))
    }

    fn compact(&mut self, thread: String) -> Result<(), String> {
        self.sessions.run(&thread, Bridge::compact)
    }

    fn interrupt(&mut self, thread: String) -> Result<(), String> {
        let Ok(bridge) = self.sessions.bridge(&thread) else { return Ok(()) };
        let output = bridge.interrupt();
        self.sessions.apply(&thread, output)
    }

    fn stop(&mut self, thread: String) -> Result<(), String> {
        self.envs.remove(&thread);
        let Some(mut bridge) = self.sessions.kill(&thread) else { return Ok(()) };
        deltas::emit(&thread, &bridge.stopped())
    }

    fn resolve_interaction(&mut self, answer: InteractionAnswer) -> Result<(), String> {
        let bridge = self.sessions.bridge(&answer.thread)?;
        let output = bridge.resolve(&answer.request_id, &answer.resolution)?;
        self.sessions.apply(&answer.thread, output)
    }

    fn skills(&mut self, cwd: Option<String>) -> Result<Reply<Vec<AgentSkill>>, String> {
        let Some(catalog) = self.agent.catalog else { return Ok(Reply::Now(Vec::new())) };
        let project = cwd.is_some();
        Ok(Reply::Now(catalog.skills(&HostFs { cwd }, project)))
    }

    fn commands(&mut self, cwd: Option<String>) -> Result<Reply<Vec<AgentCommand>>, String> {
        let Some(catalog) = self.agent.catalog else { return Ok(Reply::Now(Vec::new())) };
        let project = cwd.is_some();
        Ok(Reply::Now(catalog.commands(&HostFs { cwd }, project)))
    }

    fn folders(&mut self) -> Result<Reply<Vec<AgentFolder>>, String> {
        let Some(folders) = self.agent.folders else { return Ok(Reply::Now(Vec::new())) };
        let read = folders.files.map(|read| read(&HostHome)).unwrap_or_default();
        let Some(command) = &folders.command else { return Ok(Reply::Now(read)) };
        let mut options = self.options(command.args);
        options.env =
            command.env.iter().map(|(name, value)| ((*name).into(), (*value).into())).collect();
        let probe = FoldersProbe {
            agent: self.agent.name,
            parse: command.parse,
            output: String::new(),
            read: read.clone(),
        };
        match self.probes.start(&options, &[], Box::new(probe)) {
            Ok(token) => Ok(Reply::Later(token)),
            Err(error) => folders_of(Err(error), read).map(Reply::Now),
        }
    }

    fn models(&mut self) -> Result<Reply<Vec<ModelInfo>>, String> {
        if self.agent.dialect.models_from_session {
            return Ok(Reply::Later(self.list_models_in_session()?));
        }
        if self.agent.models.is_none() {
            return Ok(Reply::Now(Vec::new()));
        }
        // Read every time: the agent may have been upgraded since it was last listed.
        if let Some(args) = self.agent.version_args {
            let process = process::spawn(&self.options(args))?;
            if let Err(error) = process::close_stdin(process) {
                let _ = process::kill(process);
                return Err(error);
            }
            self.version_reads.insert(process, Vec::new());
            return Ok(Reply::Later(process));
        }
        let (options, probe) = self.models_probe();
        Ok(Reply::Later(self.probes.start(&options, &[], probe)?))
    }
}

impl AcpProvider {
    fn options(&self, args: &[&str]) -> process::SpawnOptions {
        process::SpawnOptions {
            program: self.agent.program.into(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            env: Vec::new(),
            cwd: None,
            workload: None,
        }
    }

    fn list_models_in_session(&mut self) -> Result<u64, String> {
        let launched = (self.agent.dialect.launch)(&Launch {
            mode: None,
            resume: false,
            listing: true,
            extra_dirs: &[],
            skills: &[],
        })?;
        let mut options = self.options(self.agent.args);
        add(&mut options.args, &mut options.env, &launched);
        let cwd = launched.listing_cwd.ok_or("the listing's session has no working directory")?;
        options.cwd = Some(cwd.clone());
        let (listing, initialize) = Listing::new(self.agent.name, cwd, self.agent.dialect.model_id);
        self.listings.start(&options, listing, &initialize)
    }

    /// The model listing for the version known now.
    fn models_probe(&self) -> (process::SpawnOptions, Box<dyn ProbeParser>) {
        let listing = self.agent.models.map(|listing| listing(self.version));
        let (args, format) = listing
            .map_or((&[][..], models::Format::Lines), |listing| (listing.args, listing.format));
        (self.options(args), models::probe(format, self.agent.name, self.models.clone()))
    }

    /// A process event of a version read; returns it back when it is not one. When the read ends,
    /// the model listing it was for starts.
    fn on_version_read(&mut self, event: ProcessEvent) -> Option<ProcessEvent> {
        let Some(output) = self.version_reads.get_mut(&event.process()) else {
            return Some(event);
        };
        match event {
            ProcessEvent::Stdout { data, .. } => output.extend_from_slice(&data),
            ProcessEvent::Stderr { .. } => {}
            ProcessEvent::Exit { process, code, .. } => {
                let output = self.version_reads.remove(&process)?;
                let major = models::major_version(&String::from_utf8_lossy(&output));
                match (code, major) {
                    (Some(0), Some(major)) => self.version = Some(major),
                    // The listing for older versions is tried; its own error says more.
                    _ => log::warn(format!(
                        "cannot tell the version of {} (exit {code:?})",
                        self.agent.name
                    )),
                }
                let (options, probe) = self.models_probe();
                if let Err(error) = self.probes.start_answering(process, &options, &[], probe) {
                    let _ = completions::complete(process, Err(&error));
                }
            }
        }
        None
    }

    /// Sessions tell the agent's version in their handshake; the next session's rules use it.
    fn learn_version(&mut self) {
        let told = self.sessions.bridges_mut().find_map(|(_, bridge)| bridge.agent_major());
        if told.is_some() {
            self.version = told;
        }
    }

    /// Start reading what the sessions that asked for it spent.
    fn read_usage(&mut self) {
        let Some(usage) = &self.agent.session_usage else { return };
        let asked: Vec<(String, String)> = self
            .sessions
            .bridges_mut()
            .filter_map(|(thread, bridge)| Some((thread.to_owned(), bridge.take_usage_read()?)))
            .collect();
        for (thread, session) in asked {
            let mut args: Vec<String> = usage.args.iter().map(|arg| (*arg).to_owned()).collect();
            args.push(session);
            let options = process::SpawnOptions {
                program: self.agent.program.into(),
                args,
                env: self.envs.get(&thread).cloned().unwrap_or_default(),
                cwd: None,
                workload: None,
            };
            let started = process::spawn(&options).and_then(|process| {
                process::close_stdin(process)?;
                Ok(process)
            });
            match started {
                Ok(process) => {
                    self.usage_reads.insert(process, (thread, Vec::new()));
                }
                Err(error) => self.usage_read(&thread, Err(error)),
            }
        }
    }

    /// A process event of a usage read; returns it back when it is not one.
    fn on_usage_read(&mut self, event: ProcessEvent) -> Option<ProcessEvent> {
        let Some((_, output)) = self.usage_reads.get_mut(&event.process()) else {
            return Some(event);
        };
        match event {
            ProcessEvent::Stdout { data, .. } => output.extend_from_slice(&data),
            ProcessEvent::Stderr { .. } => {}
            ProcessEvent::Exit { process, code, .. } => {
                let (thread, output) = self.usage_reads.remove(&process)?;
                let parse = self.agent.session_usage.as_ref().map(|usage| usage.parse);
                let read = match (code, parse) {
                    (Some(0), Some(parse)) => parse(&output),
                    _ => Err(exit_reason(self.agent.name, code, None)),
                };
                self.usage_read(&thread, read);
            }
        }
        None
    }

    fn usage_read(&mut self, thread: &str, read: Result<TokenUsage, String>) {
        if let Err(error) = &read {
            log::warn(format!("cannot read what the session of {thread} spent: {error}"));
        }
        let Ok(bridge) = self.sessions.bridge(thread) else { return };
        let deltas = bridge.session_usage(read.ok());
        if let Err(error) = deltas::emit(thread, &deltas) {
            log::warn(format!("cannot report usage of {thread}: {error}"));
        }
    }
}

/// Puts what a dialect's launch asks for on top of the arguments and the environment.
fn add(args: &mut Vec<String>, env: &mut Vec<(String, String)>, launched: &Launched) {
    args.extend(launched.args.iter().cloned());
    for (name, value) in &launched.env {
        env.retain(|(set, _)| set != name);
        env.push((name.clone(), value.clone()));
    }
}

/// `qcc mcp connect` for an agent that takes only stdio MCP servers, from the variables
/// qcc gives every session: the CLI (`QCC_BIN`, else `qcc` on the `PATH`), the daemon's
/// socket and the thread. `None` without a socket to reach.
fn mcp_stdio_bridge(env: &[(String, String)]) -> Option<McpStdioBridge> {
    let value = |name: &str| env.iter().rev().find(|(set, _)| set == name).map(|(_, v)| v.clone());
    let socket = value("QCC_SOCKET")?;
    let mut bridge_env = vec![("QCC_SOCKET".to_owned(), socket)];
    if let Some(thread) = value("QCC_THREAD_ID") {
        bridge_env.push(("QCC_THREAD_ID".to_owned(), thread));
    }
    Some(McpStdioBridge {
        program: value("QCC_BIN").unwrap_or_else(|| "qcc".to_owned()),
        env: bridge_env,
    })
}

/// A fresh random password, as hex.
fn password() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("no randomness for a password: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
