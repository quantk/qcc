//! Codex provider: one `codex app-server` per thread, JSON-RPC over stdio. The dialect lives in
//! the pure [`bridge`]; this file only moves bytes between the process and the bridge.

pub mod bridge;
pub mod folders;
pub mod limits;
pub mod memory;
pub mod models;
mod probe;
pub mod skills;

use qcc_plugin_sdk::prelude::*;
use qcc_plugin_sdk::stdio::{Probes, Sessions};

use bridge::{Bridge, Config};

const PROGRAM: &str = "codex";

#[derive(Default)]
struct Codex {
    sessions: Sessions<Bridge>,
    probes: Probes,
}

impl Provider for Codex {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: "codex".into(),
            name: "Codex".into(),
            icon: Some(include_str!("../icon.svg").into()),
            capabilities: ProviderCapabilities {
                resume: true,
                steer: true,
                permission_modes: vec![
                    PermissionMode::ReadOnly,
                    PermissionMode::Ask,
                    PermissionMode::AcceptEdits,
                    PermissionMode::Auto,
                    PermissionMode::Full,
                ],
                // Codex reads its MCP servers only when a thread starts.
                mcp_live: false,
                compact: true,
                list_skills: true,
                list_commands: false,
                context_usage: false,
                // Codex reads images from their files (`localImage`), not from the bytes.
                images: true,
                rate_limits: true,
                fork: ForkSupport::Any,
                native_memory: NativeMemory::Switchable,
                read_native_memory: true,
                list_folders: true,
                live_output: true,
            },
            program: Some(AgentProgram {
                name: "codex".into(),
                install: "curl -fsSL https://chatgpt.com/codex/install.sh | sh".into(),
                url: Some("https://github.com/openai/codex".into()),
            }),
        }
    }

    fn start(&mut self, start: SessionStart) -> Result<SessionStarted, String> {
        let context = session_context(&start);
        let process = process::spawn(&process::SpawnOptions {
            program: PROGRAM.into(),
            args: vec!["app-server".into()],
            env: start.env,
            cwd: Some(start.cwd.clone()),
            workload: Some(start.thread.clone()),
        })?;
        let (bridge, handshake) = Bridge::new(Config {
            cwd: start.cwd,
            model: start.model,
            resume: start.resume.clone(),
            fork_at: start.fork_at.clone(),
            mode: start.permission_mode,
            instructions: context,
            effort: start.effort,
            writable_roots: start.extra_dirs,
            mcp_servers: start.mcp_servers,
            memory_off: !start.native_memory,
        });
        self.sessions.insert(&start.thread, process, bridge);

        deltas::emit(&start.thread, &[Delta::SessionReset])?;
        self.sessions.apply(&start.thread, handshake)?;
        if let Some(prompt) = &start.prompt {
            // Held by the bridge until the agent finished its handshake.
            let prompt = message(prompt, &start.prompt_notes, &start.prompt_attachments, true);
            self.sessions.run(&start.thread, |bridge| bridge.prompt_message(&prompt))?;
        }
        // A new thread or fork is named by the agent after the handshake; the bridge reports it
        // with `session-identity`.
        Ok(SessionStarted { provider_session: start.resume.filter(|_| start.fork_at.is_none()) })
    }

    fn input(&mut self, input: ThreadInput) -> Result<(), String> {
        let message = message(&input.text, &input.notes, &input.attachments, true);
        self.sessions.run(&input.thread, |bridge| bridge.prompt_message(&message))
    }

    fn steer(&mut self, input: ThreadInput) -> Result<(), String> {
        let message = message(&input.text, &input.notes, &input.attachments, true);
        self.sessions.run(&input.thread, |bridge| bridge.steer_message(&message))
    }

    fn compact(&mut self, thread: String) -> Result<(), String> {
        self.sessions.run(&thread, Bridge::compact)
    }

    fn interrupt(&mut self, thread: String) -> Result<(), String> {
        let Ok(bridge) = self.sessions.bridge(&thread) else { return Ok(()) };
        let output = bridge.interrupt();
        self.sessions.apply(&thread, output)
    }

    fn stop_task(&mut self, stop: TaskStop) -> Result<(), String> {
        let output = self.sessions.bridge(&stop.thread)?.stop_task(&stop.task)?;
        self.sessions.apply(&stop.thread, output)
    }

    fn stop(&mut self, thread: String) -> Result<(), String> {
        let Some(mut bridge) = self.sessions.kill(&thread) else { return Ok(()) };
        deltas::emit(&thread, &bridge.stopped())
    }

    fn resolve_interaction(&mut self, answer: InteractionAnswer) -> Result<(), String> {
        let output = self
            .sessions
            .bridge(&answer.thread)?
            .resolve(&answer.request_id, &answer.resolution)?;
        self.sessions.apply(&answer.thread, output)
    }

    fn models(&mut self) -> Result<Reply<Vec<ModelInfo>>, String> {
        self.probe(models::requests(), models::probe())
    }

    fn skills(&mut self, cwd: Option<String>) -> Result<Reply<Vec<AgentSkill>>, String> {
        let requests = skills::requests(cwd.as_deref());
        self.probe_in(cwd, requests, skills::probe())
    }

    fn rate_limits(&mut self) -> Result<Reply<RateLimits>, String> {
        self.probe(limits::requests(), limits::probe())
    }

    fn read_native_memory(&mut self) -> Result<Reply<NativeMemoryReport>, String> {
        Ok(Reply::Now(memory::read_host()))
    }

    fn folders(&mut self) -> Result<Reply<Vec<AgentFolder>>, String> {
        Ok(Reply::Now(folders::list(&qcc_plugin_sdk::home::HostHome)))
    }
}

impl Codex {
    fn probe<T>(
        &mut self,
        stdin: Vec<String>,
        parser: probe::ListProbe,
    ) -> Result<Reply<T>, String> {
        self.probe_in(None, stdin, parser)
    }

    fn probe_in<T>(
        &mut self,
        cwd: Option<String>,
        stdin: Vec<String>,
        parser: probe::ListProbe,
    ) -> Result<Reply<T>, String> {
        let options = process::SpawnOptions {
            program: PROGRAM.into(),
            args: vec!["app-server".into()],
            env: Vec::new(),
            cwd,
            workload: None,
        };
        Ok(Reply::Later(self.probes.start(&options, &stdin, Box::new(parser))?))
    }
}

impl Plugin for Codex {
    fn providers(&mut self) -> Vec<&mut dyn Provider> {
        vec![self]
    }

    fn on_process(&mut self, event: ProcessEvent) {
        if let Some(event) = self.probes.on_process(event) {
            self.sessions.on_process(event);
        }
    }

    fn on_timer(&mut self, timer: u64) {
        self.probes.on_timer(timer);
    }
}

qcc_plugin_sdk::export_plugin!(Codex);
