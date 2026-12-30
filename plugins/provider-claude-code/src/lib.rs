//! Claude Code provider: one `claude -p` process per thread, speaking stream-json both
//! ways. The dialect lives in the pure [`bridge`]; this file only moves bytes.

pub mod bridge;
pub mod commands;
pub mod folders;
pub mod limits;
pub mod memory;
pub mod models;
pub mod output;
mod probe;
pub mod skills;
pub mod subagents;
pub mod tasks;
pub mod waits;

use qcc_plugin_sdk::prelude::*;
use qcc_plugin_sdk::stdio::{Probes, Sessions};

use bridge::Bridge;
use tasks::Tasks;

const PROGRAM: &str = "claude";

/// Turns Claude Code's auto memory off for one run, its reading and its writing. A
/// value the user set for the agent in qcc wins.
const DISABLE_AUTO_MEMORY: &str = "CLAUDE_CODE_DISABLE_AUTO_MEMORY";

/// `dontAsk` refuses whatever is not allowed here without asking. `--restricted` keeps
/// the user's settings files out, so their allow rules cannot loosen read-only mode.
fn read_only_args() -> Vec<String> {
    let mut args: Vec<String> =
        ["--permission-mode", "dontAsk", "--restricted", "--tools", "Read,Grep,Glob,Bash"]
            .map(String::from)
            .into();
    args.push("--allowedTools".into());
    args.extend(
        qcc_plugin_sdk::READ_ONLY_COMMANDS.iter().map(|command| format!("Bash({command}:*)")),
    );
    args
}

#[derive(Default)]
struct ClaudeCode {
    sessions: Sessions<Bridge>,
    probes: Probes,
    todo_tools: bool,
    /// The timer for the next look at the files commands print to.
    follow: Option<u64>,
}

impl Provider for ClaudeCode {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: "claude-code".into(),
            name: "Claude Code".into(),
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
                mcp_live: true,
                compact: true,
                list_skills: true,
                list_commands: true,
                context_usage: true,
                images: true,
                rate_limits: true,
                fork: ForkSupport::Any,
                native_memory: NativeMemory::Switchable,
                read_native_memory: true,
                list_folders: true,
                live_output: true,
            },
            program: Some(AgentProgram {
                name: "claude".into(),
                install: "curl -fsSL https://claude.ai/install.sh | bash".into(),
                url: Some("https://code.claude.com/docs/en/setup".into()),
            }),
        }
    }

    fn start(&mut self, start: SessionStart) -> Result<SessionStarted, String> {
        let mut args: Vec<String> = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            // Permission prompts come to us as control requests instead of being denied.
            "--permission-prompt-tool",
            "stdio",
        ]
        .map(String::from)
        .into();
        if let Some(model) = &start.model {
            args.extend(["--model".to_owned(), model.clone()]);
        }
        if let Some(effort) = &start.effort {
            args.extend(["--effort".to_owned(), effort.clone()]);
        }
        if start.permission_mode == Some(PermissionMode::ReadOnly) {
            args.extend(read_only_args());
        } else if let Some(mode) = start.permission_mode {
            let mode = match mode {
                PermissionMode::ReadOnly => unreachable!("handled above"),
                PermissionMode::Ask => "manual",
                PermissionMode::AcceptEdits => "acceptEdits",
                PermissionMode::Auto => "auto",
                PermissionMode::Full => "bypassPermissions",
            };
            args.extend(["--permission-mode".to_owned(), mode.to_owned()]);
        }
        if let Some(session) = &start.resume {
            args.extend(["--resume".to_owned(), session.clone()]);
        }
        if let Some(point) = &start.fork_at {
            args.extend([
                "--resume-session-at".to_owned(),
                point.clone(),
                "--fork-session".to_owned(),
            ]);
        }
        for dir in &start.extra_dirs {
            args.extend(["--add-dir".to_owned(), dir.clone()]);
        }
        // The flag takes several values, so the config must go in the same argument.
        if let Some(config) = bridge::mcp_config(&start.mcp_servers) {
            args.push(format!("--mcp-config={config}"));
        }
        // The project's other folders went with `--add-dir`; the rest of qcc's context
        // goes into the system prompt.
        let context: Vec<String> = skills_prompt(&start.skills)
            .into_iter()
            .chain(start.context.iter().filter(|text| !text.trim().is_empty()).cloned())
            .collect();
        if !context.is_empty() {
            args.extend(["--append-system-prompt".to_owned(), context.join("\n\n")]);
        }
        let mut env = start.env;
        if !start.native_memory && !env.iter().any(|(name, _)| name == DISABLE_AUTO_MEMORY) {
            env.push((DISABLE_AUTO_MEMORY.to_owned(), "1".to_owned()));
        }
        // Claude Code withholds its task tools from Claude 5 models; turn them on only
        // when the user asks, and never override a variable the user set.
        if self.todo_tools && !env.iter().any(|(name, _)| name == TODO_TOOLS) {
            env.push((TODO_TOOLS.to_owned(), "1".to_owned()));
        }
        let process = process::spawn(&process::SpawnOptions {
            program: PROGRAM.into(),
            args,
            env,
            cwd: Some(start.cwd),
            workload: Some(start.thread.clone()),
        })?;

        // A fork's session is new, and named by the agent once it answers.
        let resumed = start.resume.clone().filter(|_| start.fork_at.is_none());
        let mut bridge = Bridge::new(resumed.clone());
        // Claude Code keeps the task list across a resume, but the new bridge has to be
        // told. A fork starts from its source's list.
        if let Some(source) = &start.resume {
            bridge = bridge.with_tasks(load_tasks(source));
        }
        if start.permission_mode == Some(PermissionMode::ReadOnly) {
            bridge = bridge.read_only();
        }
        self.sessions.insert(&start.thread, process, bridge);
        deltas::emit(&start.thread, &[Delta::SessionReset])?;
        if let Some(prompt) = &start.prompt {
            self.sessions.run(&start.thread, |bridge| {
                let prompt = bridge.compose(prompt, &start.prompt_notes, &start.prompt_attachments);
                bridge.prompt_message(&prompt)
            })?;
        }
        // After the prompt, which must not wait on these queries. A failure is only
        // logged: an agent already gone is reported by its exit.
        if let Ok(bridge) = self.sessions.bridge(&start.thread) {
            let mut query = bridge.query_mcp();
            query.writes.extend(bridge.query_context().writes);
            query.writes.extend(bridge.query_limits().writes);
            if let Err(error) = self.sessions.apply(&start.thread, query) {
                log::debug(format!("thread {}: cannot ask for MCP status: {error}", start.thread));
            }
        }
        // A new session's id arrives later as `session-identity` from the bridge.
        Ok(SessionStarted { provider_session: resumed })
    }

    fn input(&mut self, input: ThreadInput) -> Result<(), String> {
        self.sessions.run(&input.thread, |bridge| {
            let message = bridge.compose(&input.text, &input.notes, &input.attachments);
            bridge.prompt_message(&message)
        })
    }

    fn compact(&mut self, thread: String) -> Result<(), String> {
        self.sessions.run(&thread, Bridge::compact)
    }

    fn steer(&mut self, input: ThreadInput) -> Result<(), String> {
        self.sessions.run(&input.thread, |bridge| {
            let message = bridge.compose(&input.text, &input.notes, &input.attachments);
            bridge.steer_message(&message)
        })
    }

    fn stop_task(&mut self, stop: TaskStop) -> Result<(), String> {
        self.sessions.run(&stop.thread, |bridge| bridge.stop_task(&stop.task))
    }

    fn interrupt(&mut self, thread: String) -> Result<(), String> {
        let Ok(bridge) = self.sessions.bridge(&thread) else {
            return Ok(());
        };
        let output = bridge.interrupt();
        self.sessions.apply(&thread, output)
    }

    fn stop(&mut self, thread: String) -> Result<(), String> {
        let Some(mut bridge) = self.sessions.kill(&thread) else {
            return Ok(());
        };
        deltas::emit(&thread, &bridge.stopped())
    }

    fn set_mcp_servers(&mut self, update: McpServersUpdate) -> Result<(), String> {
        self.sessions.run(&update.thread, |bridge| bridge.set_mcp_servers(&update.servers))
    }

    fn resolve_interaction(&mut self, answer: InteractionAnswer) -> Result<(), String> {
        let output = self
            .sessions
            .bridge(&answer.thread)?
            .resolve(&answer.request_id, &answer.resolution)?;
        self.sessions.apply(&answer.thread, output)
    }

    fn models(&mut self) -> Result<Reply<Vec<ModelInfo>>, String> {
        self.probe(&[models::request()], models::probe())
    }

    fn commands(&mut self, cwd: Option<String>) -> Result<Reply<Vec<AgentCommand>>, String> {
        self.probe_in(cwd, &commands::requests(), commands::probe())
    }

    fn skills(&mut self, cwd: Option<String>) -> Result<Reply<Vec<AgentSkill>>, String> {
        self.probe_in(cwd, &skills::requests(), skills::probe())
    }

    fn rate_limits(&mut self) -> Result<Reply<RateLimits>, String> {
        self.probe(&[limits::probe_request()], limits::probe())
    }

    fn read_native_memory(&mut self) -> Result<Reply<NativeMemoryReport>, String> {
        Ok(Reply::Now(memory::read(&mut memory::HostHome)))
    }

    fn folders(&mut self) -> Result<Reply<Vec<AgentFolder>>, String> {
        Ok(Reply::Now(folders::list(&qcc_plugin_sdk::home::HostHome)))
    }
}

impl ClaudeCode {
    fn probe<T>(
        &mut self,
        stdin: &[String],
        parser: probe::ControlProbe,
    ) -> Result<Reply<T>, String> {
        self.probe_in(None, stdin, parser)
    }

    /// Runs in `cwd` because Claude Code finds a project's own skills
    /// (`.claude/skills`) where it runs.
    fn probe_in<T>(
        &mut self,
        cwd: Option<String>,
        stdin: &[String],
        parser: probe::ControlProbe,
    ) -> Result<Reply<T>, String> {
        let options = process::SpawnOptions {
            program: PROGRAM.into(),
            args: probe::ARGS.iter().map(|arg| (*arg).to_owned()).collect(),
            env: Vec::new(),
            cwd,
            workload: None,
        };
        Ok(Reply::Later(self.probes.start(&options, stdin, Box::new(parser))?))
    }
}

const TODO_TOOLS: &str = "CLAUDE_CODE_ENABLE_TODO_TOOLS";

const TODO_TOOLS_SETTING: &str = "todo-tools";

fn todo_tools_field() -> SettingField {
    SettingField {
        id: TODO_TOOLS_SETTING.into(),
        label: "Task list tools".into(),
        description: Some(
            "Give the agent its task tools (TaskCreate, TaskUpdate) even with models that go \
             without them, Claude 5 and later, so that qcc can show its task list. Sets \
             CLAUDE_CODE_ENABLE_TODO_TOOLS=1 unless the environment sets it already. Takes \
             effect for sessions started afterwards."
                .into(),
        ),
        kind: SettingKind::Flag,
        default: Some("false".into()),
    }
}

fn tasks_key(session: &str) -> String {
    format!("tasks/{session}")
}

fn load_tasks(session: &str) -> Tasks {
    match kv::get(&tasks_key(session)) {
        Ok(Some(saved)) => Tasks::from_json(&String::from_utf8_lossy(&saved)),
        Ok(None) => Tasks::default(),
        Err(error) => {
            log::warn(format!("cannot read the task list of session {session}: {error}"));
            Tasks::default()
        }
    }
}

impl ClaudeCode {
    fn save_tasks(&mut self) {
        for (thread, bridge) in self.sessions.bridges_mut() {
            if let Some((session, tasks)) = bridge.tasks_to_save()
                && let Err(error) = kv::put(&tasks_key(&session), tasks.as_bytes())
            {
                log::warn(format!("thread {thread}: cannot save the task list: {error}"));
            }
        }
    }
}

/// The output files, through the `output-files` import.
struct HostFiles;

impl output::OutputSource for HostFiles {
    fn read(&mut self, path: &str, offset: u64, max_bytes: u32) -> Option<output::Chunk> {
        match output_files::read(path, offset, max_bytes) {
            Ok(chunk) => chunk.map(|chunk| output::Chunk {
                text: chunk.text,
                next: chunk.next,
                size: chunk.size,
            }),
            // The command goes on all the same, its output is just not followed.
            Err(error) => {
                log::debug(error);
                None
            }
        }
    }
}

impl ClaudeCode {
    fn follow_outputs(&mut self) {
        for (thread, bridge) in self.sessions.bridges_mut() {
            let printed = bridge.follow(&mut HostFiles);
            if !printed.is_empty()
                && let Err(error) = deltas::emit(thread, &printed)
            {
                log::error(format!("thread {thread}: {error}"));
            }
        }
    }

    fn plan_follow(&mut self) {
        if self.follow.is_some() {
            return;
        }
        let next =
            self.sessions.bridges_mut().filter_map(|(_, bridge)| bridge.follow_after()).min();
        self.follow = next.and_then(|delay| timers::start(delay).ok());
    }
}

impl Plugin for ClaudeCode {
    fn providers(&mut self) -> Vec<&mut dyn Provider> {
        vec![self]
    }

    fn settings(&self) -> Vec<SettingField> {
        vec![todo_tools_field()]
    }

    fn on_settings(&mut self, values: Vec<(String, String)>) {
        self.todo_tools =
            values.iter().any(|(id, value)| id == TODO_TOOLS_SETTING && value == "true");
    }

    fn on_process(&mut self, event: ProcessEvent) {
        if let Some(event) = self.probes.on_process(event) {
            self.sessions.on_process(event);
            self.save_tasks();
            if self.sessions.bridges_mut().any(|(_, bridge)| bridge.command_ended()) {
                self.follow_outputs();
            }
            self.plan_follow();
        }
    }

    fn on_timer(&mut self, timer: u64) {
        if self.follow == Some(timer) {
            self.follow = None;
            self.follow_outputs();
            self.plan_follow();
        } else if !self.probes.on_timer(timer) {
            self.sessions.on_timer(timer);
        }
    }
}

qcc_plugin_sdk::export_plugin!(ClaudeCode);
