//! The Codex dialect: `codex app-server` JSON-RPC lines in, deltas and lines out.
//!
//! Verified against codex-cli 0.166.0 (the recordings in `fixtures/`; shapes match its own
//! `generate-ts`). The bridge relies on: `initialize`/`initialized`, then `thread/start`,
//! `thread/resume` or `thread/fork`, then one `turn/start` per turn; turn notifications name their
//! `turnId` and end with `turn/completed`; items have ids and a started/delta/completed lifecycle;
//! approvals are requests answered with a `decision`; `item/tool/requestUserInput` (its
//! `request_user_input` tool) asks questions answered with labels by question id; usage limits answer
//! `account/rateLimits/read` and come again in `account/rateLimits/updated` after each turn (see
//! [`crate::limits`]). A `sleep` item (from its sleep tool, on by default) is the agent pausing
//! within its turn: it is a wait from `item/started` until `item/completed` or the turn's end.
//! A command still running when its turn ends stays in its terminal (`processId`) until it ends
//! or `thread/backgroundTerminals/terminate` ends it; `item/completed` comes either way, and no
//! turn: Codex looks at it only when it next has a reason to.
//! A sub-agent (multi-agent, on by default) is a thread of its own whose `turn/*` and `item/*`
//! notifications come on the same connection with its `threadId`; a `subAgentActivity` item of
//! kind `started` in the thread that spawned it names it (`agentThreadId`), and its turn's end
//! carries its final answer.

use std::collections::{HashMap, HashSet, VecDeque};

use qcc_plugin_sdk::json::str_field;
use qcc_plugin_sdk::jsonrpc::{Incoming, Peer, RpcError};
pub use qcc_plugin_sdk::stdio::Output;
use qcc_plugin_sdk::stdio::{self, LineBridge};
use qcc_plugin_sdk::types::*;
use qcc_plugin_sdk::{Message, boundary_at, option, slash_command};
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq)]
enum Call {
    Initialize,
    Thread,
    MemoryMode,
    TurnStart,
    Compact,
    Steer,
    Interrupt,
    /// With the id of the terminal.
    StopTerminal(String),
}

/// A string id outside the peer's numbering, so the session's requests keep their numbers.
const SKILLS_ID: &str = "qcc-skills";

/// Kept unrendered until sent: its `input` depends on Codex's skills, which may not be known yet.
struct Prompt {
    text: String,
    images: Vec<String>,
}

impl Prompt {
    fn of(message: &Message) -> Self {
        let images = message.images.iter().map(|image| image.path.clone()).collect();
        Self { text: message.text.clone(), images }
    }
}

/// Images go first (Codex reads them from their files), then the text. qcc's `/name` for one of
/// Codex's skills becomes `$name` plus a `skill` item with its file, as Codex's own UI sends it.
fn input(prompt: &Prompt, skills: &HashMap<String, String>) -> Value {
    let mut input: Vec<Value> =
        prompt.images.iter().map(|image| json!({"type": "localImage", "path": image})).collect();
    let mut text = prompt.text.clone();
    if let Some((name, _)) = slash_command(&prompt.text)
        && let Some(path) = skills.get(name)
    {
        input.push(json!({"type": "skill", "name": name, "path": path}));
        text.replace_range(..1, "$");
    }
    input.push(json!({"type": "text", "text": text, "text_elements": []}));
    Value::Array(input)
}

fn skill_paths(result: &Value) -> HashMap<String, String> {
    let entries = result["data"].as_array().into_iter().flatten();
    entries
        .flat_map(|entry| entry["skills"].as_array().into_iter().flatten())
        .filter(|skill| skill["enabled"] != false)
        .filter_map(|skill| {
            Some((skill["name"].as_str()?.to_owned(), skill["path"].as_str()?.to_owned()))
        })
        .collect()
}

enum Waiting {
    Prompt(Prompt),
    Compact,
}

struct Approval {
    id: Value,
    /// Set for `item/tool/requestUserInput`.
    questions: Option<Vec<Asked>>,
}

/// A question of `request_user_input`: its id and its options' labels, which are what
/// the answers carry; an option's id in qcc is its index.
struct Asked {
    id: String,
    labels: Vec<String>,
}

impl Approval {
    /// What tells the agent nobody answered.
    fn refusal(&self) -> Value {
        match self.questions {
            Some(_) => json!({"answers": {}}),
            None => json!({"decision": "cancel"}),
        }
    }
}

/// Answers by question id, as Codex's own UI gives them: the chosen labels, then the
/// text as a `user_note`, or the text alone when nothing was chosen.
fn user_input_answers(questions: &[Asked], resolution: &InteractionResolution) -> Value {
    let InteractionResolution::Answers(answers) = resolution else {
        return json!({"answers": {}});
    };
    let mut keyed = serde_json::Map::new();
    for (question, answer) in questions.iter().zip(answers) {
        let mut said: Vec<String> = answer
            .selected
            .iter()
            .filter_map(|id| question.labels.get(id.parse::<usize>().ok()?).cloned())
            .collect();
        if let Some(text) = answer.text.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
            said.push(if said.is_empty() { text.to_owned() } else { format!("user_note: {text}") });
        }
        keyed.insert(question.id.clone(), json!({"answers": said}));
    }
    json!({"answers": keyed})
}

fn user_input_question(question: &Value) -> Question {
    let options: Vec<QuestionOption> = question["options"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(at, option)| QuestionOption {
            id: at.to_string(),
            label: str_field(option, "label").to_owned(),
            description: Some(str_field(option, "description"))
                .filter(|text| !text.is_empty())
                .map(str::to_owned),
            preview: None,
        })
        .collect();
    let header = str_field(question, "header");
    Question {
        header: (!header.is_empty()).then(|| header.to_owned()),
        question: str_field(question, "question").to_owned(),
        // A question without options is answered in words.
        allow_text: options.is_empty() || question["isOther"].as_bool() == Some(true),
        options,
        multi_select: false,
    }
}

#[derive(Debug, Default)]
pub struct Config {
    pub cwd: String,
    pub model: Option<String>,
    pub resume: Option<String>,
    /// Fork `resume` through this turn of it (`thread/fork`) instead of resuming it.
    pub fork_at: Option<String>,
    pub mode: Option<PermissionMode>,
    /// Sent with `thread/start` and `thread/resume`.
    pub instructions: Option<String>,
    /// A config override at thread start/resume, so it holds for every turn of the session.
    pub effort: Option<String>,
    /// The other folders of the thread's project, writable in the sandbox.
    pub writable_roots: Vec<String>,
    /// Merged into the user's Codex MCP configuration via a config override.
    pub mcp_servers: Vec<McpServer>,
    /// Keep Codex's own memory out of the session: it neither reads it nor, later,
    /// learns from this thread.
    pub memory_off: bool,
}

/// A command that has not ended.
struct Running {
    item: String,
    /// Codex's id of the terminal it runs in.
    process: String,
    command: String,
    /// The turn it started in is over.
    background: bool,
}

impl Running {
    fn id(&self) -> &str {
        if self.process.is_empty() { &self.item } else { &self.process }
    }

    fn can_stop(&self) -> bool {
        !self.process.is_empty()
    }

    fn task(&self) -> Delta {
        Delta::ItemTask(ItemTask {
            key: ItemKey::Provider(self.item.clone()),
            id: self.id().to_owned(),
            background: self.background,
            can_stop: self.can_stop(),
        })
    }

    /// Codex starts no turn when a terminal it left running ends.
    fn wait(&self) -> AgentWait {
        AgentWait {
            id: self.id().to_owned(),
            kind: WaitKind::Command,
            label: self.command.clone(),
            at: None,
            after_ms: None,
            every: None,
            can_stop: self.can_stop(),
            passive: true,
        }
    }
}

pub struct Bridge {
    peer: Peer<Call>,
    /// The model and effort the thread runs, as Codex last said.
    running: SessionModel,
    /// The `sleep` item the agent is in, if any.
    sleeping: Option<AgentWait>,
    /// The commands of the main thread still running, oldest first. Codex goes on past
    /// one that takes long, and neither the end of a turn nor an interrupt ends it.
    commands: Vec<Running>,
    cwd: String,
    model: Option<String>,
    mode: Option<PermissionMode>,
    /// The thread being resumed, until the agent accepted or refused it.
    resume: Option<String>,
    /// The turn of `resume` a fork of it goes through: the new thread keeps the
    /// turns up to it and `resume` is left as it was.
    fork_at: Option<String>,
    /// The agent's thread, once it is ready for prompts.
    thread: Option<String>,
    /// Prompts not sent yet: the agent is not ready or a turn is running.
    waiting: VecDeque<Waiting>,
    /// The running turn is a compaction we asked for, not one Codex chose to do.
    compacting: bool,
    /// A turn exists on the agent's side, from `turn/start` to `turn/completed`.
    in_flight: bool,
    turn_open: bool,
    turn_id: Option<String>,
    /// An interrupt was asked for before the turn had an id to interrupt.
    interrupt_pending: bool,
    /// Messages for the running turn, held until it has an id to steer.
    steers_pending: Vec<Value>,
    /// Turns settled by an interrupt: what the agent still says about them is ignored.
    interrupted: HashSet<String>,
    approvals: HashMap<String, Approval>,
    instructions: Option<String>,
    effort: Option<String>,
    writable_roots: Vec<String>,
    mcp_servers: Vec<McpServer>,
    memory_off: bool,
    /// Empty until `skills/list` answers; until then `/name` goes as written, which Codex's model
    /// still finds, only less surely.
    skills: HashMap<String, String>,
    /// Sub-agents' threads, by their id.
    children: HashMap<String, Child>,
}

struct Child {
    /// The `subAgentActivity` item that started it, which stands for it in the timeline.
    spawn: Value,
    /// For a sub-agent of a sub-agent: the item of the one that started it.
    parent: Option<String>,
}

pub fn client_info() -> Value {
    json!({"name": "qcc", "title": "qcc", "version": env!("CARGO_PKG_VERSION")})
}

fn join(values: &Value) -> String {
    values.as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")
}

/// The file a command only reads, by Codex's own parse of it (`commandActions`): it
/// is shown as a read, the way Codex shows it, so the file can be opened.
fn command_read(item: &Value) -> Option<ItemShape> {
    let [action] = item.get("commandActions")?.as_array()?.as_slice() else { return None };
    if str_field(action, "type") != "read" {
        return None;
    }
    let path = action.get("path").and_then(Value::as_str).filter(|path| !path.is_empty())?;
    let (start_line, line_count) = read_span(str_field(action, "command"));
    Some(ItemShape::FileRead(FileReadItem { path: path.to_owned(), start_line, line_count }))
}

/// The lines `sed -n 'A,Bp'` and `head -n N` print; none for other ways to read.
fn read_span(command: &str) -> (Option<u32>, Option<u32>) {
    let words: Vec<&str> = command
        .split_whitespace()
        .map(|word| word.trim_matches(|c| c == '\'' || c == '"'))
        .collect();
    match words.as_slice() {
        ["sed", "-n", range, ..] => {
            let Some((first, last)) = range.strip_suffix('p').and_then(|r| r.split_once(','))
            else {
                return (None, None);
            };
            match (first.parse::<u32>(), last.parse::<u32>()) {
                (Ok(first), Ok(last)) if first >= 1 && last >= first => {
                    (Some(first), Some(last - first + 1))
                }
                _ => (None, None),
            }
        }
        ["head", "-n", count, ..] => (None, count.parse().ok().filter(|count| *count > 0)),
        _ => (None, None),
    }
}

fn tool_shape(item: &Value) -> Option<ItemShape> {
    Some(match str_field(item, "type") {
        "commandExecution" if let Some(read) = command_read(item) => read,
        "commandExecution" => ItemShape::Command(CommandItem {
            command: str_field(item, "command").to_owned(),
            cwd: item.get("cwd").and_then(Value::as_str).map(str::to_owned),
            output: item.get("aggregatedOutput").and_then(Value::as_str).map(str::to_owned),
            exit_code: item
                .get("exitCode")
                .and_then(Value::as_i64)
                .and_then(|c| i32::try_from(c).ok()),
        }),
        "fileChange" => {
            let changes: Vec<&Value> = item["changes"].as_array().into_iter().flatten().collect();
            let paths: Vec<&str> = changes.iter().map(|change| str_field(change, "path")).collect();
            let diffs: Vec<&str> = changes
                .iter()
                .map(|change| str_field(change, "diff"))
                .filter(|diff| !diff.is_empty())
                .collect();
            ItemShape::FileChange(FileChangeItem {
                path: paths.join(", "),
                diff: (!diffs.is_empty()).then(|| diffs.join("\n")),
            })
        }
        "mcpToolCall" => ItemShape::Tool(ToolItem {
            subagent: None,
            name: format!("{}.{}", str_field(item, "server"), str_field(item, "tool")),
            input: item.get("arguments").unwrap_or(&Value::Null).to_string(),
            output: ["result", "error"]
                .iter()
                .find_map(|field| item.get(*field).filter(|value| !value.is_null()))
                .map(Value::to_string),
            mcp_server: Some(str_field(item, "server").to_owned()).filter(|s| !s.is_empty()),
            skill: None,
        }),
        "dynamicToolCall" => ItemShape::Tool(ToolItem {
            subagent: None,
            name: str_field(item, "tool").to_owned(),
            input: item.get("arguments").unwrap_or(&Value::Null).to_string(),
            output: None,
            mcp_server: None,
            skill: None,
        }),
        "webSearch" => ItemShape::Search(str_field(item, "query").to_owned()),
        _ => return None,
    })
}

/// The app-server spells the status in camel case; older builds in snake case.
fn plan_steps(plan: &Value) -> Vec<Todo> {
    plan.as_array()
        .into_iter()
        .flatten()
        .map(|step| Todo {
            text: str_field(step, "step").to_owned(),
            status: match str_field(step, "status") {
                "completed" => TodoStatus::Completed,
                "inProgress" | "in_progress" => TodoStatus::InProgress,
                _ => TodoStatus::Pending,
            },
            active_form: None,
        })
        .collect()
}

/// Codex names a sub-agent by its path (`/root/read_readme`), after the task it was given.
fn spawned(item: &Value, output: Option<String>) -> ItemShape {
    let path = str_field(item, "agentPath");
    let name = path.rsplit('/').next().unwrap_or(path).replace('_', " ");
    ItemShape::Tool(ToolItem {
        name: "Agent".to_owned(),
        input: json!({"agentPath": path, "model": item.get("model")}).to_string(),
        output,
        mcp_server: None,
        skill: None,
        subagent: Some(Subagent {
            duration_ms: None,
            tokens: None,
            tool_uses: None,
            description: name,
            kind: None,
            prompt: None,
            wait: None,
        }),
    })
}

/// The sub-agent's own answer, as its turn ends with it.
fn final_answer(turn: &Value) -> Option<String> {
    turn["items"]
        .as_array()?
        .iter()
        .rev()
        .find(|item| str_field(item, "type") == "agentMessage")
        .map(|item| str_field(item, "text").to_owned())
        .filter(|text| !text.is_empty())
}

fn text_item(item: &Value) -> Option<(TextChannel, String)> {
    Some(match str_field(item, "type") {
        "agentMessage" => (TextChannel::AgentMessage, str_field(item, "text").to_owned()),
        "plan" => (TextChannel::Plan, str_field(item, "text").to_owned()),
        "reasoning" => {
            let summary = join(&item["summary"]);
            let text = if summary.is_empty() { join(&item["content"]) } else { summary };
            (TextChannel::Reasoning, text)
        }
        _ => return None,
    })
}

impl Bridge {
    /// A bridge for a new agent process, and the handshake to send it.
    pub fn new(config: Config) -> (Self, Output) {
        let Config {
            cwd,
            model,
            resume,
            fork_at,
            mode,
            instructions,
            effort,
            writable_roots,
            mcp_servers,
            memory_off,
        } = config;
        let mut bridge = Self {
            peer: Peer::default(),
            cwd,
            model,
            mode,
            resume,
            fork_at,
            thread: None,
            running: SessionModel { model: None, effort: None },
            waiting: VecDeque::new(),
            compacting: false,
            sleeping: None,
            commands: Vec::new(),
            in_flight: false,
            turn_open: false,
            turn_id: None,
            interrupt_pending: false,
            steers_pending: Vec::new(),
            interrupted: HashSet::new(),
            approvals: HashMap::new(),
            instructions,
            effort,
            writable_roots,
            mcp_servers,
            memory_off,
            skills: HashMap::new(),
            children: HashMap::new(),
        };
        let mut params = json!({"clientInfo": client_info()});
        // `thread/memoryMode/set` and `thread/backgroundTerminals/terminate` are behind it.
        params["capabilities"] = json!({"experimentalApi": true});
        let initialize = bridge.peer.request("initialize", params, Call::Initialize);
        (bridge, Output { writes: vec![initialize], ..Output::default() })
    }

    #[cfg(test)]
    pub fn prompt(&mut self, text: &str) -> Output {
        self.prompt_message(&Message { text: text.to_owned(), images: Vec::new() })
    }

    /// Queued until the agent can take it.
    pub fn prompt_message(&mut self, message: &Message) -> Output {
        self.waiting.push_back(Waiting::Prompt(Prompt::of(message)));
        let mut output = Output::default();
        self.send_next_prompt(&mut output);
        output
    }

    /// Queued like a prompt; Codex runs it as a turn with a `contextCompaction` item.
    pub fn compact(&mut self) -> Output {
        self.waiting.push_back(Waiting::Compact);
        let mut output = Output::default();
        self.send_next_prompt(&mut output);
        output
    }

    fn send_next_prompt(&mut self, output: &mut Output) {
        if self.thread.is_none() || self.in_flight {
            return;
        }
        let (Some(next), Some(thread)) = (self.waiting.pop_front(), &self.thread) else {
            return;
        };
        let request = match next {
            Waiting::Prompt(prompt) => self.peer.request(
                "turn/start",
                json!({
                    "threadId": thread,
                    "input": input(&prompt, &self.skills),
                }),
                Call::TurnStart,
            ),
            Waiting::Compact => {
                self.compacting = true;
                self.peer.request(
                    "thread/compact/start",
                    json!({"threadId": thread}),
                    Call::Compact,
                )
            }
        };
        output.writes.push(request);
        self.in_flight = true;
        self.turn_open = true;
        output.deltas.push(Delta::TurnOpen);
    }

    #[cfg(test)]
    pub fn steer(&mut self, text: &str) -> Output {
        self.steer_message(&Message { text: text.to_owned(), images: Vec::new() })
    }

    pub fn steer_message(&mut self, message: &Message) -> Output {
        if !self.turn_open {
            // The turn ended while the message was on its way: it starts the next one.
            return self.prompt_message(message);
        }
        let mut output = Output::default();
        self.steers_pending.push(input(&Prompt::of(message), &self.skills));
        self.send_steers(&mut output);
        output
    }

    /// `turn/steer` names the turn it expects to be running, so it can only be sent
    /// once the agent has told us the turn's id.
    fn send_steers(&mut self, output: &mut Output) {
        let (Some(turn), Some(thread)) = (&self.turn_id, &self.thread) else {
            return;
        };
        for input in std::mem::take(&mut self.steers_pending) {
            output.writes.push(self.peer.request(
                "turn/steer",
                json!({"threadId": thread, "expectedTurnId": turn, "input": input}),
                Call::Steer,
            ));
        }
    }

    /// Interrupt the running turn. The turn is settled right here; what the agent
    /// still says about it, up to its `turn/completed`, is ignored.
    pub fn interrupt(&mut self) -> Output {
        let mut output = Output::default();
        if !self.turn_open {
            return output;
        }
        for (_, approval) in self.approvals.drain() {
            output.writes.push(self.peer.respond(&approval.id, approval.refusal()));
        }
        let turn = self.turn_id.take();
        match &turn {
            Some(turn) => self.send_interrupt(turn.clone(), &mut output),
            // `turn/start` has not been answered yet; interrupt as soon as it is.
            None => self.interrupt_pending = true,
        }
        self.settle(TurnStatus::Interrupted, None, turn, &mut output.deltas);
        output
    }

    fn send_interrupt(&mut self, turn: String, output: &mut Output) {
        if let Some(thread) = &self.thread {
            output.writes.push(self.peer.request(
                "turn/interrupt",
                json!({"threadId": thread, "turnId": turn}),
                Call::Interrupt,
            ));
        }
        self.interrupted.insert(turn);
    }

    pub fn resolve(
        &mut self,
        request_id: &str,
        resolution: &InteractionResolution,
    ) -> Result<Output, String> {
        let approval = self
            .approvals
            .remove(request_id)
            .ok_or_else(|| format!("no approval request {request_id:?} is pending"))?;
        if let Some(questions) = &approval.questions {
            let response =
                self.peer.respond(&approval.id, user_input_answers(questions, resolution));
            return Ok(Output { writes: vec![response], ..Output::default() });
        }
        let decision = match resolution {
            InteractionResolution::Selected(option)
                if option == "accept" || option == "acceptForSession" =>
            {
                option.as_str()
            }
            // `cancel` would also stop the turn; a refusal lets the agent go on.
            InteractionResolution::Selected(_)
            | InteractionResolution::Text(_)
            | InteractionResolution::Answers(_) => "decline",
            InteractionResolution::Cancelled => "cancel",
        };
        let response = self.peer.respond(&approval.id, json!({"decision": decision}));
        Ok(Output { writes: vec![response], ..Output::default() })
    }

    /// Ends the terminal a command runs in, within a turn, which goes on, or after it.
    pub fn stop_task(&mut self, task: &str) -> Result<Output, String> {
        let running = self.commands.iter().any(|command| command.process == task);
        let (Some(thread), true) = (&self.thread, running) else {
            return Err("the command is not running any more".into());
        };
        let request = self.peer.request(
            "thread/backgroundTerminals/terminate",
            json!({"threadId": thread, "processId": task}),
            Call::StopTerminal(task.to_owned()),
        );
        Ok(Output { writes: vec![request], ..Output::default() })
    }

    /// What it waits on, and the commands that outlived their turn.
    fn waits(&self) -> Delta {
        let left = self.commands.iter().filter(|command| command.background).map(Running::wait);
        Delta::Waits(self.sleeping.iter().cloned().chain(left).collect())
    }

    pub fn stopped(&mut self) -> Vec<Delta> {
        stdio::stopped(std::mem::take(&mut self.turn_open))
    }

    fn response(&mut self, call: Call, result: Result<Value, RpcError>, output: &mut Output) {
        match (call, result) {
            (Call::Initialize, Ok(_)) => {
                output.writes.push(self.peer.notify("initialized", Value::Null));
                let request = self.thread_request();
                output.writes.push(request);
                // Read the limits now rather than wait for the first turn to bring them.
                output.writes.push(
                    json!({"jsonrpc": "2.0", "id": crate::limits::READ_ID,
                           "method": crate::limits::READ, "params": {}})
                    .to_string(),
                );
                // To know which `/name` is one of Codex's skills.
                output.writes.push(self.skills_request());
            }
            (Call::Thread, Ok(result)) => {
                let thread = str_field(&result["thread"], "id").to_owned();
                if self.resume.take().as_deref() != Some(thread.as_str()) {
                    output.deltas.push(Delta::SessionIdentity(thread.clone()));
                }
                // What it runs when the thread left the choice to its configuration.
                let named = |field: &str| {
                    Some(str_field(&result, field).to_owned()).filter(|value| !value.is_empty())
                };
                self.running =
                    SessionModel { model: named("model"), effort: named("reasoningEffort") };
                if self.running.model.is_some() || self.running.effort.is_some() {
                    output.deltas.push(Delta::SessionModel(self.running.clone()));
                }
                // A name given in Codex itself.
                if let Some(name) = result["thread"].get("name").and_then(Value::as_str) {
                    output.deltas.push(Delta::SessionTitle(name.to_owned()));
                }
                if self.memory_off {
                    output.writes.push(self.peer.request(
                        "thread/memoryMode/set",
                        json!({"threadId": thread, "mode": "disabled"}),
                        Call::MemoryMode,
                    ));
                }
                self.thread = Some(thread);
                self.send_next_prompt(output);
            }
            // A fork that failed must not quietly become a conversation of its own.
            (Call::Thread, Err(error)) if self.resume.is_some() && self.fork_at.is_none() => {
                // The old thread is gone on the agent's side; the user has to know a fresh one
                // loses the context.
                self.resume = None;
                output.deltas.push(Delta::ProviderWarning(format!(
                    "could not resume the previous thread ({}); starting a new one",
                    error.message
                )));
                let request = self.thread_request();
                output.writes.push(request);
            }
            (Call::Initialize | Call::Thread, Err(error)) => {
                let reason = format!("codex refused to start a thread: {}", error.message);
                output.deltas.push(Delta::ProviderError(reason.clone()));
                output.deltas.push(Delta::SessionEnded(Some(reason)));
                output.fatal = true;
            }
            (Call::TurnStart, Ok(result)) => {
                let turn = str_field(&result["turn"], "id").to_owned();
                if std::mem::take(&mut self.interrupt_pending) {
                    self.send_interrupt(turn, output);
                } else if self.turn_open {
                    self.turn_id = Some(turn);
                    self.send_steers(output);
                }
            }
            (Call::Steer, Ok(_)) => {}
            (Call::Steer, Err(error)) => {
                // Most likely the turn ended first; the user has to know the message was lost.
                output.deltas.push(Delta::ProviderError(format!(
                    "the message could not be added to the running turn: {}",
                    error.message
                )));
            }
            // The turn it starts is announced with `turn/started`.
            (Call::Compact, Ok(_)) => {}
            (Call::TurnStart | Call::Compact, Err(error)) => {
                // The agent never took the prompt: no turn exists on its side.
                self.in_flight = false;
                self.interrupt_pending = false;
                self.settle(TurnStatus::Failed, Some(error.message), None, &mut output.deltas);
                self.send_next_prompt(output);
            }
            // The turn's own `turn/completed` is what counts.
            (Call::Interrupt, _) => {}
            (Call::MemoryMode, Ok(_)) => {}
            // The command's own `item/completed` says that it ended.
            (Call::StopTerminal(_), Ok(result)) if result["terminated"] == true => {}
            (Call::StopTerminal(id), result) => {
                let message = match result {
                    Ok(_) => "Codex found no such terminal".to_owned(),
                    Err(error) => error.message,
                };
                output.deltas.push(Delta::TaskStopFailed(TaskStopFailure { id, message }));
            }
            (Call::MemoryMode, Err(error)) => {
                output.deltas.push(Delta::ProviderWarning(format!(
                    "Codex may still learn from this thread for its own memory: {}",
                    error.message
                )));
            }
        }
    }

    fn skills_request(&self) -> String {
        json!({"jsonrpc": "2.0", "id": SKILLS_ID, "method": "skills/list",
               "params": {"cwds": [self.cwd]}})
        .to_string()
    }

    fn thread_request(&mut self) -> String {
        let mut params = json!({"cwd": self.cwd});
        if let Some(instructions) = &self.instructions {
            params["developerInstructions"] = json!(instructions);
        }
        // Without a mode nothing is sent and the user's own Codex configuration decides, as in
        // the Codex CLI. A mode sets all three knobs: sandbox, when to ask, and who is asked.
        let policy = match self.mode {
            None => None,
            // A command the sandbox stops fails, and the agent hears so.
            Some(PermissionMode::ReadOnly) => Some(("never", "read-only", None)),
            // Ask about everything that is not known to be harmless.
            Some(PermissionMode::Ask) => Some(("untrusted", "workspace-write", Some("user"))),
            // Work freely inside the working directory; ask the user to leave it.
            Some(PermissionMode::AcceptEdits) => {
                Some(("on-request", "workspace-write", Some("user")))
            }
            // Codex's automatic reviewer answers.
            Some(PermissionMode::Auto) => {
                Some(("on-request", "workspace-write", Some("auto_review")))
            }
            Some(PermissionMode::Full) => Some(("never", "danger-full-access", None)),
        };
        if let Some((approval, sandbox, reviewer)) = policy {
            params["approvalPolicy"] = json!(approval);
            params["sandbox"] = json!(sandbox);
            if let Some(reviewer) = reviewer {
                params["approvalsReviewer"] = json!(reviewer);
            }
        }
        if let Some(model) = &self.model {
            params["model"] = json!(model);
        }
        let mut config = serde_json::Map::new();
        if let Some(effort) = &self.effort {
            config.insert("model_reasoning_effort".into(), json!(effort));
        }
        if !self.writable_roots.is_empty() {
            config.insert(
                "sandbox_workspace_write".into(),
                json!({"writable_roots": self.writable_roots}),
            );
        }
        if !self.mcp_servers.is_empty() {
            config.insert("mcp_servers".into(), mcp_servers(&self.mcp_servers));
        }
        // Reading: the session gets no memory. Codex also learns from the threads it
        // ran later, by their `memoryMode`, which is set once the thread is known.
        if self.memory_off {
            config.insert("features".into(), json!({"memories": false}));
        }
        if !config.is_empty() {
            params["config"] = Value::Object(config);
        }
        match (&self.resume, &self.fork_at) {
            (Some(thread), Some(turn)) => {
                params["threadId"] = json!(thread);
                params["lastTurnId"] = json!(turn);
                self.peer.request("thread/fork", params, Call::Thread)
            }
            (Some(thread), None) => {
                params["threadId"] = json!(thread);
                self.peer.request("thread/resume", params, Call::Thread)
            }
            (None, _) => self.peer.request("thread/start", params, Call::Thread),
        }
    }

    /// `turn` is Codex's id of the turn: where a fork from it goes through (`lastTurnId`).
    fn settle(
        &mut self,
        status: TurnStatus,
        error: Option<String>,
        turn: Option<String>,
        deltas: &mut Vec<Delta>,
    ) {
        self.compacting = false;
        // A sleep never outlasts its turn.
        let mut changed = self.sleeping.take().is_some();
        self.approvals.clear();
        self.steers_pending.clear();
        self.turn_id = None;
        if std::mem::take(&mut self.turn_open) {
            for command in &mut self.commands {
                if !std::mem::replace(&mut command.background, true) {
                    deltas.push(command.task());
                    changed = true;
                }
            }
            if changed {
                deltas.push(self.waits());
            }
            deltas.push(boundary_at(status, error, turn));
        }
    }

    fn notification(&mut self, method: &str, params: &Value, output: &mut Output) {
        // Not tied to any turn.
        if method == "account/rateLimits/updated" {
            output.deltas.extend(crate::limits::from_update(params).map(Delta::RateLimits));
            return;
        }
        // A skill added or changed on disk: ask again, keeping the old list meanwhile.
        if method == "skills/changed" {
            output.writes.push(self.skills_request());
            return;
        }
        // MCP servers start with the thread, before any turn, and report one by one.
        if method == "mcpServer/startupStatus/updated" {
            let state = match str_field(params, "status") {
                "starting" => McpState::Starting,
                "ready" => McpState::Ready,
                "failed" | "cancelled" => McpState::Failed,
                _ => return,
            };
            let error = match params.get("error").and_then(Value::as_str) {
                Some(error) => Some(error.to_owned()),
                None if str_field(params, "status") == "cancelled" => {
                    Some("its startup was cancelled".to_owned())
                }
                None => None,
            };
            let name = str_field(params, "name").to_owned();
            output.deltas.push(Delta::McpStatus(McpStatus { name, state, error }));
            return;
        }
        // A sub-agent runs in a thread of its own, and its traffic comes on the same
        // connection: none of it touches the main thread's turn.
        if let Some(thread) = params.get("threadId").and_then(Value::as_str)
            && self.thread.as_deref().is_some_and(|own| own != thread)
        {
            self.child_notification(thread, method, params, &mut output.deltas);
            return;
        }
        match method {
            "thread/name/updated" => {
                if let Some(name) = params.get("threadName").and_then(Value::as_str) {
                    output.deltas.push(Delta::SessionTitle(name.to_owned()));
                }
                return;
            }
            // Codex moved the turn to another model (`reason` says why); the effort stays.
            "model/rerouted" => {
                let model = str_field(params, "toModel");
                if !model.is_empty() && self.running.model.as_deref() != Some(model) {
                    self.running.model = Some(model.to_owned());
                    output.deltas.push(Delta::SessionModel(self.running.clone()));
                }
                return;
            }
            _ => {}
        }
        let turn = match params.get("turnId").and_then(Value::as_str) {
            Some(turn) => turn,
            None => str_field(&params["turn"], "id"),
        };
        if self.command_notification(method, params, &mut output.deltas) {
            return;
        }
        if self.interrupted.contains(turn) {
            if method == "turn/completed" {
                self.interrupted.remove(turn);
                self.in_flight = false;
                self.send_next_prompt(output);
            }
            return;
        }
        // Between turns only errors matter: an MCP server or the login failing is
        // still the user's business.
        if !self.turn_open && method != "error" {
            return;
        }
        let deltas = &mut output.deltas;
        match method {
            "turn/started" => {
                self.turn_id = Some(turn.to_owned());
                self.send_steers(output);
            }
            "item/started" => {
                let item = &params["item"];
                if str_field(item, "type") == "sleep" {
                    self.sleeping = Some(AgentWait {
                        id: str_field(item, "id").to_owned(),
                        kind: WaitKind::Timer,
                        label: "Sleeping".to_owned(),
                        // Exact when the item says when it started.
                        at: item["startedAtMs"]
                            .as_u64()
                            .zip(item["durationMs"].as_u64())
                            .map(|(start, duration)| start + duration),
                        after_ms: item["durationMs"].as_u64(),
                        every: None,
                        can_stop: false,
                        passive: false,
                    });
                    deltas.push(self.waits());
                } else {
                    self.item_started(item, None, deltas);
                    if str_field(item, "type") == "commandExecution" {
                        let command = Running {
                            item: str_field(item, "id").to_owned(),
                            process: str_field(item, "processId").to_owned(),
                            command: str_field(item, "command").to_owned(),
                            background: false,
                        };
                        deltas.push(command.task());
                        self.commands.push(command);
                    }
                }
            }
            "item/agentMessage/delta" => {
                text_delta(params, TextChannel::AgentMessage, None, deltas);
            }
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                text_delta(params, TextChannel::Reasoning, None, deltas);
            }
            "item/plan/delta" => text_delta(params, TextChannel::Plan, None, deltas),
            "item/completed" => {
                let item = &params["item"];
                if str_field(item, "type") == "sleep" {
                    if self.sleeping.take().is_some() {
                        deltas.push(self.waits());
                    }
                } else if str_field(item, "type") == "contextCompaction" {
                    deltas.push(Delta::ContextCompacted(Compaction {
                        automatic: !self.compacting,
                        tokens_before: None,
                        tokens_after: None,
                    }));
                } else {
                    item_completed(item, None, deltas);
                }
            }
            "thread/tokenUsage/updated" => {
                let usage = &params["tokenUsage"];
                // Codex keeps exact cumulative totals. Its input includes the cached
                // input, as OpenAI counts it; qcc counts the two apart.
                let breakdown = |part: &Value| {
                    let cached = part.get("cachedInputTokens").and_then(Value::as_u64);
                    let input = part.get("inputTokens").and_then(Value::as_u64).unwrap_or(0);
                    TokenUsage {
                        input_tokens: input.saturating_sub(cached.unwrap_or(0)),
                        output_tokens: part
                            .get("outputTokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                        cached_input_tokens: cached,
                    }
                };
                let last = breakdown(&usage["last"]);
                // Codex itself counts the context as the last request's total.
                let context_used =
                    usage["last"].get("totalTokens").and_then(Value::as_u64).unwrap_or(
                        last.input_tokens
                            + last.cached_input_tokens.unwrap_or(0)
                            + last.output_tokens,
                    );
                deltas.push(Delta::Usage(UsageSnapshot {
                    total: breakdown(&usage["total"]),
                    last,
                    model_context_window: usage.get("modelContextWindow").and_then(Value::as_u64),
                    context_used: Some(context_used),
                }));
            }
            "turn/completed" => {
                let turn = &params["turn"];
                let (status, error) = match str_field(turn, "status") {
                    "interrupted" => (TurnStatus::Interrupted, None),
                    "failed" => {
                        let message = str_field(&turn["error"], "message");
                        (TurnStatus::Failed, Some(message.to_owned()).filter(|m| !m.is_empty()))
                    }
                    _ => (TurnStatus::Completed, None),
                };
                self.in_flight = false;
                let turn = Some(str_field(turn, "id").to_owned()).filter(|id| !id.is_empty());
                self.settle(status, error, turn, deltas);
                self.send_next_prompt(output);
            }
            "turn/plan/updated" => {
                // Every update is the whole plan: a fresh snapshot item each time.
                deltas.push(Delta::ItemClose(ItemClose {
                    parent: None,
                    key: ItemKey::Anonymous("todos".into()),
                    shape: ItemShape::Todos(plan_steps(&params["plan"])),
                    status: ItemStatus::Completed,
                }));
            }
            "error" => {
                let message = str_field(&params["error"], "message").to_owned();
                let retrying = params.get("willRetry").and_then(Value::as_bool).unwrap_or(false);
                deltas.push(if retrying {
                    Delta::ProviderWarning(message)
                } else {
                    Delta::ProviderError(message)
                });
            }
            // Hooks, login state, thread status and other narration have no use in the timeline.
            _ => {}
        }
    }

    /// What a running command prints and how it ends, whatever became of the turn it
    /// started in. Says whether the notification was about one.
    fn command_notification(
        &mut self,
        method: &str,
        params: &Value,
        deltas: &mut Vec<Delta>,
    ) -> bool {
        let id = match method {
            "item/commandExecution/outputDelta" => str_field(params, "itemId"),
            "item/completed" => str_field(&params["item"], "id"),
            _ => return false,
        };
        let Some(index) = self.commands.iter().position(|command| command.item == id) else {
            return false;
        };
        if method == "item/completed" {
            let ended = self.commands.remove(index);
            item_completed(&params["item"], None, deltas);
            if ended.background {
                deltas.push(self.waits());
            }
        } else {
            output_delta(params, deltas);
        }
        true
    }

    fn item_started(&mut self, item: &Value, parent: Option<&str>, deltas: &mut Vec<Delta>) {
        let key = ItemKey::Provider(str_field(item, "id").to_owned());
        let parent_key = parent.map(|parent| ItemKey::Provider(parent.to_owned()));
        if str_field(item, "type") == "subAgentActivity" {
            // Its item settles at once; the sub-agent's thread runs on, and its end
            // settles the call in the timeline.
            let thread = str_field(item, "agentThreadId");
            if str_field(item, "kind") != "started" || thread.is_empty() {
                return;
            }
            let child = Child { spawn: item.clone(), parent: parent.map(str::to_owned) };
            self.children.insert(thread.to_owned(), child);
            deltas.push(Delta::ItemOpen(ItemOpen {
                key,
                shape: spawned(item, None),
                parent: parent_key,
            }));
        } else if let Some(shape) = tool_shape(item) {
            deltas.push(Delta::ItemOpen(ItemOpen { key, shape, parent: parent_key }));
        }
    }

    /// What a sub-agent's thread says, as steps under the item that started it.
    fn child_notification(
        &mut self,
        thread: &str,
        method: &str,
        params: &Value,
        deltas: &mut Vec<Delta>,
    ) {
        let Some(child) = self.children.get(thread) else {
            return;
        };
        let spawn = str_field(&child.spawn, "id").to_owned();
        match method {
            "item/started" => self.item_started(&params["item"], Some(&spawn), deltas),
            "item/agentMessage/delta" => {
                text_delta(params, TextChannel::AgentMessage, Some(&spawn), deltas);
            }
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                text_delta(params, TextChannel::Reasoning, Some(&spawn), deltas);
            }
            "item/commandExecution/outputDelta" => output_delta(params, deltas),
            "item/completed" => item_completed(&params["item"], Some(&spawn), deltas),
            "turn/completed" => {
                let turn = &params["turn"];
                let status = match str_field(turn, "status") {
                    "interrupted" => ItemStatus::Interrupted,
                    "failed" => ItemStatus::Failed,
                    _ => ItemStatus::Completed,
                };
                deltas.push(Delta::ItemClose(ItemClose {
                    key: ItemKey::Provider(spawn),
                    shape: spawned(&child.spawn, final_answer(turn)),
                    status,
                    parent: child.parent.clone().map(ItemKey::Provider),
                }));
            }
            _ => {}
        }
    }

    fn request(&mut self, id: Value, method: &str, params: &Value, output: &mut Output) {
        if method == "item/tool/requestUserInput" {
            self.ask_user(id, params, output);
            return;
        }
        let (default_title, detail) = match method {
            "item/commandExecution/requestApproval" => {
                ("Run this command?", params.get("command").and_then(Value::as_str))
            }
            "item/fileChange/requestApproval" => ("Apply these changes?", None),
            _ => {
                output.writes.push(self.peer.refuse(&id, method));
                return;
            }
        };
        if !self.turn_open || self.interrupted.contains(str_field(params, "turnId")) {
            output.writes.push(self.peer.respond(&id, json!({"decision": "cancel"})));
            return;
        }
        let title = match str_field(params, "reason") {
            "" => default_title,
            reason => reason,
        };
        let request_id = id.to_string();
        output.deltas.push(Delta::InteractionRequest(InteractionAsk {
            request_id: request_id.clone(),
            item: Some(ItemKey::Provider(str_field(params, "itemId").to_owned())),
            request: InteractionRequest::Approval(ApprovalRequest {
                title: title.to_owned(),
                detail: detail.map(str::to_owned),
                options: vec![
                    option("accept", "Allow", OptionKind::Allow),
                    option("acceptForSession", "Allow for this session", OptionKind::Allow),
                    option("decline", "Deny", OptionKind::Deny),
                ],
            }),
        }));
        self.approvals.insert(request_id, Approval { id, questions: None });
    }

    fn ask_user(&mut self, id: Value, params: &Value, output: &mut Output) {
        let asked: Vec<&Value> = params["questions"].as_array().into_iter().flatten().collect();
        if !self.turn_open
            || self.interrupted.contains(str_field(params, "turnId"))
            || asked.is_empty()
        {
            output.writes.push(self.peer.respond(&id, json!({"answers": {}})));
            return;
        }
        let questions: Vec<Question> =
            asked.iter().map(|question| user_input_question(question)).collect();
        let kept = asked
            .iter()
            .zip(&questions)
            .map(|(question, shown)| Asked {
                id: str_field(question, "id").to_owned(),
                labels: shown.options.iter().map(|option| option.label.clone()).collect(),
            })
            .collect();
        let request_id = id.to_string();
        output.deltas.push(Delta::InteractionRequest(InteractionAsk {
            request_id: request_id.clone(),
            item: Some(str_field(params, "itemId"))
                .filter(|item| !item.is_empty())
                .map(|item| ItemKey::Provider(item.to_owned())),
            request: InteractionRequest::Questions(questions),
        }));
        self.approvals.insert(request_id, Approval { id, questions: Some(kept) });
    }
}

fn item_completed(item: &Value, parent: Option<&str>, deltas: &mut Vec<Delta>) {
    let key = ItemKey::Provider(str_field(item, "id").to_owned());
    let parent = parent.map(|parent| ItemKey::Provider(parent.to_owned()));
    if let Some((channel, text)) = text_item(item) {
        // Reasoning is often withheld: the item comes, but empty.
        if !text.is_empty() {
            deltas.push(Delta::ItemTextClose(TextClose { key, channel, text: Some(text), parent }));
        }
    } else if let Some(shape) = tool_shape(item) {
        let status = match str_field(item, "status") {
            "failed" => ItemStatus::Failed,
            "declined" => ItemStatus::Declined,
            _ => ItemStatus::Completed,
        };
        deltas.push(Delta::ItemClose(ItemClose { key, shape, status, parent }));
    }
}

fn output_delta(params: &Value, deltas: &mut Vec<Delta>) {
    let text = str_field(params, "delta");
    if !text.is_empty() {
        deltas.push(Delta::ItemOutputDelta(OutputDelta {
            key: ItemKey::Provider(str_field(params, "itemId").to_owned()),
            text: text.to_owned(),
        }));
    }
}

fn text_delta(params: &Value, channel: TextChannel, parent: Option<&str>, deltas: &mut Vec<Delta>) {
    let text = str_field(params, "delta");
    if !text.is_empty() {
        deltas.push(Delta::ItemTextDelta(TextDelta {
            parent: parent.map(|parent| ItemKey::Provider(parent.to_owned())),
            key: ItemKey::Provider(str_field(params, "itemId").to_owned()),
            channel,
            text: text.to_owned(),
        }));
    }
}

impl LineBridge for Bridge {
    fn on_line(&mut self, line: &str) -> Output {
        let mut output = Output::default();
        // Our own limits read, whose id the peer does not track.
        if line.contains(crate::limits::READ_ID)
            && let Ok(message) = serde_json::from_str::<Value>(line)
            && message["id"] == crate::limits::READ_ID
        {
            // An account without such limits (an API key) answers with an error.
            if let Some(result) = message.get("result") {
                output.deltas.push(Delta::RateLimits(crate::limits::from_read(result)));
            }
            return output;
        }
        // The answer to our own `skills/list`. An error leaves the list as it was.
        if line.contains(SKILLS_ID)
            && let Ok(message) = serde_json::from_str::<Value>(line)
            && message["id"] == SKILLS_ID
        {
            if let Some(result) = message.get("result") {
                self.skills = skill_paths(result);
            }
            return output;
        }
        match self.peer.classify(line) {
            Incoming::Response { tag, result } => self.response(tag, result, &mut output),
            Incoming::Notification { method, params } => {
                self.notification(&method, &params, &mut output);
            }
            Incoming::Request { id, method, params } => {
                self.request(id, &method, &params, &mut output)
            }
            Incoming::Unknown(_) => {}
        }
        output
    }

    /// Input still waiting for the agent is lost with it, which is an error too.
    fn exited(&mut self, code: Option<i32>, stderr: Option<&str>) -> Vec<Delta> {
        let turn_open = std::mem::take(&mut self.turn_open);
        let error_if_idle = code != Some(0) || !self.waiting.is_empty();
        stdio::exited("codex", turn_open, error_if_idle, code, stderr)
    }
}

/// Codex merges this `mcp_servers` table into the user's own.
fn mcp_servers(servers: &[McpServer]) -> Value {
    let pairs = |pairs: &[(String, String)]| -> serde_json::Map<String, Value> {
        pairs.iter().map(|(name, value)| (name.clone(), json!(value))).collect()
    };
    let servers: serde_json::Map<String, Value> = servers
        .iter()
        .map(|server| {
            let config = match &server.transport {
                McpTransport::Stdio(stdio) => {
                    json!({"command": stdio.command, "args": stdio.args, "env": pairs(&stdio.env)})
                }
                McpTransport::Http(http) => {
                    json!({"url": http.url, "http_headers": pairs(&http.headers)})
                }
            };
            (server.name.clone(), config)
        })
        .collect();
    Value::Object(servers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_of(command: &str, actions: Value) -> Option<(String, Option<u32>, Option<u32>)> {
        let item =
            json!({"type": "commandExecution", "command": command, "commandActions": actions});
        match tool_shape(&item)? {
            ItemShape::FileRead(read) => Some((read.path, read.start_line, read.line_count)),
            _ => None,
        }
    }

    #[test]
    fn a_command_that_only_reads_a_file_is_a_read_of_its_lines() {
        let read = |command: &str| {
            read_of(
                command,
                json!([{"type": "read", "command": command, "name": "a.rs", "path": "/work/a.rs"}]),
            )
        };
        assert_eq!(read("cat a.rs"), Some(("/work/a.rs".into(), None, None)));
        assert_eq!(read("sed -n '20,59p' a.rs"), Some(("/work/a.rs".into(), Some(20), Some(40))));
        assert_eq!(read("head -n 30 a.rs"), Some(("/work/a.rs".into(), None, Some(30))));
        assert_eq!(read("sed -n '9,2p' a.rs"), Some(("/work/a.rs".into(), None, None)));
    }

    #[test]
    fn a_command_that_does_more_than_read_one_file_stays_a_command() {
        let read =
            json!({"type": "read", "command": "cat a.rs", "name": "a.rs", "path": "/work/a.rs"});
        let other = json!({"type": "unknown", "command": "touch b"});
        assert_eq!(read_of("cat a.rs; touch b", json!([read.clone(), other])), None);
        assert_eq!(read_of("cat a.rs a.rs", json!([read.clone(), read])), None);
        assert_eq!(read_of("touch b", json!([{"type": "unknown", "command": "touch b"}])), None);
    }

    fn config() -> Config {
        Config { cwd: "/work".into(), ..Config::default() }
    }

    /// The methods written, minus the limits read and `skills/list` that follow every handshake.
    fn methods(output: &Output) -> Vec<String> {
        output
            .writes
            .iter()
            .map(|line| {
                let value: Value = serde_json::from_str(line).unwrap();
                value["method"].as_str().unwrap_or("response").to_owned()
            })
            .filter(|method| method != crate::limits::READ && method != "skills/list")
            .collect()
    }

    fn notify(method: &str, params: Value) -> String {
        json!({"method": method, "params": params}).to_string()
    }

    /// A bridge with thread `th` ready and a turn started (`turn/start` is request 3).
    fn started() -> Bridge {
        let (mut bridge, _) = Bridge::new(config());
        bridge.on_line(r#"{"id":1,"result":{}}"#);
        bridge.on_line(r#"{"id":2,"result":{"thread":{"id":"th"}}}"#);
        assert_eq!(bridge.prompt("go").deltas, [Delta::TurnOpen]);
        bridge
    }

    #[test]
    fn the_thread_s_model_and_name_are_told_as_codex_says_them() {
        let (mut bridge, _) = Bridge::new(config());
        bridge.on_line(r#"{"id":1,"result":{}}"#);
        let thread = bridge.on_line(
            r#"{"id":2,"result":{"thread":{"id":"th","name":"Old name"},"model":"gpt-6.1-terra","reasoningEffort":"xhigh"}}"#,
        );
        let running = |model: &str| {
            Delta::SessionModel(SessionModel {
                model: Some(model.into()),
                effort: Some("xhigh".into()),
            })
        };
        assert_eq!(
            thread.deltas,
            [
                Delta::SessionIdentity("th".into()),
                running("gpt-6.1-terra"),
                Delta::SessionTitle("Old name".into())
            ]
        );
        let renamed = notify("thread/name/updated", json!({"threadId": "th", "threadName": "New"}));
        assert_eq!(bridge.on_line(&renamed).deltas, [Delta::SessionTitle("New".into())]);
        let rerouted = notify(
            "model/rerouted",
            json!({"threadId": "th", "turnId": "tu",
            "fromModel": "gpt-6.1-terra", "toModel": "gpt-6.1-mini", "reason": "highRiskCyberActivity"}),
        );
        assert_eq!(bridge.on_line(&rerouted).deltas, [running("gpt-6.1-mini")]);
        // Another thread's (a sub-agent's) name is not this one's.
        let theirs = notify("thread/name/updated", json!({"threadId": "child", "threadName": "X"}));
        assert!(
            !bridge.on_line(&theirs).deltas.iter().any(|d| matches!(d, Delta::SessionTitle(_)))
        );
    }

    #[test]
    fn request_user_input_is_asked_at_once_and_answered_by_question_id() {
        let mut bridge = started();
        let ask = json!({"id": 9, "method": "item/tool/requestUserInput", "params": {
        "threadId": "th", "turnId": "tu", "itemId": "call-1", "isBlocking": true,
        "questions": [
            {"id": "scope", "header": "Scope", "question": "How far?", "isOther": true,
             "options": [{"label": "Small", "description": "One file"},
                         {"label": "Large", "description": "Everything"}]},
            {"id": "name", "header": "Name", "question": "What name?", "options": null},
        ]}})
        .to_string();
        let output = bridge.on_line(&ask);
        let [Delta::InteractionRequest(asked)] = output.deltas.as_slice() else {
            panic!("expected one interaction, got {:?}", output.deltas);
        };
        let InteractionRequest::Questions(questions) = &asked.request else {
            panic!("expected questions, got {:?}", asked.request);
        };
        assert_eq!(questions[0].header.as_deref(), Some("Scope"));
        assert_eq!(questions[0].options[1].label, "Large");
        assert_eq!(questions[0].options[1].description.as_deref(), Some("Everything"));
        assert!(questions[0].allow_text && !questions[0].multi_select);
        assert!(questions[1].options.is_empty() && questions[1].allow_text);

        let answers = InteractionResolution::Answers(vec![
            QuestionAnswer { selected: vec!["1".into()], text: Some("but not docs".into()) },
            QuestionAnswer { selected: vec![], text: Some("qcc".into()) },
        ]);
        let reply = bridge.resolve(&asked.request_id, &answers).unwrap();
        let reply: Value = serde_json::from_str(&reply.writes[0]).unwrap();
        assert_eq!(reply["id"], 9);
        assert_eq!(
            reply["result"],
            json!({"answers": {"scope": {"answers": ["Large", "user_note: but not docs"]},
                               "name": {"answers": ["qcc"]}}})
        );

        // Unanswered, or cut short by an interrupt, it comes back empty.
        bridge.on_line(&ask);
        let interrupt = bridge.interrupt();
        assert!(
            interrupt.writes.iter().any(|line| line.contains(r#""result":{"answers":{}}"#)),
            "{interrupt:?}"
        );
    }

    #[test]
    fn usage_counts_cached_input_apart_from_the_input() {
        let mut bridge = started();
        let part = |input: u64, cached: Option<u64>, output: u64, total: Option<u64>| {
            let mut part = json!({"inputTokens": input, "outputTokens": output});
            if let Some(cached) = cached {
                part["cachedInputTokens"] = json!(cached);
            }
            if let Some(total) = total {
                part["totalTokens"] = json!(total);
            }
            part
        };
        let usage = |bridge: &mut Bridge, total: Value, last: Value| {
            let params = json!({"threadId": "th",
                "tokenUsage": {"total": total, "last": last, "modelContextWindow": 1000}});
            let deltas = bridge.on_line(&notify("thread/tokenUsage/updated", params)).deltas;
            match deltas.as_slice() {
                [Delta::Usage(usage)] => *usage,
                other => panic!("expected one usage report, got {other:?}"),
            }
        };
        let tokens = |input: u64, output: u64, cached: Option<u64>| TokenUsage {
            input_tokens: input,
            output_tokens: output,
            cached_input_tokens: cached,
        };

        let report = usage(
            &mut bridge,
            part(22_284, Some(12_160), 5, Some(22_289)),
            part(300, Some(200), 7, Some(307)),
        );
        assert_eq!(report.total, tokens(10_124, 5, Some(12_160)));
        assert_eq!(report.last, tokens(100, 7, Some(200)));
        assert_eq!(report.context_used, Some(307));

        // Without its total, the context is the last request's input, cached or not, and output.
        let report = usage(&mut bridge, part(30, None, 1, None), part(30, Some(50), 1, None));
        assert_eq!(report.total, tokens(30, 1, None));
        assert_eq!(report.last, tokens(0, 1, Some(50)));
        assert_eq!(report.context_used, Some(51));
    }

    #[test]
    fn another_thread_never_ends_the_turn_and_a_sub_agent_s_steps_go_under_its_item() {
        let mut bridge = started();
        bridge.on_line(r#"{"id":3,"result":{}}"#);
        let own = |turn: &str| json!({"threadId": "th", "turnId": turn});
        bridge.on_line(&notify("turn/started", json!({"threadId": "th", "turn": {"id": "t"}})));
        let spawn = json!({"type": "subAgentActivity", "id": "call_1", "kind": "started",
                           "agentThreadId": "kid", "agentPath": "/root/find_it"});
        let mut started = own("t");
        started["item"] = spawn;
        let opened = bridge.on_line(&notify("item/started", started));
        assert!(matches!(&opened.deltas[..], [Delta::ItemOpen(ItemOpen { parent: None, .. })]));

        let step = json!({"threadId": "kid", "turnId": "k",
                          "item": {"type": "agentMessage", "id": "m", "text": "Found"}});
        let said = bridge.on_line(&notify("item/completed", step));
        assert!(matches!(
            &said.deltas[..],
            [Delta::ItemTextClose(TextClose { parent: Some(ItemKey::Provider(parent)), .. })]
                if parent == "call_1"
        ));
        let done = json!({"threadId": "kid", "turn": {"id": "k", "status": "completed",
            "items": [{"type": "agentMessage", "id": "m", "text": "Found"}]}});
        let closed = bridge.on_line(&notify("turn/completed", done));
        let [Delta::ItemClose(ItemClose { shape: ItemShape::Tool(tool), .. })] = &closed.deltas[..]
        else {
            panic!("expected the sub-agent's item to close: {:?}", closed.deltas);
        };
        assert_eq!(tool.output.as_deref(), Some("Found"));
        // A thread nobody started is not ours to show.
        let stray = json!({"threadId": "other", "turn": {"id": "x", "status": "completed"}});
        assert!(bridge.on_line(&notify("turn/completed", stray)).deltas.is_empty());

        let ended = json!({"threadId": "th", "turn": {"id": "t", "status": "completed"}});
        assert!(matches!(
            &bridge.on_line(&notify("turn/completed", ended)).deltas[..],
            [Delta::TurnBoundary(_)]
        ));
    }

    #[test]
    fn a_sleep_is_waited_on_until_it_ends_or_its_turn_does() {
        let mut bridge = started();
        bridge.on_line(r#"{"id":3,"result":{}}"#);
        bridge.on_line(&notify("turn/started", json!({"turn": {"id": "t"}})));
        let sleep = json!({"type": "sleep", "id": "s1", "durationMs": 240000, "startedAtMs": 1000});
        let started =
            bridge.on_line(&notify("item/started", json!({"turnId": "t", "item": sleep})));
        assert_eq!(
            started.deltas,
            [Delta::Waits(vec![AgentWait {
                id: "s1".into(),
                kind: WaitKind::Timer,
                label: "Sleeping".into(),
                at: Some(241000),
                after_ms: Some(240000),
                every: None,
                can_stop: false,
                passive: false,
            }])]
        );
        let woke = bridge.on_line(&notify("item/completed", json!({"turnId": "t", "item": sleep})));
        assert_eq!(woke.deltas, [Delta::Waits(Vec::new())]);

        // Cut short with its turn.
        bridge.on_line(&notify("item/started", json!({"turnId": "t", "item": sleep})));
        let done = notify("turn/completed", json!({"turn": {"id": "t", "status": "interrupted"}}));
        let deltas = bridge.on_line(&done).deltas;
        assert_eq!(deltas[0], Delta::Waits(Vec::new()));
        assert!(matches!(deltas[1], Delta::TurnBoundary(_)));
    }

    #[test]
    fn compacting_waits_for_the_thread_and_runs_as_a_turn() {
        let (mut bridge, _) = Bridge::new(Config { resume: Some("old".into()), ..config() });
        assert_eq!(bridge.compact(), Output::default(), "held until the thread is resumed");
        bridge.on_line(r#"{"id":1,"result":{}}"#);
        let ready = bridge.on_line(r#"{"id":2,"result":{"thread":{"id":"old"}}}"#);
        assert_eq!(methods(&ready), ["thread/compact/start"]);
        assert!(ready.deltas.contains(&Delta::TurnOpen));
        bridge.on_line(r#"{"id":3,"result":{}}"#);
        bridge.on_line(&notify("turn/started", json!({"turn": {"id": "t"}})));
        let item = json!({"type": "contextCompaction", "id": "c"});
        let compacted =
            bridge.on_line(&notify("item/completed", json!({"turnId": "t", "item": item})));
        assert_eq!(
            compacted.deltas,
            [Delta::ContextCompacted(Compaction {
                automatic: false,
                tokens_before: None,
                tokens_after: None
            })]
        );
        let done = bridge.on_line(&notify(
            "turn/completed",
            json!({"turn": {"id": "t", "status": "completed"}}),
        ));
        assert!(matches!(done.deltas[..], [Delta::TurnBoundary(_)]), "{:?}", done.deltas);

        // A compaction Codex chose to do in a turn of the user's is its own.
        let mut bridge = started();
        bridge.on_line(r#"{"id":3,"result":{"turn":{"id":"u"}}}"#);
        let item = json!({"type": "contextCompaction", "id": "c2"});
        let auto = bridge.on_line(&notify("item/completed", json!({"turnId": "u", "item": item})));
        let [Delta::ContextCompacted(compaction)] = &auto.deltas[..] else {
            panic!("expected a compaction: {:?}", auto.deltas);
        };
        assert!(compaction.automatic);
    }

    #[test]
    fn a_plan_update_is_a_task_list_snapshot() {
        let mut bridge = started();
        bridge.on_line(r#"{"id":3,"result":{"turn":{"id":"u"}}}"#);
        let plan = json!({"turnId": "u", "explanation": "first things first", "plan": [
            {"step": "Read the code", "status": "completed"},
            {"step": "Write the test", "status": "inProgress"},
            {"step": "Fix it", "status": "pending"}]});
        let updated = bridge.on_line(&notify("turn/plan/updated", plan));
        assert_eq!(
            updated.deltas,
            [Delta::ItemClose(ItemClose {
                parent: None,
                key: ItemKey::Anonymous("todos".into()),
                shape: ItemShape::Todos(vec![
                    Todo {
                        text: "Read the code".into(),
                        status: TodoStatus::Completed,
                        active_form: None
                    },
                    Todo {
                        text: "Write the test".into(),
                        status: TodoStatus::InProgress,
                        active_form: None
                    },
                    Todo { text: "Fix it".into(), status: TodoStatus::Pending, active_form: None },
                ]),
                status: ItemStatus::Completed,
            })]
        );
    }

    #[test]
    fn handshake_then_prompt() {
        let (mut bridge, handshake) =
            Bridge::new(Config { model: Some("gpt-x".into()), ..config() });
        assert_eq!(methods(&handshake), ["initialize"]);
        assert_eq!(bridge.prompt("hello"), Output::default(), "held until the thread exists");

        let initialized = bridge.on_line(r#"{"id":1,"result":{"userAgent":"x"}}"#);
        assert_eq!(methods(&initialized), ["initialized", "thread/start"]);
        assert!(initialized.writes[2].contains("\"id\":\"qcc-rate-limits\""));
        assert!(initialized.writes[1].contains("\"model\":\"gpt-x\""));
        assert!(!initialized.writes[1].contains("writable_roots"));
        assert!(!initialized.writes[1].contains("model_reasoning_effort"));

        let ready = bridge.on_line(r#"{"id":2,"result":{"thread":{"id":"th"}}}"#);
        assert_eq!(methods(&ready), ["turn/start"]);
        assert_eq!(ready.deltas, [Delta::SessionIdentity("th".into()), Delta::TurnOpen]);
        assert!(ready.writes[0].contains("\"threadId\":\"th\""));
    }

    #[test]
    fn with_memory_off_codex_neither_reads_nor_learns_from_the_thread() {
        let (mut bridge, handshake) = Bridge::new(Config { memory_off: true, ..config() });
        let init: Value = serde_json::from_str(&handshake.writes[0]).unwrap();
        assert_eq!(init["params"]["capabilities"]["experimentalApi"], true);
        let initialized = bridge.on_line(r#"{"id":1,"result":{}}"#);
        let start: Value = serde_json::from_str(&initialized.writes[1]).unwrap();
        assert_eq!(start["params"]["config"]["features"], json!({"memories": false}));

        let ready = bridge.on_line(r#"{"id":2,"result":{"thread":{"id":"th"}}}"#);
        let set: Value = serde_json::from_str(&ready.writes[0]).unwrap();
        assert_eq!(set["method"], "thread/memoryMode/set");
        assert_eq!(set["params"], json!({"threadId": "th", "mode": "disabled"}));
        let id = set["id"].as_u64().unwrap();
        let refused = bridge.on_line(&format!(
            r#"{{"id":{id},"error":{{"code":-32600,"message":"experimental"}}}}"#
        ));
        assert!(
            matches!(&refused.deltas[..], [Delta::ProviderWarning(text)] if text.contains("own memory")),
            "{:?}",
            refused.deltas
        );

        let (mut plain, _) = Bridge::new(config());
        let initialized = plain.on_line(r#"{"id":1,"result":{}}"#);
        assert!(!initialized.writes[1].contains("memories"));
        let ready = plain.on_line(r#"{"id":2,"result":{"thread":{"id":"th"}}}"#);
        assert!(!ready.writes.iter().any(|write| write.contains("memoryMode")));
    }

    #[test]
    fn the_effort_holds_for_the_session() {
        let (mut bridge, _) = Bridge::new(Config {
            resume: Some("old".into()),
            effort: Some("high".into()),
            ..config()
        });
        let resume = bridge.on_line(r#"{"id":1,"result":{}}"#);
        assert_eq!(methods(&resume), ["initialized", "thread/resume"]);
        assert!(resume.writes[1].contains("\"model_reasoning_effort\":\"high\""));
    }

    #[test]
    fn the_project_folders_are_writable_roots() {
        let (mut bridge, _) =
            Bridge::new(Config { writable_roots: vec!["/api".into(), "/web".into()], ..config() });
        let initialized = bridge.on_line(r#"{"id":1,"result":{}}"#);
        let start: serde_json::Value = serde_json::from_str(&initialized.writes[1]).unwrap();
        assert_eq!(
            start["params"]["config"],
            json!({"sandbox_workspace_write": {"writable_roots": ["/api", "/web"]}})
        );
    }

    #[test]
    fn mcp_startup_is_reported_between_turns() {
        let (mut bridge, _) = Bridge::new(config());
        bridge.on_line(r#"{"id":1,"result":{}}"#);
        let status = |name: &str, status: &str, error: Value| {
            notify(
                "mcpServer/startupStatus/updated",
                json!({"threadId": "th", "name": name, "status": status, "error": error}),
            )
        };
        assert_eq!(
            bridge.on_line(&status("docs", "starting", Value::Null)).deltas,
            [Delta::McpStatus(McpStatus {
                name: "docs".into(),
                state: McpState::Starting,
                error: None
            })]
        );
        assert_eq!(
            bridge.on_line(&status("docs", "failed", json!("MCP startup failed"))).deltas,
            [Delta::McpStatus(McpStatus {
                name: "docs".into(),
                state: McpState::Failed,
                error: Some("MCP startup failed".into())
            })]
        );
        assert!(bridge.on_line(&status("docs", "brand-new", Value::Null)).deltas.is_empty());
    }

    #[test]
    fn mcp_servers_are_a_config_override() {
        let (mut bridge, _) = Bridge::new(Config {
            resume: Some("old".into()),
            writable_roots: vec!["/api".into()],
            mcp_servers: vec![
                McpServer {
                    name: "docs".into(),
                    transport: McpTransport::Stdio(McpStdio {
                        command: "npx".into(),
                        args: vec!["docs-mcp".into()],
                        env: vec![("TOKEN".into(), "t".into())],
                    }),
                },
                McpServer {
                    name: "web".into(),
                    transport: McpTransport::Http(McpHttp {
                        url: "https://example.com/mcp".into(),
                        headers: vec![("Authorization".into(), "Bearer x".into())],
                    }),
                },
            ],
            ..config()
        });
        let initialized = bridge.on_line(r#"{"id":1,"result":{}}"#);
        assert_eq!(methods(&initialized), ["initialized", "thread/resume"]);
        let resume: Value = serde_json::from_str(&initialized.writes[1]).unwrap();
        assert_eq!(
            resume["params"]["config"],
            json!({
                "sandbox_workspace_write": {"writable_roots": ["/api"]},
                "mcp_servers": {
                    "docs": {"command": "npx", "args": ["docs-mcp"], "env": {"TOKEN": "t"}},
                    "web": {"url": "https://example.com/mcp",
                            "http_headers": {"Authorization": "Bearer x"}},
                },
            })
        );
    }

    #[test]
    fn resume_falls_back_to_a_new_thread() {
        let (mut bridge, _) = Bridge::new(Config { resume: Some("old".into()), ..config() });
        let resume = bridge.on_line(r#"{"id":1,"result":{}}"#);
        assert_eq!(methods(&resume), ["initialized", "thread/resume"]);
        assert!(resume.writes[1].contains("\"threadId\":\"old\""));

        let gone =
            bridge.on_line(r#"{"id":2,"error":{"code":-32600,"message":"no rollout found"}}"#);
        assert_eq!(methods(&gone), ["thread/start"]);
        assert!(
            matches!(&gone.deltas[..], [Delta::ProviderWarning(w)] if w.contains("no rollout found"))
        );
        let fresh = bridge.on_line(r#"{"id":3,"result":{"thread":{"id":"new"}}}"#);
        assert_eq!(fresh.deltas, [Delta::SessionIdentity("new".into())]);

        // A thread that resumes under its own id announces nothing.
        let (mut bridge, _) = Bridge::new(Config { resume: Some("old".into()), ..config() });
        bridge.on_line(r#"{"id":1,"result":{}}"#);
        assert!(bridge.on_line(r#"{"id":2,"result":{"thread":{"id":"old"}}}"#).deltas.is_empty());
    }

    #[test]
    fn a_fork_goes_through_a_turn_and_each_turn_ends_at_its_id() {
        let fork = || Config { resume: Some("old".into()), fork_at: Some("t1".into()), ..config() };
        let (mut bridge, _) = Bridge::new(fork());
        let asked = bridge.on_line(r#"{"id":1,"result":{}}"#);
        assert_eq!(methods(&asked), ["initialized", "thread/fork"]);
        let request: Value = serde_json::from_str(&asked.writes[1]).unwrap();
        assert_eq!(request["params"]["threadId"], "old");
        assert_eq!(request["params"]["lastTurnId"], "t1");
        assert_eq!(request["params"]["cwd"], "/work");
        let forked = bridge.on_line(r#"{"id":2,"result":{"thread":{"id":"new"}}}"#);
        assert_eq!(forked.deltas, [Delta::SessionIdentity("new".into())]);

        bridge.prompt("go");
        bridge.on_line(&notify("turn/started", json!({"turn": {"id": "t9"}})));
        let done = bridge.on_line(&notify(
            "turn/completed",
            json!({"turn": {"id": "t9", "status": "completed"}}),
        ));
        let [Delta::TurnBoundary(boundary)] = &done.deltas[..] else {
            panic!("expected the boundary: {:?}", done.deltas);
        };
        assert_eq!(boundary.point.as_deref(), Some("t9"));

        // A fork that fails is not quietly a new conversation.
        let (mut bridge, _) = Bridge::new(fork());
        bridge.on_line(r#"{"id":1,"result":{}}"#);
        let refused = bridge.on_line(r#"{"id":2,"error":{"code":-32600,"message":"no turn"}}"#);
        assert!(refused.fatal, "{refused:?}");
        assert!(methods(&refused).is_empty(), "{refused:?}");
    }

    #[test]
    fn an_interrupt_before_the_turn_has_an_id_is_sent_when_it_gets_one() {
        let mut bridge = started();
        let early = bridge.interrupt();
        assert_eq!(methods(&early), Vec::<String>::new());
        assert!(
            matches!(&early.deltas[..], [Delta::TurnBoundary(b)] if b.status == TurnStatus::Interrupted)
        );

        let late = bridge.on_line(r#"{"id":3,"result":{"turn":{"id":"t1"}}}"#);
        assert_eq!(methods(&late), ["turn/interrupt"]);
        assert!(late.writes[0].contains("\"turnId\":\"t1\""));

        // The next prompt waits until the agent has finished with the old turn.
        assert_eq!(bridge.prompt("next"), Output::default());
        let stale =
            notify("item/agentMessage/delta", json!({"turnId": "t1", "itemId": "m", "delta": "x"}));
        assert_eq!(bridge.on_line(&stale), Output::default());
        let done = notify("turn/completed", json!({"turn": {"id": "t1", "status": "interrupted"}}));
        let next = bridge.on_line(&done);
        assert_eq!(methods(&next), ["turn/start"]);
        assert_eq!(next.deltas, [Delta::TurnOpen]);
    }

    #[test]
    fn the_permission_mode_sets_sandbox_policy_and_reviewer() {
        let thread_start = |mode| {
            let (mut bridge, _) = Bridge::new(Config { mode, ..config() });
            let output = bridge.on_line(r#"{"id":1,"result":{}}"#);
            let request: Value = serde_json::from_str(&output.writes[1]).unwrap();
            request["params"].clone()
        };
        let knobs = |mode| {
            let params = thread_start(Some(mode));
            let text = |name: &str| params[name].as_str().unwrap_or("-").to_owned();
            [text("approvalPolicy"), text("sandbox"), text("approvalsReviewer")].join(" ")
        };
        assert_eq!(knobs(PermissionMode::ReadOnly), "never read-only -");
        assert_eq!(knobs(PermissionMode::Ask), "untrusted workspace-write user");
        assert_eq!(knobs(PermissionMode::AcceptEdits), "on-request workspace-write user");
        assert_eq!(knobs(PermissionMode::Auto), "on-request workspace-write auto_review");
        assert_eq!(knobs(PermissionMode::Full), "never danger-full-access -");
        assert_eq!(thread_start(None), json!({"cwd": "/work"}));
    }

    #[test]
    fn steering_waits_for_the_turn_id_and_names_it() {
        let mut bridge = started();
        assert_eq!(bridge.steer("also this"), Output::default(), "the turn has no id yet");
        let known = bridge.on_line(r#"{"id":3,"result":{"turn":{"id":"t1"}}}"#);
        assert_eq!(methods(&known), ["turn/steer"]);
        assert!(known.writes[0].contains("\"expectedTurnId\":\"t1\""));
        assert!(known.writes[0].contains("also this"));
        assert!(known.deltas.is_empty(), "a steer opens no turn");

        assert_eq!(methods(&bridge.steer("and that")), ["turn/steer"]);
        // The turn was already over on the agent's side.
        let refused =
            bridge.on_line(r#"{"id":5,"error":{"code":-32600,"message":"no active turn"}}"#);
        assert!(
            matches!(&refused.deltas[..], [Delta::ProviderError(e)] if e.contains("no active turn"))
        );

        // With no turn running, a steer is simply the next prompt.
        let done = notify("turn/completed", json!({"turn": {"id": "t1", "status": "completed"}}));
        bridge.on_line(&done);
        let next = bridge.steer("late");
        assert_eq!(methods(&next), ["turn/start"]);
        assert_eq!(next.deltas, [Delta::TurnOpen]);
    }

    #[test]
    fn a_refused_turn_fails_and_the_queue_moves_on() {
        let mut bridge = started();
        bridge.prompt("second");
        let refused =
            bridge.on_line(r#"{"id":3,"error":{"code":-32000,"message":"usage limit reached"}}"#);
        assert_eq!(methods(&refused), ["turn/start"]);
        assert!(matches!(
            &refused.deltas[..],
            [Delta::TurnBoundary(b), Delta::TurnOpen]
                if b.status == TurnStatus::Failed && b.error.as_deref() == Some("usage limit reached")
        ));
    }

    #[test]
    fn items_map_to_shapes() {
        let mut bridge = started();
        let change = json!({"type": "fileChange", "id": "fc", "status": "completed", "changes": [
            {"path": "a.rs", "kind": "update", "diff": "@@ a"},
            {"path": "b.rs", "kind": "add", "diff": "@@ b"},
        ]});
        let closed =
            bridge.on_line(&notify("item/completed", json!({"turnId": "t", "item": change})));
        let [Delta::ItemClose(close)] = &closed.deltas[..] else { panic!("{closed:?}") };
        assert_eq!(
            close.shape,
            ItemShape::FileChange(FileChangeItem {
                path: "a.rs, b.rs".into(),
                diff: Some("@@ a\n@@ b".into())
            })
        );

        let mcp = json!({"type": "mcpToolCall", "id": "m", "server": "docs", "tool": "search",
            "status": "failed", "arguments": {"q": 1}, "result": null, "error": {"message": "boom"}});
        let closed = bridge.on_line(&notify("item/completed", json!({"turnId": "t", "item": mcp})));
        let [Delta::ItemClose(close)] = &closed.deltas[..] else { panic!("{closed:?}") };
        assert_eq!(close.status, ItemStatus::Failed);
        assert!(
            matches!(&close.shape, ItemShape::Tool(t) if t.name == "docs.search" && t.output.is_some())
        );

        // Empty reasoning and the echo of the user's message make no items.
        let reasoning = json!({"type": "reasoning", "id": "r", "summary": [], "content": []});
        let user = json!({"type": "userMessage", "id": "u", "content": []});
        for item in [reasoning, user] {
            let output =
                bridge.on_line(&notify("item/completed", json!({"turnId": "t", "item": item})));
            assert_eq!(output, Output::default());
        }
        let summary =
            json!({"type": "reasoning", "id": "r2", "summary": ["a", "b"], "content": []});
        let output =
            bridge.on_line(&notify("item/completed", json!({"turnId": "t", "item": summary})));
        assert!(
            matches!(&output.deltas[..], [Delta::ItemTextClose(c)] if c.text.as_deref() == Some("a\nb"))
        );
    }

    #[test]
    fn errors_and_unknown_requests() {
        let mut bridge = started();
        let retry = notify(
            "error",
            json!({"turnId": "t", "willRetry": true, "error": {"message": "reconnecting"}}),
        );
        assert_eq!(bridge.on_line(&retry).deltas, [Delta::ProviderWarning("reconnecting".into())]);
        let fatal = notify(
            "error",
            json!({"turnId": "t", "willRetry": false, "error": {"message": "nope"}}),
        );
        assert_eq!(bridge.on_line(&fatal).deltas, [Delta::ProviderError("nope".into())]);
        // Between turns too.
        let (mut idle, _) = Bridge::new(config());
        let mcp = notify("error", json!({"willRetry": false, "error": {"message": "mcp down"}}));
        assert_eq!(idle.on_line(&mcp).deltas, [Delta::ProviderError("mcp down".into())]);

        let refused = bridge.on_line(r#"{"id":9,"method":"item/tool/call","params":{}}"#);
        assert!(refused.writes[0].contains("-32601"));
        assert!(bridge.resolve("nope", &InteractionResolution::Cancelled).is_err());

        let failed = notify(
            "turn/completed",
            json!({"turn": {"id": "t", "status": "failed", "error": {"message": "model overloaded"}}}),
        );
        assert!(matches!(
            &bridge.on_line(&failed).deltas[..],
            [Delta::TurnBoundary(b)] if b.error.as_deref() == Some("model overloaded")
        ));
    }

    fn attachment(name: &str, mime: &str, data: Option<&[u8]>) -> Attachment {
        Attachment {
            name: name.into(),
            mime: mime.into(),
            path: format!("/data/attachments/{name}"),
            size: 3,
            data: data.map(<[u8]>::to_vec),
        }
    }

    #[test]
    fn images_are_read_by_codex_from_their_files() {
        let attachments = [attachment("shot.png", "image/png", Some(b"abc"))];
        let message = qcc_plugin_sdk::message("look", &[], &attachments, true);
        let (mut bridge, _) = Bridge::new(config());
        bridge.on_line(r#"{"id":1,"result":{}}"#);
        bridge.on_line(r#"{"id":2,"result":{"thread":{"id":"th"}}}"#);
        let output = bridge.prompt_message(&message);
        assert_eq!(methods(&output), ["turn/start"]);
        let request: Value = serde_json::from_str(&output.writes[0]).unwrap();
        assert_eq!(
            request["params"]["input"],
            json!([
                {"type": "localImage", "path": "/data/attachments/shot.png"},
                {"type": "text", "text": "look", "text_elements": []},
            ])
        );
    }

    #[test]
    fn a_skill_named_with_a_slash_goes_as_codex_s_own() {
        let mut bridge = started();
        bridge.on_line(&notify("turn/completed", json!({"turn": {"id": "t1"}})));
        bridge.on_line(
            &json!({"id": SKILLS_ID, "result": {"data": [{"cwd": "/w", "skills": [
                {"name": "tdd", "path": "/w/.agents/skills/tdd/SKILL.md", "enabled": true},
                {"name": "off", "path": "/o/SKILL.md", "enabled": false},
            ]}]}})
            .to_string(),
        );
        let sent = |bridge: &mut Bridge, text: &str| -> Value {
            let output = bridge.prompt(text);
            let request: Value = serde_json::from_str(&output.writes[0]).unwrap();
            bridge.on_line(&notify("turn/completed", json!({"turn": {"id": "t"}})));
            request["params"]["input"].clone()
        };
        assert_eq!(
            sent(&mut bridge, "/tdd the parser"),
            json!([
                {"type": "skill", "name": "tdd", "path": "/w/.agents/skills/tdd/SKILL.md"},
                {"type": "text", "text": "$tdd the parser", "text_elements": []},
            ])
        );
        for plain in ["/off now", "/usr/bin/env", "use /tdd later"] {
            assert_eq!(
                sent(&mut bridge, plain),
                json!([{"type": "text", "text": plain, "text_elements": []}]),
                "{plain}"
            );
        }
        // A skill added on disk: Codex says so and the list is asked for again.
        let changed = bridge.on_line(&notify("skills/changed", json!({})));
        assert!(changed.writes[0].contains("skills/list"), "{:?}", changed.writes);
    }
}
