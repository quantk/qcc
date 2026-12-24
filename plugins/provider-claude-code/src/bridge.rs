//! The Claude Code dialect: stream-json lines in, deltas and stream-json lines out.
//!
//! Verified against Claude Code 2.1.325 (recordings in `fixtures/`). What the bridge
//! relies on:
//!
//! * a user message written while no turn runs starts one, which ends with exactly
//!   one `result`; a message written during a turn joins it at the next step and
//!   gets no `result` of its own;
//! * every turn starts with a `system`/`init` message;
//! * text streams as `stream_event` deltas, and each finished block arrives again,
//!   complete, in an `assistant` message;
//! * with `--permission-prompt-tool stdio` a permission prompt is a `control_request`
//!   `can_use_tool`, answered by a `control_response`;
//! * `AskUserQuestion` comes the same way; the choices go back in its input as
//!   `answers`, keyed by question text; allowing it without them tells the agent
//!   nobody answered;
//! * `get_context_usage` is answered with what `/context` shows, without a request
//!   to the model;
//! * usage limits come in `rate_limit_event`s and in the answer to `get_usage`
//!   (see [`crate::limits`]);
//! * the task list is whole in each `TodoWrite`, or, in 2.1.332, one task at a time
//!   via `TaskCreate`/`TaskUpdate` (see [`crate::tasks`]). A sub-agent's list is its
//!   own: its calls are shown as plain tool calls;
//! * background waits (commands, monitors, sub-agents, wakeups, scheduled prompts)
//!   come in `system` messages, tool results and `command_lifecycle` messages (see
//!   [`crate::waits`]); when one fires, the agent starts a turn on its own, which
//!   begins with `init` like any other;
//! * a sub-agent (the `Agent` tool, `Task` in older versions) is not streamed: its
//!   messages come whole, with `parent_tool_use_id` naming the call that runs it.
//!   One sent to the background goes on after its call returned and after the
//!   turn ended; `task_started` ties its task id to the call, and
//!   `task_notification` says it is done. How it reports back is in
//!   [`crate::subagents`];
//! * what a command prints is not on the stream but in a file (see [`crate::output`]).

use std::collections::{HashMap, HashSet};

use qcc_plugin_sdk::json::str_field;
pub use qcc_plugin_sdk::stdio::Output;

use crate::output::{Call, OutputSource, Outputs};
use crate::subagents::{self, HANDBACK_TOOL};
use crate::tasks::{Tasks, is_task_tool};
use crate::waits::Waits;
use qcc_plugin_sdk::stdio::{self, LineBridge};
use qcc_plugin_sdk::types::*;
use qcc_plugin_sdk::{
    Message, add_usage, attachments_note, base64, boundary_at, message, option, slash_command,
};
use serde_json::{Value, json};

/// Prefixes of the ids of our own control requests.
const MCP_QUERY: &str = "qcc-mcp-";
/// Before the id of the task to stop.
const STOP_TASK: &str = "qcc-stop-";
const MCP_SET: &str = "qcc-set-mcp-";
const CONTEXT_QUERY: &str = "qcc-context-";
const USAGE_QUERY: &str = "qcc-usage-";
/// Entries kept per part of the context, largest first.
const CONTEXT_ENTRIES: usize = 20;
/// How often, and for how long, servers still connecting are asked after.
const MCP_POLL_MS: u64 = 1000;
const MCP_POLLS: u32 = 30;

/// Its permission prompt is really a set of questions for the user.
const ASK_TOOL: &str = "AskUserQuestion";

struct Approval {
    tool_use_id: String,
    input: Value,
    /// Set for `AskUserQuestion`: its questions, asked together.
    asking: Option<Asking>,
}

struct Asking {
    questions: Vec<Value>,
}

impl Asking {
    fn of(input: &Value) -> Option<Self> {
        let questions: Vec<Value> = input["questions"]
            .as_array()?
            .iter()
            .filter(|question| !str_field(question, "question").is_empty())
            .cloned()
            .collect();
        (!questions.is_empty()).then_some(Asking { questions })
    }

    fn request(&self, request_id: &str, tool_use_id: &str) -> Delta {
        let questions = self.questions.iter().map(asked).collect();
        Delta::InteractionRequest(InteractionAsk {
            request_id: request_id.to_owned(),
            item: (!tool_use_id.is_empty()).then(|| ItemKey::Provider(tool_use_id.to_owned())),
            request: InteractionRequest::Questions(questions),
        })
    }

    /// The `answers` Claude Code takes, keyed by question text; `None` unless every
    /// question has one. Several choices are joined by ", ", as Claude Code joins them.
    fn answers(
        &self,
        resolution: &InteractionResolution,
    ) -> Option<serde_json::Map<String, Value>> {
        let InteractionResolution::Answers(answers) = resolution else {
            return None;
        };
        if answers.len() != self.questions.len() {
            return None;
        }
        let mut keyed = serde_json::Map::new();
        for (question, answer) in self.questions.iter().zip(answers) {
            let mut parts: Vec<String> = answer
                .selected
                .iter()
                .filter_map(|id| {
                    let at: usize = id.parse().ok()?;
                    Some(str_field(question["options"].get(at)?, "label").to_owned())
                })
                .collect();
            parts.extend(
                answer
                    .text
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned),
            );
            if parts.is_empty() {
                return None;
            }
            keyed.insert(
                str_field(question, "question").to_owned(),
                Value::String(parts.join(", ")),
            );
        }
        Some(keyed)
    }
}

/// One of `AskUserQuestion`'s questions; an option's id is its index.
fn asked(question: &Value) -> Question {
    let text = |value: &Value, field: &str| {
        Some(str_field(value, field)).filter(|text| !text.is_empty()).map(str::to_owned)
    };
    let options = question["options"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, choice)| !str_field(choice, "label").is_empty())
        .map(|(at, choice)| QuestionOption {
            id: at.to_string(),
            label: str_field(choice, "label").to_owned(),
            description: text(choice, "description"),
            preview: text(choice, "preview"),
        })
        .collect();
    Question {
        header: text(question, "header"),
        question: str_field(question, "question").to_owned(),
        options,
        multi_select: question["multiSelect"].as_bool() == Some(true),
        // Claude Code always offers to write an answer of one's own.
        allow_text: true,
    }
}

pub struct Bridge {
    /// The session id already reported to the core.
    session: Option<String>,
    /// The model the session runs, as `init` last said.
    model: Option<String>,
    turn_open: bool,
    /// Turns we settled ourselves on interrupt whose `result` is still to come;
    /// everything the agent says until then belongs to a turn that is over.
    draining: u32,
    /// Kept to close tool items with the same shape.
    tools: HashMap<String, (String, Value)>,
    /// Open tool calls of sub-agents, each with the call that runs its sub-agent.
    sub_tools: HashMap<String, String>,
    /// Sub-agents running in the background: their call's id and their task id.
    background: HashMap<String, String>,
    /// What sub-agents handed back (`SubagentHandback`) before their calls returned, by call.
    handed_back: HashMap<String, String>,
    outputs: Outputs,
    tasks: Tasks,
    /// Changed since it was last handed out to be saved.
    tasks_changed: bool,
    waits: Waits,
    approvals: HashMap<String, Approval>,
    /// Tool calls the user refused: they settle as declined, not failed.
    denied: HashSet<String>,
    /// Nobody is asked; whatever would be asked is refused.
    read_only: bool,
    total: TokenUsage,
    /// The main agent's latest request of the running turn. Its input is what the
    /// context holds; the turn's `result` sums every request and says nothing of that.
    last_request: Option<TokenUsage>,
    /// Told by a `result` or by the context breakdown, whichever comes first: a
    /// resumed session's first turn may run long before its `result`.
    context_window: Option<u64>,
    /// So that the several messages Claude sends for one request report it once.
    reported_context: Option<u64>,
    interrupts: u32,
    mcp_queries: u32,
    /// Times in a row the agent said a server was still connecting.
    mcp_polls: u32,
    context_queries: u32,
    usage_queries: u32,
    /// The uuid of the main agent's latest message in the running turn: where a fork
    /// from the turn cuts the transcript (`--resume-session-at`).
    last_message: Option<String>,
    /// What qcc had to say along with a slash command, held for the next message
    /// that is not one (see [`Bridge::compose`]).
    held_notes: Vec<String>,
}

fn parent_key(parent: Option<&str>) -> Option<ItemKey> {
    parent.map(|parent| ItemKey::Provider(parent.to_owned()))
}

/// The task that goes on after the call returned.
fn background_task<'a>(name: &str, details: &'a Value) -> Option<&'a str> {
    let task = match name {
        "Bash" => str_field(details, "backgroundTaskId"),
        "Monitor" => str_field(details, "taskId"),
        _ => "",
    };
    (!task.is_empty()).then_some(task)
}

fn is_agent_tool(name: &str) -> bool {
    matches!(name, "Agent" | "Task")
}

fn stream(channel: &str, parent: Option<&str>) -> ItemKey {
    // A sub-agent streams under its own key so it never continues the main message.
    match parent {
        Some(parent) => ItemKey::Anonymous(format!("{channel}:{parent}")),
        None => ItemKey::Anonymous(channel.to_owned()),
    }
}

/// Both cache reads and cache writes count as cached input.
fn usage_of(usage: &Value) -> TokenUsage {
    let tokens = |name: &str| usage.get(name).and_then(Value::as_u64).unwrap_or(0);
    TokenUsage {
        input_tokens: tokens("input_tokens"),
        output_tokens: tokens("output_tokens"),
        cached_input_tokens: Some(
            tokens("cache_read_input_tokens") + tokens("cache_creation_input_tokens"),
        ),
    }
}

fn context_of(request: &TokenUsage) -> u64 {
    request.input_tokens + request.cached_input_tokens.unwrap_or(0)
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// A positive whole number of lines; agents send them as numbers or, at times, strings.
fn line_number(input: &Value, name: &str) -> Option<u32> {
    let value = input.get(name)?;
    let number = value.as_u64().or_else(|| value.as_str()?.trim().parse().ok())?;
    u32::try_from(number).ok().filter(|number| *number > 0)
}

/// `output` is absent while the call is running.
fn tool_shape(name: &str, input: &Value, output: Option<String>) -> ItemShape {
    match name {
        "Bash" => ItemShape::Command(CommandItem {
            command: str_field(input, "command").to_owned(),
            cwd: None,
            output,
            exit_code: None,
        }),
        "Read" => ItemShape::FileRead(FileReadItem {
            path: str_field(input, "file_path").to_owned(),
            start_line: line_number(input, "offset"),
            line_count: line_number(input, "limit"),
        }),
        "Write" | "Edit" | "MultiEdit" => ItemShape::FileChange(FileChangeItem {
            path: str_field(input, "file_path").to_owned(),
            diff: proposed_diff(name, input),
        }),
        "NotebookEdit" => ItemShape::FileChange(FileChangeItem {
            path: str_field(input, "notebook_path").to_owned(),
            diff: None,
        }),
        "Grep" | "Glob" => ItemShape::Search(str_field(input, "pattern").to_owned()),
        "WebSearch" => ItemShape::Search(str_field(input, "query").to_owned()),
        "TodoWrite" => ItemShape::Todos(todos(input)),
        _ => generic_tool(name, input, output),
    }
}

/// A sub-agent's call as it stood when it was cut short.
fn cut_short(name: &str, input: &Value) -> ItemShape {
    if name == "TodoWrite" || is_task_tool(name) {
        generic_tool(name, input, None)
    } else {
        tool_shape(name, input, None)
    }
}

fn generic_tool(name: &str, input: &Value, output: Option<String>) -> ItemShape {
    ItemShape::Tool(ToolItem {
        subagent: is_agent_tool(name).then(|| subagent(input, None)),
        name: name.to_owned(),
        input: input.to_string(),
        output,
        mcp_server: mcp_server(name).map(str::to_owned),
        skill: (name == "Skill")
            .then(|| str_field(input, "skill").to_owned())
            .filter(|skill| !skill.is_empty()),
    })
}

fn subagent(input: &Value, wait: Option<String>) -> Subagent {
    let text = |name: &str| Some(str_field(input, name).to_owned()).filter(|text| !text.is_empty());
    Subagent {
        duration_ms: None,
        tokens: None,
        tool_uses: None,
        description: str_field(input, "description").to_owned(),
        kind: text("subagent_type"),
        prompt: text("prompt"),
        wait,
    }
}

fn todos(input: &Value) -> Vec<Todo> {
    input["todos"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|todo| Todo {
            text: str_field(todo, "content").to_owned(),
            status: match str_field(todo, "status") {
                "completed" => TodoStatus::Completed,
                "in_progress" => TodoStatus::InProgress,
                _ => TodoStatus::Pending,
            },
            active_form: Some(str_field(todo, "activeForm").to_owned())
                .filter(|form| !form.is_empty()),
        })
        .collect()
}

/// Claude Code names MCP tools `mcp__<server>__<tool>`.
fn mcp_server(name: &str) -> Option<&str> {
    let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    (!server.is_empty() && !tool.is_empty()).then_some(server)
}

fn prefixed(prefix: char, text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines().map(move |line| format!("{prefix}{line}"))
}

/// What a file tool is about to do, from its input alone: all there is to show while
/// the call waits for approval.
fn proposed_diff(name: &str, input: &Value) -> Option<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut edit = |edit: &Value| {
        lines.extend(prefixed('-', str_field(edit, "old_string")));
        lines.extend(prefixed('+', str_field(edit, "new_string")));
    };
    match name {
        "Write" => lines.extend(prefixed('+', str_field(input, "content"))),
        "Edit" => edit(input),
        "MultiEdit" => input["edits"].as_array().into_iter().flatten().for_each(edit),
        _ => {}
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The patch Claude Code reports next to the tool result, with line numbers and context.
fn applied_diff(tool_use_result: &Value) -> Option<String> {
    hunks_diff(tool_use_result.get("structuredPatch")?)
}

/// Hunks in the form Claude Code reports them, as a unified diff without file headers.
fn hunks_diff(hunks: &Value) -> Option<String> {
    let mut lines = Vec::new();
    for hunk in hunks.as_array()? {
        let number = |name: &str| hunk.get(name).and_then(Value::as_u64).unwrap_or(0);
        lines.push(format!(
            "@@ -{},{} +{},{} @@",
            number("oldStart"),
            number("oldLines"),
            number("newStart"),
            number("newLines")
        ));
        lines.extend(hunk["lines"].as_array()?.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The files a Bash command changed, which Claude Code reports next to its result; the
/// command itself says nothing of them.
fn bash_edits(tool_use_result: &Value) -> Vec<FileChangeItem> {
    let files = tool_use_result["bashEditDiff"]["files"].as_array();
    files
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let path = file.get("filePath")?.as_str()?;
            Some(FileChangeItem { path: path.to_owned(), diff: hunks_diff(&file["hunks"]) })
        })
        .collect()
}

impl Bridge {
    /// `session` is the id being resumed, if any: it needs no announcement.
    pub fn new(session: Option<String>) -> Self {
        Self {
            session,
            model: None,
            turn_open: false,
            draining: 0,
            tools: HashMap::new(),
            sub_tools: HashMap::new(),
            background: HashMap::new(),
            handed_back: HashMap::new(),
            outputs: Outputs::default(),
            tasks: Tasks::default(),
            tasks_changed: false,
            waits: Waits::default(),
            approvals: HashMap::new(),
            denied: HashSet::new(),
            read_only: false,
            total: TokenUsage { input_tokens: 0, output_tokens: 0, cached_input_tokens: None },
            last_request: None,
            context_window: None,
            reported_context: None,
            interrupts: 0,
            mcp_queries: 0,
            mcp_polls: 0,
            context_queries: 0,
            usage_queries: 0,
            last_message: None,
            held_notes: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_tasks(mut self, tasks: Tasks) -> Self {
        self.tasks = tasks;
        self
    }

    /// The changed task list and its session; nothing until the agent has named it.
    pub fn tasks_to_save(&mut self) -> Option<(String, String)> {
        if !self.tasks_changed {
            return None;
        }
        let session = self.session.clone()?;
        self.tasks_changed = false;
        Some((session, self.tasks.to_json()))
    }

    fn running_shape(&self, name: &str, input: &Value, sub_agent: bool) -> ItemShape {
        if sub_agent && (name == "TodoWrite" || is_task_tool(name)) {
            return generic_tool(name, input, None);
        }
        if is_task_tool(name) {
            return match self.tasks.preview(name, input) {
                Some(todos) => ItemShape::Todos(todos),
                None => generic_tool(name, input, None),
            };
        }
        tool_shape(name, input, None)
    }

    /// A slash command goes as exactly the text the user wrote: Claude Code runs a
    /// command only from a plain-string message and takes the rest as its arguments,
    /// so qcc's notes and attachments (as notes) wait for the next message.
    pub fn compose<'a>(
        &mut self,
        text: &str,
        notes: &[String],
        attachments: &'a [Attachment],
    ) -> Message<'a> {
        if slash_command(text).is_some() {
            self.held_notes.extend(notes.iter().cloned());
            self.held_notes.extend(attachments_note(&attachments.iter().collect::<Vec<_>>()));
            return Message { text: text.to_owned(), images: Vec::new() };
        }
        let mut all = std::mem::take(&mut self.held_notes);
        all.extend(notes.iter().cloned());
        message(text, &all, attachments, true)
    }

    /// `dontAsk` mode refuses what is not allowed up front; should Claude ask anyway,
    /// the bridge refuses instead of the user.
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    pub fn prompt(&mut self, text: &str) -> Output {
        self.prompt_message(&Message { text: text.to_owned(), images: Vec::new() })
    }

    pub fn prompt_message(&mut self, message: &Message) -> Output {
        let mut output = self.steer_message(message);
        if !self.turn_open {
            self.turn_open = true;
            self.last_message = None;
            output.deltas.push(Delta::TurnOpen);
        }
        output
    }

    /// Claude Code runs `/compact` as a turn ending in a `result`, reporting a
    /// `compact_boundary`.
    pub fn compact(&mut self) -> Output {
        self.prompt("/compact")
    }

    #[cfg(test)]
    pub fn steer(&mut self, text: &str) -> Output {
        self.steer_message(&Message { text: text.to_owned(), images: Vec::new() })
    }

    /// On the wire the same as a prompt: the agent takes it into the running turn at
    /// its next step.
    pub fn steer_message(&mut self, message: &Message) -> Output {
        let message =
            json!({"type": "user", "message": {"role": "user", "content": content(message)}});
        Output { writes: vec![message.to_string()], ..Output::default() }
    }

    /// The turn is settled right here: whatever the agent still says about it, up to
    /// and including its `result`, is ignored.
    pub fn interrupt(&mut self) -> Output {
        let mut output = Output::default();
        if !self.turn_open {
            return output;
        }
        self.interrupts += 1;
        let request = json!({
            "type": "control_request",
            "request_id": format!("qcc-interrupt-{}", self.interrupts),
            "request": {"subtype": "interrupt"},
        });
        output.writes.push(request.to_string());
        // Pending prompts are denied explicitly, not left in silence; sorted for a
        // fixed order.
        let mut pending: Vec<&String> = self.approvals.keys().collect();
        pending.sort();
        for request_id in pending {
            output.writes.push(denial(request_id, "The turn was interrupted.").to_string());
        }
        self.draining += 1;
        self.settle(TurnStatus::Interrupted, None, &mut output.deltas);
        output
    }

    pub fn resolve(
        &mut self,
        request_id: &str,
        resolution: &InteractionResolution,
    ) -> Result<Output, String> {
        let approval = self
            .approvals
            .remove(request_id)
            .ok_or_else(|| format!("no permission request {request_id:?} is pending"))?;
        let answers = approval.asking.as_ref().map(|asking| asking.answers(resolution));
        let line = match (answers, resolution) {
            (Some(Some(answers)), _) => {
                let mut input = approval.input;
                if let Some(fields) = input.as_object_mut() {
                    fields.insert("answers".to_owned(), Value::Object(answers));
                }
                success(request_id, &json!({"behavior": "allow", "updatedInput": input}))
            }
            // A question left without an answer refuses the whole call.
            (Some(None), _) => {
                self.denied.insert(approval.tool_use_id);
                denial(request_id, "The user did not answer.")
            }
            (None, InteractionResolution::Selected(option)) if option == "allow" => {
                let response = json!({"behavior": "allow", "updatedInput": approval.input});
                success(request_id, &response)
            }
            (None, other) => {
                self.denied.insert(approval.tool_use_id);
                let message = match other {
                    InteractionResolution::Text(text) => text.as_str(),
                    _ => "The user declined this action.",
                };
                denial(request_id, message)
            }
        };
        Ok(Output { writes: vec![line.to_string()], ..Output::default() })
    }

    /// Works on whatever has a task, between turns and within one, which goes on.
    pub fn stop_task(&mut self, task: &str) -> Output {
        let request = json!({"type": "control_request", "request_id": format!("{STOP_TASK}{task}"),
            "request": {"subtype": "stop_task", "task_id": task}});
        Output { writes: vec![request.to_string()], ..Output::default() }
    }

    pub fn stopped(&mut self) -> Vec<Delta> {
        stdio::stopped(std::mem::take(&mut self.turn_open))
    }

    fn stream_event(&mut self, event: &Value, parent: Option<&str>, deltas: &mut Vec<Delta>) {
        // The closing count of a request, with all of its output.
        if str_field(event, "type") == "message_delta" {
            self.note_request(&event["usage"], parent, deltas);
            return;
        }
        if str_field(event, "type") != "content_block_delta" {
            return;
        }
        let delta = &event["delta"];
        let (channel, key, text) = match str_field(delta, "type") {
            "text_delta" => (TextChannel::AgentMessage, "assistant", str_field(delta, "text")),
            "thinking_delta" => (TextChannel::Reasoning, "thinking", str_field(delta, "thinking")),
            // Tool input fragments; the whole input arrives in the `assistant` message.
            _ => return,
        };
        // Thinking is often withheld: the deltas come, but empty.
        if !text.is_empty() {
            deltas.push(Delta::ItemTextDelta(TextDelta {
                parent: parent_key(parent),
                key: stream(key, parent),
                channel,
                text: text.to_owned(),
            }));
        }
    }

    fn assistant_block(&mut self, block: &Value, parent: Option<&str>, deltas: &mut Vec<Delta>) {
        let (channel, key, text) = match str_field(block, "type") {
            "text" => (TextChannel::AgentMessage, "assistant", str_field(block, "text")),
            "thinking" => (TextChannel::Reasoning, "thinking", str_field(block, "thinking")),
            "tool_use" if str_field(block, "name") == HANDBACK_TOOL && parent.is_some() => {
                self.hand_back(block, parent.unwrap_or_default(), deltas);
                return;
            }
            "tool_use" => {
                let id = str_field(block, "id").to_owned();
                let name = str_field(block, "name").to_owned();
                let input = block.get("input").cloned().unwrap_or(Value::Null);
                deltas.push(Delta::ItemOpen(ItemOpen {
                    parent: parent_key(parent),
                    key: ItemKey::Provider(id.clone()),
                    shape: self.running_shape(&name, &input, parent.is_some()),
                }));
                if let Some(parent) = parent {
                    self.sub_tools.insert(id.clone(), parent.to_owned());
                }
                self.tools.insert(id, (name, input));
                return;
            }
            _ => return,
        };
        if !text.is_empty() {
            // Settles the stream, or makes the item when nothing was streamed
            // (sub-agent messages are not).
            deltas.push(Delta::ItemTextClose(TextClose {
                parent: parent_key(parent),
                key: stream(key, parent),
                channel,
                text: Some(text.to_owned()),
            }));
        }
    }

    fn tool_result(&mut self, block: &Value, details: &Value, deltas: &mut Vec<Delta>) {
        let id = str_field(block, "tool_use_id");
        let Some((name, input)) = self.tools.remove(id) else {
            return;
        };
        let failed = block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
        let status = match (failed, self.denied.remove(id)) {
            (_, true) => ItemStatus::Declined,
            (true, false) => ItemStatus::Failed,
            (false, false) => ItemStatus::Completed,
        };
        let output = text_of(&block["content"]);
        let parent = self.sub_tools.remove(id);
        let sub_agent = parent.is_some();
        // A sub-agent's timers and jobs end with it; only the main agent's are waited on.
        if !sub_agent
            && status == ItemStatus::Completed
            && self.waits.on_tool(&name, &input, details)
        {
            deltas.push(Delta::Waits(self.waits.report()));
        }
        if let Some(task) = background_task(&name, details).filter(|_| !failed) {
            let path = str_field(details, "backgroundOutputPath");
            let call = Call { id: id.to_owned(), parent, name, input };
            deltas.push(self.outputs.left_running(task, call, path, output));
            return;
        }
        self.outputs.returned(id);
        let mut shape = if sub_agent && (name == "TodoWrite" || is_task_tool(&name)) {
            generic_tool(&name, &input, Some(output))
        } else if is_task_tool(&name) {
            let changed = (status == ItemStatus::Completed)
                .then(|| self.tasks.settle(&name, &input, details, &output))
                .flatten();
            match changed {
                Some(todos) => {
                    self.tasks_changed = true;
                    ItemShape::Todos(todos)
                }
                None => generic_tool(&name, &input, Some(output)),
            }
        } else if is_agent_tool(&name) {
            let background = self.background.get(id).cloned();
            let handed_back = self.handed_back.remove(id);
            // One in the background has not reported yet: its call's result only tells the
            // model how to wait for it.
            let (report, spent) = match background {
                Some(_) => (None, subagents::Spent::default()),
                None => (
                    subagents::report(details, handed_back, &output),
                    subagents::spent(details, &output),
                ),
            };
            let mut shape = generic_tool(&name, &input, report);
            if let ItemShape::Tool(tool) = &mut shape {
                tool.subagent = Some(Subagent {
                    tokens: spent.tokens,
                    tool_uses: spent.tool_uses,
                    duration_ms: spent.duration_ms,
                    ..subagent(&input, background)
                });
            }
            shape
        } else {
            tool_shape(&name, &input, Some(output))
        };
        if let (ItemShape::FileChange(change), Some(applied)) = (&mut shape, applied_diff(details))
        {
            change.diff = Some(applied);
        }
        let edits = if name == "Bash" { bash_edits(details) } else { Vec::new() };
        deltas.push(Delta::ItemClose(ItemClose {
            parent: parent.map(ItemKey::Provider),
            key: ItemKey::Provider(id.to_owned()),
            shape,
            status,
        }));
        // After the command's close: its item is what they hang from.
        for (index, change) in edits.into_iter().enumerate() {
            deltas.push(Delta::ItemClose(ItemClose {
                parent: Some(ItemKey::Provider(id.to_owned())),
                key: ItemKey::Provider(format!("{id}:edit:{index}")),
                shape: ItemShape::FileChange(change),
                status,
            }));
        }
    }

    fn control_request(&mut self, message: &Value, output: &mut Output) {
        let request_id = str_field(message, "request_id").to_owned();
        let request = &message["request"];
        if str_field(request, "subtype") != "can_use_tool" {
            // Never leave a request unanswered: the agent would wait forever.
            output.writes.push(request_error(&request_id).to_string());
            return;
        }
        let tool_use_id = str_field(request, "tool_use_id").to_owned();
        if self.read_only {
            if !tool_use_id.is_empty() {
                self.denied.insert(tool_use_id);
            }
            let message = "This session is read-only: nothing that changes files may run, and \
                           nobody can be asked. Read files and run only the read-only commands \
                           you were allowed.";
            output.writes.push(denial(&request_id, message).to_string());
            return;
        }
        let name = match str_field(request, "display_name") {
            "" => str_field(request, "tool_name"),
            name => name,
        };
        let input = request.get("input").cloned().unwrap_or(Value::Null);
        if str_field(request, "tool_name") == ASK_TOOL
            && let Some(asking) = Asking::of(&input)
        {
            output.deltas.push(asking.request(&request_id, &tool_use_id));
            let approval = Approval { tool_use_id, input, asking: Some(asking) };
            self.approvals.insert(request_id, approval);
            return;
        }
        let detail = ["command", "file_path", "url", "pattern"]
            .iter()
            .find_map(|field| input.get(*field).and_then(Value::as_str))
            .or_else(|| request.get("description").and_then(Value::as_str))
            .map(str::to_owned);
        output.deltas.push(Delta::InteractionRequest(InteractionAsk {
            request_id: request_id.clone(),
            item: (!tool_use_id.is_empty()).then(|| ItemKey::Provider(tool_use_id.clone())),
            request: InteractionRequest::Approval(ApprovalRequest {
                title: format!("Allow {name}?"),
                detail,
                options: vec![
                    option("allow", "Allow", OptionKind::Allow),
                    option("deny", "Deny", OptionKind::Deny),
                ],
            }),
        }));
        self.approvals.insert(request_id, Approval { tool_use_id, input, asking: None });
    }

    /// Answered before any turn, so the status is known without spending one.
    pub fn query_mcp(&mut self) -> Output {
        Output { writes: vec![self.mcp_status_request()], ..Output::default() }
    }

    fn mcp_status_request(&mut self) -> String {
        self.mcp_queries += 1;
        let request_id = format!("{MCP_QUERY}{}", self.mcp_queries);
        json!({"type": "control_request", "request_id": request_id,
               "request": {"subtype": "mcp_status"}})
        .to_string()
    }

    /// Replaces only qcc's servers (from `--mcp-config`, Claude Code's dynamic ones);
    /// the user's own stay. Claude Code takes this mid-turn as well.
    pub fn set_mcp_servers(&mut self, servers: &[McpServer]) -> Output {
        self.mcp_queries += 1;
        let request_id = format!("{MCP_SET}{}", self.mcp_queries);
        let set = json!({"type": "control_request", "request_id": request_id,
            "request": {"subtype": "mcp_set_servers", "servers": mcp_servers_json(servers)}});
        self.mcp_polls = 0;
        Output { writes: vec![set.to_string(), self.mcp_status_request()], ..Output::default() }
    }

    /// `summary` answers from local counts, without asking the model anything.
    pub fn query_context(&mut self) -> Output {
        Output { writes: vec![self.context_request()], ..Output::default() }
    }

    fn context_request(&mut self) -> String {
        self.context_queries += 1;
        let request_id = format!("{CONTEXT_QUERY}{}", self.context_queries);
        json!({"type": "control_request", "request_id": request_id,
               "request": {"subtype": "get_context_usage", "detail": "summary"}})
        .to_string()
    }

    pub fn query_limits(&mut self) -> Output {
        self.usage_queries += 1;
        let request = crate::limits::request(&format!("{USAGE_QUERY}{}", self.usage_queries));
        Output { writes: vec![request], ..Output::default() }
    }

    fn control_response(&mut self, response: &Value, output: &mut Output) {
        if str_field(response, "request_id").starts_with(USAGE_QUERY) {
            // An agent too old to tell answers with an error, which is ignored.
            if str_field(response, "subtype") == "success" {
                let limits = crate::limits::from_usage(&response["response"]);
                output.deltas.push(Delta::RateLimits(limits));
            }
            return;
        }
        if str_field(response, "request_id").starts_with(CONTEXT_QUERY) {
            if str_field(response, "subtype") == "success"
                && let Some(context) = context_usage(&response["response"])
            {
                if context.window.is_some() {
                    self.context_window = context.window;
                }
                output.deltas.push(Delta::ContextUsage(context));
            }
            return;
        }
        if let Some(task) = str_field(response, "request_id").strip_prefix(STOP_TASK) {
            // That it is stopped, the task's own messages say.
            if str_field(response, "subtype") != "success" {
                output.deltas.push(Delta::TaskStopFailed(TaskStopFailure {
                    id: task.to_owned(),
                    message: str_field(response, "error").to_owned(),
                }));
            }
            return;
        }
        if str_field(response, "request_id").starts_with(MCP_SET) {
            self.mcp_servers_set(response, output);
            return;
        }
        if !str_field(response, "request_id").starts_with(MCP_QUERY)
            || str_field(response, "subtype") != "success"
        {
            return;
        }
        let servers = response["response"]["mcpServers"].as_array().into_iter().flatten();
        let mut connecting = false;
        for server in servers {
            let state = match str_field(server, "status") {
                "pending" => McpState::Starting,
                "connected" => McpState::Ready,
                "failed" => McpState::Failed,
                "needs-auth" => McpState::NeedsAuth,
                "disabled" => McpState::Disabled,
                _ => continue,
            };
            connecting |= state == McpState::Starting;
            let error = server.get("error").and_then(Value::as_str).map(str::to_owned);
            output.deltas.push(Delta::McpStatus(McpStatus {
                name: str_field(server, "name").to_owned(),
                state,
                error,
            }));
        }
        // Servers connect in the background and nothing says when they are done.
        if connecting && self.mcp_polls < MCP_POLLS {
            self.mcp_polls += 1;
            output.wake_after_ms = Some(MCP_POLL_MS);
        }
    }

    /// Servers it could not connect are reported by the status query sent along.
    fn mcp_servers_set(&mut self, response: &Value, output: &mut Output) {
        if str_field(response, "subtype") != "success" {
            let reason = str_field(response, "error");
            output.deltas.push(Delta::ProviderWarning(format!(
                "Claude Code could not change the MCP servers of the session: {reason}"
            )));
            return;
        }
        let removed = response["response"]["removed"].as_array().into_iter().flatten();
        output.deltas.extend(
            removed.filter_map(Value::as_str).map(|name| Delta::McpRemoved(name.to_owned())),
        );
    }

    /// Reports how full the context is without waiting for the turn to end. A
    /// sub-agent's requests carry a context of their own and are skipped.
    fn note_request(&mut self, usage: &Value, parent: Option<&str>, deltas: &mut Vec<Delta>) {
        if parent.is_some() || !usage.is_object() {
            return;
        }
        let last = usage_of(usage);
        self.last_request = Some(last);
        let context_used = Some(context_of(&last));
        if context_used == self.reported_context {
            return;
        }
        self.reported_context = context_used;
        // The total stays as it was: what the turn spent is added once, by its result.
        deltas.push(Delta::Usage(UsageSnapshot {
            total: self.total,
            last,
            model_context_window: self.context_window,
            context_used,
        }));
    }

    fn result(&mut self, message: &Value, deltas: &mut Vec<Delta>) {
        // Claude reports per turn, summed over its requests; the session total is ours.
        let turn = usage_of(&message["usage"]);
        add_usage(&mut self.total, &turn);
        // A turn that failed before any request has only its own usage.
        let last = self.last_request.take().unwrap_or(turn);
        let model_context_window = message["modelUsage"]
            .as_object()
            .into_iter()
            .flat_map(|models| models.values())
            .filter_map(|model| model.get("contextWindow").and_then(Value::as_u64))
            .max();
        if model_context_window.is_some() {
            self.context_window = model_context_window;
        }
        let context_used = Some(context_of(&last));
        self.reported_context = context_used;
        deltas.push(Delta::Usage(UsageSnapshot {
            total: self.total,
            last,
            model_context_window: self.context_window,
            context_used,
        }));

        let failed = message.get("is_error").and_then(Value::as_bool).unwrap_or(false)
            || str_field(message, "subtype") != "success";
        if failed {
            let error = match str_field(message, "result") {
                "" => match message["errors"].as_array().filter(|errors| !errors.is_empty()) {
                    Some(errors) => {
                        errors.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; ")
                    }
                    None => str_field(message, "subtype").to_owned(),
                },
                text => text.to_owned(),
            };
            self.settle(TurnStatus::Failed, Some(error), deltas);
        } else {
            self.settle(TurnStatus::Completed, None, deltas);
        }
    }

    /// A sub-agent's report is no step of its own. The report of one in the background
    /// comes after its call returned, so it is its last word under the call; any other's
    /// is the call's result.
    fn hand_back(&mut self, block: &Value, call: &str, deltas: &mut Vec<Delta>) {
        let report = str_field(&block["input"], "message").to_owned();
        if self.background.contains_key(call) {
            deltas.push(Delta::ItemTextClose(TextClose {
                key: ItemKey::Provider(str_field(block, "id").to_owned()),
                channel: TextChannel::AgentMessage,
                text: Some(report).filter(|report| !report.is_empty()),
                parent: Some(ItemKey::Provider(call.to_owned())),
            }));
        } else {
            self.handed_back.insert(call.to_owned(), report);
        }
    }

    /// What the commands printed since the last look, and those whose end was waited for.
    pub fn follow(&mut self, source: &mut dyn OutputSource) -> Vec<Delta> {
        self.outputs.poll(source, &|call, exit_code, instead| {
            let mut shape = tool_shape(&call.name, &call.input, instead);
            if let ItemShape::Command(command) = &mut shape {
                command.exit_code = exit_code;
            }
            shape
        })
    }

    /// Whether a command has just ended, for a look at its output at once.
    pub fn command_ended(&self) -> bool {
        self.outputs.ended()
    }

    /// In how many milliseconds [`Bridge::follow`] is worth calling, if at all.
    pub fn follow_after(&self) -> Option<u64> {
        self.outputs.poll_after()
    }

    fn on_command_task(&mut self, message: &Value, deltas: &mut Vec<Delta>) {
        match str_field(message, "subtype") {
            "task_started" => {
                let id = str_field(message, "tool_use_id");
                let task = str_field(message, "task_id");
                let Some((name, input)) = self.tools.get(id) else { return };
                if task.is_empty() || message["is_backgrounded"] == true && is_agent_tool(name) {
                    return;
                }
                // Of one that starts in the background its result says so in a moment.
                if message["is_backgrounded"] != true {
                    deltas.push(Delta::ItemTask(ItemTask {
                        key: ItemKey::Provider(id.to_owned()),
                        id: task.to_owned(),
                        background: false,
                        // A sub-agent is stopped as a whole, not step by step.
                        can_stop: !self.sub_tools.contains_key(id),
                    }));
                }
                if !is_agent_tool(name) {
                    let call = Call {
                        id: id.to_owned(),
                        parent: self.sub_tools.get(id).cloned(),
                        name: name.clone(),
                        input: input.clone(),
                    };
                    self.outputs.started(task, call);
                }
            }
            "task_notification" => self.outputs.on_notification(message),
            "background_tasks_changed" => self.outputs.on_tasks(&message["tasks"]),
            "init" => self.outputs.on_init(message),
            _ => {}
        }
    }

    /// Keeps track of the sub-agents sent to the background, by their calls.
    fn on_task(&mut self, message: &Value, deltas: &mut Vec<Delta>) {
        let call = str_field(message, "tool_use_id");
        match str_field(message, "subtype") {
            "task_started" if message["is_backgrounded"] == true => {
                let is_agent = self.tools.get(call).is_some_and(|(name, _)| is_agent_tool(name));
                let task = str_field(message, "task_id");
                if is_agent && !task.is_empty() {
                    self.background.insert(call.to_owned(), task.to_owned());
                }
            }
            "task_notification" if self.background.remove(call).is_some() => {
                // Done: what it left running will not finish.
                let left: Vec<String> = self
                    .sub_tools
                    .iter()
                    .filter(|(_, parent)| *parent == call)
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in left {
                    self.sub_tools.remove(&id);
                    let Some((name, input)) = self.tools.remove(&id) else { continue };
                    deltas.push(Delta::ItemClose(ItemClose {
                        key: ItemKey::Provider(id),
                        shape: cut_short(&name, &input),
                        status: ItemStatus::Interrupted,
                        parent: Some(ItemKey::Provider(call.to_owned())),
                    }));
                }
            }
            _ => {}
        }
    }

    fn settle(&mut self, status: TurnStatus, error: Option<String>, deltas: &mut Vec<Delta>) {
        // The calls of sub-agents in the background go on past the turn.
        self.sub_tools.retain(|_, parent| self.background.contains_key(parent));
        self.handed_back.clear();
        self.outputs.turn_ended(|parent| self.background.contains_key(parent));
        let (tools, sub_tools) = (&mut self.tools, &self.sub_tools);
        tools.retain(|id, _| sub_tools.contains_key(id));
        self.approvals.clear();
        let point = self.last_message.take();
        if !self.turn_open {
            // A result nobody asked for: the assembler decides whether input was
            // waiting for it.
            deltas.push(Delta::TurnBoundary(TurnBoundary {
                status,
                error,
                claim_if_idle: true,
                point,
            }));
            return;
        }
        self.turn_open = false;
        deltas.push(boundary_at(status, error, point));
    }
}

fn success(request_id: &str, response: &Value) -> Value {
    json!({
        "type": "control_response",
        "response": {"subtype": "success", "request_id": request_id, "response": response},
    })
}

fn content(message: &Message) -> Value {
    if message.images.is_empty() {
        return Value::String(message.text.clone());
    }
    let mut blocks: Vec<Value> = message
        .images
        .iter()
        .filter_map(|image| {
            let data = image.data.as_deref()?;
            Some(json!({
                "type": "image",
                "source": {"type": "base64", "media_type": image.mime, "data": base64(data)},
            }))
        })
        .collect();
    blocks.push(json!({"type": "text", "text": message.text}));
    Value::Array(blocks)
}

fn denial(request_id: &str, message: &str) -> Value {
    success(request_id, &json!({"behavior": "deny", "message": message}))
}

fn request_error(request_id: &str) -> Value {
    json!({
        "type": "control_response",
        "response": {
            "subtype": "error",
            "request_id": request_id,
            "error": "qcc does not handle this request",
        },
    })
}

impl LineBridge for Bridge {
    fn on_line(&mut self, line: &str) -> Output {
        let mut output = Output::default();
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return output;
        };
        let kind = str_field(&message, "type");

        if kind == "system" {
            if str_field(&message, "subtype") == "compact_boundary" {
                let metadata = &message["compact_metadata"];
                output.deltas.push(Delta::ContextCompacted(Compaction {
                    automatic: str_field(metadata, "trigger") == "auto",
                    tokens_before: metadata["pre_tokens"].as_u64(),
                    tokens_after: metadata["post_tokens"].as_u64(),
                }));
            }
            if self.waits.on_system(&message, &self.tools) {
                output.deltas.push(Delta::Waits(self.waits.report()));
            }
            self.on_task(&message, &mut output.deltas);
            self.on_command_task(&message, &mut output.deltas);
            if str_field(&message, "subtype") == "init" {
                let id = str_field(&message, "session_id");
                if !id.is_empty() && self.session.as_deref() != Some(id) {
                    self.session = Some(id.to_owned());
                    output.deltas.push(Delta::SessionIdentity(id.to_owned()));
                }
                // The full name of what it runs, also when the thread named an alias or
                // nothing. `init` does not tell the effort.
                let model = str_field(&message, "model");
                if !model.is_empty() && self.model.as_deref() != Some(model) {
                    self.model = Some(model.to_owned());
                    let running = SessionModel { model: self.model.clone(), effort: None };
                    output.deltas.push(Delta::SessionModel(running));
                }
                // A turn we did not start: a steered message arrived after its turn
                // had ended, so the agent runs it as a turn of its own.
                if !self.turn_open && self.draining == 0 {
                    self.turn_open = true;
                    output.deltas.push(Delta::TurnOpen);
                }
            }
            return output;
        }
        // Answers to our own requests and limits come whatever the turn is doing.
        if kind == "control_response" {
            self.control_response(&message["response"], &mut output);
            return output;
        }
        // A wakeup or a scheduled job fired; the turn it starts opens with `init`.
        if kind == "command_lifecycle" {
            if self.waits.on_lifecycle(&message) {
                output.deltas.push(Delta::Waits(self.waits.report()));
            }
            return output;
        }
        if kind == "rate_limit_event" {
            if let Some(limits) = crate::limits::from_event(&message["rate_limit_info"]) {
                output.deltas.push(Delta::RateLimits(limits));
            }
            return output;
        }
        if self.draining > 0 {
            match kind {
                "result" => self.draining -= 1,
                // The turn is over for us, but the agent still waits for an answer.
                "control_request" => {
                    let request_id = str_field(&message, "request_id");
                    let refusal = match str_field(&message["request"], "subtype") {
                        "can_use_tool" => denial(request_id, "The turn was interrupted."),
                        _ => request_error(request_id),
                    };
                    output.writes.push(refusal.to_string());
                }
                _ => {}
            }
            return output;
        }

        let parent = message.get("parent_tool_use_id").and_then(Value::as_str);
        // Only a sub-agent in the background goes on after its turn is over.
        if parent.is_some_and(|parent| !self.turn_open && !self.background.contains_key(parent)) {
            return output;
        }
        match kind {
            "stream_event" => self.stream_event(&message["event"], parent, &mut output.deltas),
            "assistant" => {
                // A sub-agent's messages are a transcript of their own.
                if parent.is_none()
                    && let Some(uuid) = message.get("uuid").and_then(Value::as_str)
                {
                    self.last_message = Some(uuid.to_owned());
                }
                self.note_request(&message["message"]["usage"], parent, &mut output.deltas);
                for block in message["message"]["content"].as_array().into_iter().flatten() {
                    self.assistant_block(block, parent, &mut output.deltas);
                }
            }
            "user" => {
                for block in message["message"]["content"].as_array().into_iter().flatten() {
                    if str_field(block, "type") == "tool_result" {
                        self.tool_result(block, &message["tool_use_result"], &mut output.deltas);
                    }
                }
            }
            "control_request" => self.control_request(&message, &mut output),
            "result" => {
                self.result(&message, &mut output.deltas);
                // A turn may have started, lost or signed in to a server.
                self.mcp_polls = 0;
                output.writes.push(self.mcp_status_request());
                output.writes.push(self.context_request());
            }
            "keep_alive" => {}
            _ => output.deltas.push(Delta::Unhandled(message.to_string())),
        }
        output
    }

    fn exited(&mut self, code: Option<i32>, stderr: Option<&str>) -> Vec<Delta> {
        let turn_open = std::mem::take(&mut self.turn_open);
        stdio::exited("claude", turn_open, code != Some(0), code, stderr)
    }

    fn on_wake(&mut self) -> Output {
        self.query_mcp()
    }
}

fn context_usage(response: &Value) -> Option<ContextUsage> {
    let categories: Vec<ContextCategory> = response["categories"]
        .as_array()?
        .iter()
        .filter_map(|category| {
            let name = category["name"].as_str()?.to_owned();
            let id = match category["id"].as_str() {
                Some(id) => id.to_owned(),
                None => name.to_lowercase().replace(' ', "_"),
            };
            let kind = match category["kind"].as_str() {
                Some("free") => ContextKind::Free,
                Some("buffer") => ContextKind::Buffer,
                Some("deferred") => ContextKind::Deferred,
                Some(_) => ContextKind::Used,
                // Older agents do not say; their ids and flags do.
                None if id == "free_space" => ContextKind::Free,
                None if id.ends_with("_buffer") => ContextKind::Buffer,
                None if category["isDeferred"] == true => ContextKind::Deferred,
                None => ContextKind::Used,
            };
            Some(ContextCategory { id, name, tokens: category["tokens"].as_u64()?, kind })
        })
        .collect();
    let used = categories
        .iter()
        .filter(|category| category.kind == ContextKind::Used)
        .map(|category| category.tokens)
        .sum();
    let mut entries = Vec::new();
    let mut part = |category: &str, list: &Value, name: &dyn Fn(&Value) -> Option<String>| {
        let mut found: Vec<ContextEntry> = list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                Some(ContextEntry {
                    category: category.to_owned(),
                    name: name(entry)?,
                    tokens: entry["tokens"].as_u64()?,
                })
            })
            .filter(|entry| entry.tokens > 0)
            .collect();
        found.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));
        entries.extend(found.into_iter().take(CONTEXT_ENTRIES));
    };
    let field = |name: &'static str| move |entry: &Value| entry[name].as_str().map(str::to_owned);
    part("system_tools", &response["systemTools"], &field("name"));
    part("memory_files", &response["memoryFiles"], &field("path"));
    part("skills", &response["skills"]["skillFrontmatter"], &field("name"));
    part("custom_agents", &response["agents"], &field("agentType"));
    // Loaded MCP tools are in the window; the others wait, deferred, to be looked up.
    let (loaded, deferred): (Vec<Value>, Vec<Value>) = response["mcpTools"]
        .as_array()
        .into_iter()
        .flatten()
        .cloned()
        .partition(|tool| tool["isLoaded"] != false);
    let mcp_tool = |tool: &Value| {
        let name = tool["name"].as_str()?;
        let short = name.rsplit("__").next().unwrap_or(name);
        Some(match tool["serverName"].as_str() {
            Some(server) => format!("{server}: {short}"),
            None => name.to_owned(),
        })
    };
    part("mcp_tools", &Value::Array(loaded), &mcp_tool);
    part("mcp_tools_deferred", &Value::Array(deferred), &mcp_tool);
    let messages = &response["messageBreakdown"];
    let message_parts: Vec<Value> = [
        ("Tool calls", "toolCallTokens"),
        ("Tool results", "toolResultTokens"),
        ("Attachments", "attachmentTokens"),
        ("Agent messages", "assistantMessageTokens"),
        ("Your messages", "userMessageTokens"),
    ]
    .iter()
    .map(|(name, field)| json!({"name": name, "tokens": messages[*field]}))
    .collect();
    part("messages", &Value::Array(message_parts), &field("name"));
    Some(ContextUsage {
        used,
        window: response["maxTokens"].as_u64().filter(|window| *window > 0),
        estimated: false,
        categories,
        entries,
    })
}

pub fn mcp_config(servers: &[McpServer]) -> Option<String> {
    if servers.is_empty() {
        return None;
    }
    Some(json!({ "mcpServers": mcp_servers_json(servers) }).to_string())
}

fn mcp_servers_json(servers: &[McpServer]) -> Value {
    let servers: serde_json::Map<String, Value> = servers
        .iter()
        .map(|server| {
            let config = match &server.transport {
                McpTransport::Stdio(stdio) => json!({
                    "type": "stdio",
                    "command": stdio.command,
                    "args": stdio.args,
                    "env": pairs(&stdio.env),
                }),
                McpTransport::Http(http) => json!({
                    "type": "http",
                    "url": http.url,
                    "headers": pairs(&http.headers),
                }),
            };
            (server.name.clone(), config)
        })
        .collect();
    Value::Object(servers)
}

fn pairs(pairs: &[(String, String)]) -> serde_json::Map<String, Value> {
    pairs.iter().map(|(name, value)| (name.clone(), json!(value))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_keeps_the_lines_it_asked_for() {
        let read = |input: Value| match tool_shape("Read", &input, None) {
            ItemShape::FileRead(read) => (read.path, read.start_line, read.line_count),
            _ => panic!("expected a read"),
        };
        assert_eq!(read(json!({"file_path": "/w/a.rs"})), ("/w/a.rs".into(), None, None));
        assert_eq!(
            read(json!({"file_path": "/w/a.rs", "offset": 120, "limit": 40})),
            ("/w/a.rs".into(), Some(120), Some(40))
        );
        assert_eq!(
            read(json!({"file_path": "/w/a.rs", "offset": "7", "limit": 0})),
            ("/w/a.rs".into(), Some(7), None)
        );
    }

    fn result(extra: Value) -> String {
        let mut message = json!({
            "type": "result", "subtype": "success", "is_error": false,
            "usage": {"input_tokens": 2, "output_tokens": 3, "cache_read_input_tokens": 10,
                      "cache_creation_input_tokens": 5},
            "modelUsage": {"m": {"contextWindow": 1000}},
        });
        message.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        message.to_string()
    }

    fn kinds(deltas: &[Delta]) -> Vec<&'static str> {
        deltas
            .iter()
            .map(|delta| match delta {
                Delta::TurnOpen => "turn.open",
                Delta::TurnBoundary(b) => match b.status {
                    TurnStatus::Completed => "boundary.completed",
                    TurnStatus::Failed => "boundary.failed",
                    TurnStatus::Interrupted => "boundary.interrupted",
                },
                Delta::Usage(_) => "usage",
                Delta::SessionIdentity(_) => "identity",
                Delta::SessionEnded(_) => "ended",
                Delta::ProviderError(_) => "error",
                Delta::Unhandled(_) => "unhandled",
                _ => "other",
            })
            .collect()
    }

    #[test]
    fn compacting_is_a_turn_that_reports_the_boundary() {
        let mut bridge = Bridge::new(None);
        let asked = bridge.compact();
        assert!(asked.writes[0].contains("\"content\":\"/compact\""), "{:?}", asked.writes);
        assert_eq!(kinds(&asked.deltas), ["turn.open"]);
        let boundary = json!({"type": "system", "subtype": "compact_boundary",
            "compact_metadata": {"trigger": "manual", "pre_tokens": 900, "post_tokens": 100}});
        assert_eq!(
            bridge.on_line(&boundary.to_string()).deltas,
            [Delta::ContextCompacted(Compaction {
                automatic: false,
                tokens_before: Some(900),
                tokens_after: Some(100),
            })]
        );
        // The summary is replayed as a user message with text content: not a tool result.
        let replay = json!({"type": "user", "message": {"role": "user", "content": "Summary"}});
        assert!(bridge.on_line(&replay.to_string()).deltas.is_empty());
        assert_eq!(
            kinds(&bridge.on_line(&result(json!({}))).deltas),
            ["usage", "boundary.completed"]
        );

        bridge.prompt("go on");
        let auto = json!({"type": "system", "subtype": "compact_boundary",
            "compact_metadata": {"trigger": "auto"}});
        let Delta::ContextCompacted(compaction) = &bridge.on_line(&auto.to_string()).deltas[0]
        else {
            panic!("expected a compaction");
        };
        assert!(compaction.automatic);
    }

    #[test]
    fn a_turn_ends_at_the_main_agent_s_last_message() {
        let mut bridge = Bridge::new(None);
        bridge.prompt("one");
        let assistant = |uuid: &str, parent: Value| {
            json!({"type": "assistant", "uuid": uuid, "parent_tool_use_id": parent,
                   "message": {"content": []}})
            .to_string()
        };
        bridge.on_line(&assistant("a1", Value::Null));
        bridge.on_line(&assistant("a2", Value::Null));
        bridge.on_line(&assistant("sub", json!("toolu_1")));
        let point = |deltas: &[Delta]| {
            deltas.iter().find_map(|delta| match delta {
                Delta::TurnBoundary(boundary) => Some(boundary.point.clone()),
                _ => None,
            })
        };
        assert_eq!(point(&bridge.on_line(&result(json!({}))).deltas), Some(Some("a2".into())));
        bridge.prompt("two");
        assert_eq!(point(&bridge.on_line(&result(json!({}))).deltas), Some(None));
    }

    #[test]
    fn a_steered_message_joins_the_running_turn() {
        let mut bridge = Bridge::new(None);
        assert_eq!(kinds(&bridge.prompt("one").deltas), ["turn.open"]);
        let steered = bridge.steer("also this");
        assert!(steered.writes[0].contains("also this"));
        assert_eq!(kinds(&steered.deltas), Vec::<&str>::new());
        assert_eq!(
            kinds(&bridge.on_line(&result(json!({}))).deltas),
            ["usage", "boundary.completed"]
        );

        bridge.prompt("two");
        let Delta::Usage(usage) = &bridge.on_line(&result(json!({}))).deltas[0] else {
            panic!("expected usage");
        };
        assert_eq!((usage.total.input_tokens, usage.last.input_tokens), (4, 2));
        assert_eq!(usage.total.cached_input_tokens, Some(30));
        assert_eq!(usage.model_context_window, Some(1000));
    }

    #[test]
    fn the_context_is_the_last_request_not_the_whole_turn() {
        let mut bridge = Bridge::new(None);
        bridge.prompt("go");
        let request = |cached: u64, parent: Value| {
            json!({
                "type": "assistant", "parent_tool_use_id": parent,
                "message": {"content": [], "usage": {"input_tokens": 1, "output_tokens": 7,
                    "cache_read_input_tokens": cached, "cache_creation_input_tokens": 0}},
            })
            .to_string()
        };
        bridge.on_line(&request(100, Value::Null));
        bridge.on_line(&request(200, Value::Null));
        // A sub-agent's request has a context of its own.
        bridge.on_line(&request(9, json!("toolu_1")));
        let Delta::Usage(usage) = &bridge.on_line(&result(json!({}))).deltas[0] else {
            panic!("expected usage");
        };
        assert_eq!(usage.last.cached_input_tokens, Some(200));
        assert_eq!((usage.last.input_tokens, usage.last.output_tokens), (1, 7));
        assert_eq!(usage.total.cached_input_tokens, Some(15));

        // The next turn starts without a request of its own seen: the result stands in.
        bridge.prompt("again");
        let Delta::Usage(usage) = &bridge.on_line(&result(json!({}))).deltas[0] else {
            panic!("expected usage");
        };
        assert_eq!(usage.last.cached_input_tokens, Some(15));
    }

    #[test]
    fn the_context_is_reported_after_every_request_of_the_turn() {
        let mut bridge = Bridge::new(None);
        let nothing = TokenUsage { input_tokens: 0, output_tokens: 0, cached_input_tokens: None };
        let usage = |cached: u64| {
            json!({"input_tokens": 1, "output_tokens": 7,
                   "cache_read_input_tokens": cached, "cache_creation_input_tokens": 3})
        };
        let assistant = |cached: u64, parent: Value| {
            json!({"type": "assistant", "parent_tool_use_id": parent,
                   "message": {"content": [], "usage": usage(cached)}})
            .to_string()
        };
        let closing = |cached: u64| {
            json!({"type": "stream_event", "parent_tool_use_id": null,
                   "event": {"type": "message_delta", "usage": usage(cached)}})
            .to_string()
        };
        let snapshots = |bridge: &mut Bridge, line: &str| -> Vec<UsageSnapshot> {
            let deltas = bridge.on_line(line).deltas;
            deltas
                .into_iter()
                .filter_map(|delta| match delta {
                    Delta::Usage(usage) => Some(usage),
                    _ => None,
                })
                .collect()
        };

        bridge.prompt("go");
        let first = snapshots(&mut bridge, &assistant(100, Value::Null));
        assert_eq!(first.len(), 1, "{first:?}");
        assert_eq!(first[0].context_used, Some(104));
        assert_eq!(first[0].total, nothing, "nothing is spent before a result");
        assert_eq!(first[0].model_context_window, None, "no result has told it yet");
        assert!(snapshots(&mut bridge, &assistant(100, Value::Null)).is_empty());
        assert!(snapshots(&mut bridge, &closing(100)).is_empty());
        // A sub-agent's request has a context of its own.
        assert!(snapshots(&mut bridge, &assistant(9, json!("toolu_1"))).is_empty());
        let second = snapshots(&mut bridge, &closing(200));
        assert_eq!(second.len(), 1, "{second:?}");
        assert_eq!(second[0].context_used, Some(204));
        assert_eq!(second[0].total, nothing);

        let end = snapshots(&mut bridge, &result(json!({})));
        assert_eq!(end.len(), 1, "{end:?}");
        assert_eq!(end[0].context_used, Some(204));
        assert_eq!(end[0].total.input_tokens, 2);
        assert_eq!(end[0].total.cached_input_tokens, Some(15));
        assert_eq!(end[0].model_context_window, Some(1000));

        bridge.prompt("again");
        let next = snapshots(&mut bridge, &assistant(300, Value::Null));
        assert_eq!(next.len(), 1, "{next:?}");
        assert_eq!(next[0].total, end[0].total);
        assert_eq!(next[0].model_context_window, Some(1000));
        assert_eq!(next[0].context_used, Some(304));
    }

    #[test]
    fn a_resumed_session_knows_its_window_from_the_breakdown_before_any_result() {
        let mut bridge = Bridge::new(Some("s".to_owned()));
        let query = bridge.query_context();
        let request: Value = serde_json::from_str(&query.writes[0]).unwrap();
        let answer = json!({"type": "control_response", "response": {"subtype": "success",
            "request_id": request["request_id"], "response": {
            "categories": [{"id": "system_prompt", "name": "System prompt", "tokens": 3000,
                            "kind": "used"}],
            "maxTokens": 1_000_000}}});
        bridge.on_line(&answer.to_string());

        bridge.prompt("go on");
        let request = json!({"type": "assistant", "parent_tool_use_id": null,
            "message": {"content": [], "usage": {"input_tokens": 2, "output_tokens": 1,
                "cache_read_input_tokens": 305_000, "cache_creation_input_tokens": 0}}});
        let [Delta::Usage(usage)] = &bridge.on_line(&request.to_string()).deltas[..] else {
            panic!("expected usage");
        };
        assert_eq!(usage.model_context_window, Some(1_000_000));

        let mut silent: Value = serde_json::from_str(&result(json!({}))).unwrap();
        silent.as_object_mut().unwrap().remove("modelUsage");
        let Delta::Usage(usage) = &bridge.on_line(&silent.to_string()).deltas[0] else {
            panic!("expected usage");
        };
        assert_eq!(usage.model_context_window, Some(1_000_000), "a result that does not say");
    }

    #[test]
    fn a_steer_that_missed_its_turn_becomes_a_turn_of_its_own() {
        let init = r#"{"type":"system","subtype":"init","session_id":"abc"}"#;
        let mut bridge = Bridge::new(Some("abc".into()));
        bridge.prompt("one");
        assert_eq!(bridge.on_line(init), Output::default(), "the turn we opened");
        bridge.steer("too late");
        bridge.on_line(&result(json!({})));

        // The agent starts over with the late message: its `init` opens the turn.
        assert_eq!(kinds(&bridge.on_line(init).deltas), ["turn.open"]);
        assert_eq!(
            kinds(&bridge.on_line(&result(json!({}))).deltas),
            ["usage", "boundary.completed"]
        );
    }

    #[test]
    fn file_changes_carry_a_diff() {
        let write = json!({"file_path": "a.txt", "content": "one\ntwo"});
        let edit = json!({"file_path": "a.txt", "old_string": "two", "new_string": "2\n3"});
        let multi = json!({"file_path": "a.txt", "edits": [
            {"old_string": "a", "new_string": "b"}, {"old_string": "c", "new_string": "d"}]});
        assert_eq!(proposed_diff("Write", &write).as_deref(), Some("+one\n+two"));
        assert_eq!(proposed_diff("Edit", &edit).as_deref(), Some("-two\n+2\n+3"));
        assert_eq!(proposed_diff("MultiEdit", &multi).as_deref(), Some("-a\n+b\n-c\n+d"));
        assert_eq!(proposed_diff("Read", &write), None);

        let details = json!({"structuredPatch": [
            {"oldStart": 1, "oldLines": 2, "newStart": 1, "newLines": 3, "lines": [" one", "-two", "+2", "+3"]}]});
        assert_eq!(applied_diff(&details).as_deref(), Some("@@ -1,2 +1,3 @@\n one\n-two\n+2\n+3"));
        // A new file has no hunks; the proposed diff stands.
        assert_eq!(applied_diff(&json!({"structuredPatch": []})), None);
        assert_eq!(applied_diff(&json!("Error: declined")), None);
    }

    #[test]
    fn a_bash_command_shows_the_files_it_changed_under_it() {
        let mut bridge = Bridge::new(Some("s".into()));
        bridge.prompt_message(&qcc_plugin_sdk::message("go", &[], &[], true));
        let call = json!({"type": "assistant", "parent_tool_use_id": null, "message": {"content": [
            {"type": "tool_use", "id": "b1", "name": "Bash", "input": {"command": "sed -i s/a/b/ x y"}}]}});
        bridge.on_line(&call.to_string());
        let details = json!({
            "stdout": " 2 files changed", "stderr": "", "interrupted": false,
            "bashEditDiff": {"files": [
                {"filePath": "/w/GeoClient.java", "hunks": [
                    {"oldStart": 1, "oldLines": 3, "newStart": 1, "newLines": 2,
                     "lines": [" package p;", "-import a.Error;", " import b.Location;"]}]},
                {"filePath": "/w/Impl.java", "hunks": [
                    {"oldStart": 6, "oldLines": 2, "newStart": 6, "newLines": 2,
                     "lines": [" import c;", "-import d;", "+import e;"]},
                    {"oldStart": 38, "oldLines": 1, "newStart": 38, "newLines": 1,
                     "lines": ["-    old();", "+    new();"]}]}]}});
        let result = json!({"type": "user", "parent_tool_use_id": null, "tool_use_result": details,
            "message": {"content": [{"type": "tool_result", "tool_use_id": "b1", "content": "ok"}]}});
        let output = bridge.on_line(&result.to_string());
        let [Delta::ItemClose(command), Delta::ItemClose(first), Delta::ItemClose(second)] =
            &output.deltas[..]
        else {
            panic!("expected the command and two files: {:?}", output.deltas);
        };
        assert_eq!(command.key, ItemKey::Provider("b1".into()));
        assert!(matches!(command.shape, ItemShape::Command(_)));
        for (close, path, diff) in [
            (
                first,
                "/w/GeoClient.java",
                "@@ -1,3 +1,2 @@\n package p;\n-import a.Error;\n import b.Location;",
            ),
            (
                second,
                "/w/Impl.java",
                "@@ -6,2 +6,2 @@\n import c;\n-import d;\n+import e;\n@@ -38,1 +38,1 @@\n-    old();\n+    new();",
            ),
        ] {
            assert_eq!(close.parent, Some(ItemKey::Provider("b1".into())));
            assert_eq!(close.status, ItemStatus::Completed);
            assert_eq!(
                close.shape,
                ItemShape::FileChange(FileChangeItem {
                    path: path.into(),
                    diff: Some(diff.into())
                })
            );
        }
        assert_ne!(first.key, second.key);
    }

    #[test]
    fn a_bash_command_without_a_reported_diff_has_no_files_under_it() {
        let mut bridge = Bridge::new(Some("s".into()));
        bridge.prompt_message(&qcc_plugin_sdk::message("go", &[], &[], true));
        let call = json!({"type": "assistant", "parent_tool_use_id": null, "message": {"content": [
            {"type": "tool_use", "id": "b1", "name": "Bash", "input": {"command": "ls"}}]}});
        bridge.on_line(&call.to_string());
        let result = json!({"type": "user", "parent_tool_use_id": null,
            "tool_use_result": {"stdout": "a", "stderr": ""},
            "message": {"content": [{"type": "tool_result", "tool_use_id": "b1", "content": "a"}]}});
        let output = bridge.on_line(&result.to_string());
        assert!(matches!(&output.deltas[..], [Delta::ItemClose(_)]));
    }

    #[test]
    fn an_interrupted_turn_is_settled_at_once_and_its_tail_is_ignored() {
        let mut bridge = Bridge::new(None);
        bridge.prompt("count");
        let interrupt = bridge.interrupt();
        assert!(interrupt.writes[0].contains("\"subtype\":\"interrupt\""));
        assert_eq!(kinds(&interrupt.deltas), ["boundary.interrupted"]);
        assert_eq!(bridge.interrupt(), Output::default(), "nothing is running any more");

        assert_eq!(kinds(&bridge.prompt("again").deltas), ["turn.open"]);
        let stale =
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"1 2 3"}]}}"#;
        assert_eq!(bridge.on_line(stale), Output::default());
        let aborted = result(json!({"subtype": "error_during_execution", "is_error": true}));
        assert_eq!(bridge.on_line(&aborted), Output::default());
        assert_eq!(
            kinds(&bridge.on_line(&result(json!({}))).deltas),
            ["usage", "boundary.completed"]
        );
    }

    #[test]
    fn an_interrupt_answers_every_request_of_the_turn() {
        let ask = |id: &str| {
            json!({"type": "control_request", "request_id": id,
                   "request": {"subtype": "can_use_tool", "tool_name": "Bash",
                               "tool_use_id": format!("tu-{id}"), "input": {"command": "ls"}}})
            .to_string()
        };
        let mut bridge = Bridge::new(None);
        bridge.prompt("go");
        bridge.on_line(&ask("r1"));
        let interrupt = bridge.interrupt();
        assert_eq!(interrupt.writes.len(), 2, "{:?}", interrupt.writes);
        assert!(interrupt.writes[1].contains("\"request_id\":\"r1\""));
        assert!(interrupt.writes[1].contains("\"behavior\":\"deny\""));

        // A prompt that raced the interrupt is refused too, and shown to nobody.
        let late = bridge.on_line(&ask("r2"));
        assert_eq!(late.deltas, []);
        assert!(late.writes[0].contains("\"request_id\":\"r2\""), "{late:?}");
        assert!(late.writes[0].contains("\"behavior\":\"deny\""));
    }

    #[test]
    fn a_read_only_session_refuses_what_would_be_asked_and_asks_nobody() {
        let ask = json!({"type": "control_request", "request_id": "r1",
                         "request": {"subtype": "can_use_tool", "tool_name": "Write",
                                     "tool_use_id": "tu-1", "input": {"file_path": "/w/a"}}})
        .to_string();
        let mut bridge = Bridge::new(None).read_only();
        bridge.prompt("go");
        let output = bridge.on_line(&ask);
        assert!(output.deltas.is_empty(), "nobody is asked: {:?}", output.deltas);
        assert!(output.writes[0].contains("\"behavior\":\"deny\""), "{output:?}");
        assert!(output.writes[0].contains("read-only"), "{output:?}");
    }

    #[test]
    fn ask_user_question_is_asked_at_once_and_answered_in_the_input() {
        let input = json!({"questions": [
            {"question": "Which language?", "header": "Lang", "multiSelect": false,
             "options": [{"label": "English", "description": "e"},
                         {"label": "Russian", "description": "r", "preview": "Привет"}]},
            {"question": "Which parts?", "header": "Parts", "multiSelect": true,
             "options": [{"label": "A", "description": "a"}, {"label": "B", "description": "b"},
                         {"label": "C", "description": "c"}]},
            {"question": "Anything else?", "options": [{"label": "No"}]},
        ]});
        let ask = json!({"type": "control_request", "request_id": "r1",
                         "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion",
                                     "tool_use_id": "tu-1", "input": input}})
        .to_string();
        let mut bridge = Bridge::new(None);
        bridge.prompt("go");

        let output = bridge.on_line(&ask);
        let [Delta::InteractionRequest(asked)] = output.deltas.as_slice() else {
            panic!("expected one interaction, got {:?}", output.deltas);
        };
        assert_eq!(asked.request_id, "r1");
        assert_eq!(asked.item, Some(ItemKey::Provider("tu-1".into())));
        let InteractionRequest::Questions(questions) = &asked.request else {
            panic!("expected questions, got {:?}", asked.request);
        };
        assert_eq!(questions.len(), 3);
        assert_eq!(questions[0].header.as_deref(), Some("Lang"));
        assert_eq!(questions[0].question, "Which language?");
        assert_eq!(
            questions[0].options[1],
            QuestionOption {
                id: "1".into(),
                label: "Russian".into(),
                description: Some("r".into()),
                preview: Some("Привет".into()),
            }
        );
        assert!(!questions[0].multi_select && questions[1].multi_select);
        assert!(questions.iter().all(|question| question.allow_text));
        assert_eq!(questions[2].header, None);
        assert_eq!(questions[2].options[0].description, None);

        let answer = |selected: &[&str], text: Option<&str>| QuestionAnswer {
            selected: selected.iter().map(|id| (*id).to_owned()).collect(),
            text: text.map(str::to_owned),
        };
        let answers = InteractionResolution::Answers(vec![
            answer(&["1"], None),
            answer(&["0", "2"], Some(" and D ")),
            answer(&[], Some("Tests, please")),
        ]);
        let reply = bridge.resolve("r1", &answers).unwrap();
        assert_eq!(reply.deltas, []);
        let reply: Value = serde_json::from_str(&reply.writes[0]).unwrap();
        let response = &reply["response"]["response"];
        assert_eq!(reply["response"]["request_id"], "r1");
        assert_eq!(response["behavior"], "allow");
        assert_eq!(
            response["updatedInput"]["answers"],
            json!({"Which language?": "Russian", "Which parts?": "A, C, and D",
                   "Anything else?": "Tests, please"})
        );
        assert_eq!(response["updatedInput"]["questions"], input["questions"]);
        assert!(bridge.resolve("r1", &answers).is_err(), "answered once");
    }

    #[test]
    fn an_unanswered_question_refuses_the_call_and_an_interrupt_refuses_it_too() {
        let ask = |id: &str| {
            json!({"type": "control_request", "request_id": id,
                   "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion",
                               "tool_use_id": format!("tu-{id}"),
                               "input": {"questions": [{"question": "Go?", "options": []},
                                                       {"question": "Now?", "options": []}]}}})
            .to_string()
        };
        let mut bridge = Bridge::new(None);
        bridge.prompt("go");
        bridge.on_line(&ask("r1"));
        let refused = bridge.resolve("r1", &InteractionResolution::Cancelled).unwrap();
        assert!(refused.writes[0].contains("\"behavior\":\"deny\""), "{refused:?}");
        assert!(bridge.resolve("r1", &InteractionResolution::Text("y".into())).is_err());

        bridge.on_line(&ask("r2"));
        let half = InteractionResolution::Answers(vec![
            QuestionAnswer { selected: Vec::new(), text: Some("yes".into()) },
            QuestionAnswer { selected: Vec::new(), text: Some("  ".into()) },
        ]);
        let refused = bridge.resolve("r2", &half).unwrap();
        assert!(refused.writes[0].contains("\"behavior\":\"deny\""), "{refused:?}");

        bridge.on_line(&ask("r3"));
        let interrupt = bridge.interrupt();
        assert!(interrupt.writes[1].contains("\"request_id\":\"r3\""), "{interrupt:?}");
        assert!(interrupt.writes[1].contains("\"behavior\":\"deny\""));
    }

    #[test]
    fn failures_carry_the_agents_own_words() {
        let mut bridge = Bridge::new(None);
        bridge.prompt("x");
        let failed =
            result(json!({"subtype": "error_max_turns", "is_error": true, "errors": ["a", "b"]}));
        let Delta::TurnBoundary(turn) = &bridge.on_line(&failed).deltas[1] else {
            panic!("expected a boundary");
        };
        assert_eq!((turn.status, turn.error.as_deref()), (TurnStatus::Failed, Some("a; b")));

        bridge.prompt("y");
        let api_error = result(json!({"is_error": true, "result": "API Error: 529"}));
        let Delta::TurnBoundary(turn) = &bridge.on_line(&api_error).deltas[1] else {
            panic!("expected a boundary");
        };
        assert_eq!(turn.error.as_deref(), Some("API Error: 529"));
    }

    #[test]
    fn session_identity_is_announced_once() {
        let init = r#"{"type":"system","subtype":"init","session_id":"abc"}"#;
        let mut fresh = Bridge::new(None);
        fresh.prompt("hello");
        assert_eq!(fresh.on_line(init).deltas, [Delta::SessionIdentity("abc".into())]);
        // Claude repeats `init` at the start of every turn.
        assert_eq!(fresh.on_line(init), Output::default());
        let mut resumed = Bridge::new(Some("abc".into()));
        resumed.prompt("hello");
        assert_eq!(resumed.on_line(init), Output::default());
    }

    #[test]
    fn process_exit_settles_the_turn_with_the_reason() {
        let mut bridge = Bridge::new(None);
        bridge.prompt("x");
        let deltas = bridge.exited(Some(1), Some("No conversation found"));
        assert_eq!(kinds(&deltas), ["boundary.failed", "ended"]);
        assert_eq!(
            deltas[1],
            Delta::SessionEnded(Some("claude exited with code 1: No conversation found".into()))
        );
        assert_eq!(kinds(&Bridge::new(None).exited(Some(0), None)), ["ended"]);
        assert_eq!(kinds(&Bridge::new(None).exited(None, None)), ["error", "ended"]);
    }

    #[test]
    fn unknown_requests_are_refused_and_unknown_messages_kept() {
        let mut bridge = Bridge::new(None);
        bridge.prompt("x");
        let request =
            r#"{"type":"control_request","request_id":"r1","request":{"subtype":"mcp_message"}}"#;
        let output = bridge.on_line(request);
        assert!(output.writes[0].contains("\"subtype\":\"error\""));
        assert!(output.writes[0].contains("\"request_id\":\"r1\""));
        assert_eq!(kinds(&bridge.on_line(r#"{"type":"brand_new"}"#).deltas), ["unhandled"]);
        assert_eq!(bridge.on_line("not json at all"), Output::default());
        assert!(bridge.resolve("nope", &InteractionResolution::Cancelled).is_err());
    }

    #[test]
    fn mcp_servers_become_one_mcp_config() {
        assert_eq!(mcp_config(&[]), None);
        let servers = [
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
        ];
        let config: Value = serde_json::from_str(&mcp_config(&servers).unwrap()).unwrap();
        assert_eq!(
            config,
            json!({"mcpServers": {
                "docs": {"type": "stdio", "command": "npx", "args": ["docs-mcp"],
                         "env": {"TOKEN": "t"}},
                "web": {"type": "http", "url": "https://example.com/mcp",
                        "headers": {"Authorization": "Bearer x"}},
            }})
        );
    }

    #[test]
    fn mcp_status_is_asked_for_until_the_servers_settle() {
        let mut bridge = Bridge::new(None);
        let query = bridge.query_mcp();
        let request: Value = serde_json::from_str(&query.writes[0]).unwrap();
        assert_eq!(request["request"]["subtype"], "mcp_status");
        let id = request["request_id"].as_str().unwrap().to_owned();

        let answer = |id: &str, servers: Value| {
            json!({"type": "control_response", "response": {"subtype": "success",
                   "request_id": id, "response": {"mcpServers": servers}}})
            .to_string()
        };
        let pending = bridge.on_line(&answer(
            &id,
            json!([{"name": "docs", "status": "pending"},
                   {"name": "off", "status": "disabled"},
                   {"name": "web", "status": "failed", "error": "ENOENT"},
                   {"name": "odd", "status": "brand-new"}]),
        ));
        assert_eq!(
            pending.deltas,
            [
                Delta::McpStatus(McpStatus {
                    name: "docs".into(),
                    state: McpState::Starting,
                    error: None,
                }),
                Delta::McpStatus(McpStatus {
                    name: "off".into(),
                    state: McpState::Disabled,
                    error: None,
                }),
                Delta::McpStatus(McpStatus {
                    name: "web".into(),
                    state: McpState::Failed,
                    error: Some("ENOENT".into()),
                }),
            ]
        );
        assert_eq!(pending.wake_after_ms, Some(MCP_POLL_MS));
        assert_eq!(LineBridge::on_wake(&mut bridge).writes.len(), 1);

        let ready = bridge.on_line(&answer(&id, json!([{"name": "docs", "status": "connected"}])));
        assert_eq!(ready.wake_after_ms, None);
        assert_eq!(
            bridge.on_line(&answer("r9", json!([{"name": "x", "status": "connected"}]))),
            Output::default()
        );
        let refused = r#"{"type":"control_response","response":{"subtype":"error","request_id":"qcc-mcp-3","error":"unknown"}}"#;
        assert_eq!(bridge.on_line(refused), Output::default());

        bridge.prompt("x");
        let done = bridge.on_line(&result(json!({})));
        assert!(done.writes.iter().any(|line| line.contains("mcp_status")));
    }

    #[test]
    fn mcp_servers_are_replaced_in_the_running_session() {
        let mut bridge = Bridge::new(None);
        let docs = McpServer {
            name: "docs".into(),
            transport: McpTransport::Stdio(McpStdio {
                command: "npx".into(),
                args: vec!["docs-mcp".into()],
                env: Vec::new(),
            }),
        };
        let set = bridge.set_mcp_servers(&[docs]);
        let requests: Vec<Value> =
            set.writes.iter().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(
            requests[0]["request"],
            json!({"subtype": "mcp_set_servers", "servers": {
                "docs": {"type": "stdio", "command": "npx", "args": ["docs-mcp"], "env": {}}}})
        );
        assert_eq!(requests[1]["request"]["subtype"], "mcp_status");

        let id = requests[0]["request_id"].as_str().unwrap();
        let done = json!({"type": "control_response", "response": {"subtype": "success",
            "request_id": id, "response": {"added": ["docs"], "removed": ["web"], "errors": {}}}});
        assert_eq!(bridge.on_line(&done.to_string()).deltas, [Delta::McpRemoved("web".into())]);

        let again = bridge.set_mcp_servers(&[]);
        let request: Value = serde_json::from_str(&again.writes[0]).unwrap();
        assert_eq!(request["request"]["servers"], json!({}));
        let refused = json!({"type": "control_response", "response": {"subtype": "error",
            "request_id": request["request_id"], "error": "unknown subtype"}});
        let warned = bridge.on_line(&refused.to_string());
        assert!(
            matches!(&warned.deltas[..], [Delta::ProviderWarning(w)] if w.contains("unknown subtype")),
            "{warned:?}"
        );
    }

    #[test]
    fn the_context_is_asked_after_every_turn_and_read_part_by_part() {
        let mut bridge = Bridge::new(None);
        bridge.prompt("hi");
        let done = bridge.on_line(&result(json!({})));
        let request = done
            .writes
            .iter()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|request| request["request"]["subtype"] == "get_context_usage")
            .expect("a context request");
        assert_eq!(request["request"]["detail"], "summary");

        // Trimmed from what Claude Code 2.1.325 answered.
        let answer = json!({"type": "control_response", "response": {"subtype": "success",
            "request_id": request["request_id"], "response": {
            "categories": [
                {"id": "system_prompt", "name": "System prompt", "tokens": 3506, "kind": "used"},
                {"id": "system_tools_deferred", "name": "System tools (deferred)",
                 "tokens": 15338, "isDeferred": true, "kind": "deferred"},
                {"id": "skills", "name": "Skills", "tokens": 5826, "kind": "used"},
                {"name": "Messages", "tokens": 120},
                {"id": "autocompact_buffer", "name": "Autocompact buffer", "tokens": 33000,
                 "kind": "buffer"},
                {"id": "free_space", "name": "Free space", "tokens": 942548, "kind": "free"}],
            "totalTokens": 9452, "maxTokens": 1000000,
            "memoryFiles": [{"path": "/w/CLAUDE.md", "type": "Project", "tokens": 40}],
            "mcpTools": [
                {"name": "mcp__docs__search", "serverName": "docs", "tokens": 90, "isLoaded": true},
                {"name": "mcp__docs__fetch", "serverName": "docs", "tokens": 70, "isLoaded": false}],
            "skills": {"totalSkills": 2, "includedSkills": 2, "tokens": 5826, "skillFrontmatter": [
                {"name": "tdd", "source": "userSettings", "tokens": 23},
                {"name": "docs", "source": "userSettings", "tokens": 33}]},
            "messageBreakdown": {"toolCallTokens": 0, "toolResultTokens": 80,
                "attachmentTokens": 0, "assistantMessageTokens": 30, "userMessageTokens": 10}
        }}});
        let [Delta::ContextUsage(context)] = &bridge.on_line(&answer.to_string()).deltas[..] else {
            panic!("expected a context breakdown");
        };
        assert_eq!((context.used, context.window, context.estimated), (9452, Some(1000000), false));
        let kinds: Vec<_> = context.categories.iter().map(|c| (c.id.as_str(), c.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("system_prompt", ContextKind::Used),
                ("system_tools_deferred", ContextKind::Deferred),
                ("skills", ContextKind::Used),
                ("messages", ContextKind::Used),
                ("autocompact_buffer", ContextKind::Buffer),
                ("free_space", ContextKind::Free),
            ]
        );
        let entries: Vec<_> = context
            .entries
            .iter()
            .map(|e| (e.category.as_str(), e.name.as_str(), e.tokens))
            .collect();
        assert_eq!(
            entries,
            [
                ("memory_files", "/w/CLAUDE.md", 40),
                ("skills", "docs", 33),
                ("skills", "tdd", 23),
                ("mcp_tools", "docs: search", 90),
                ("mcp_tools_deferred", "docs: fetch", 70),
                ("messages", "Tool results", 80),
                ("messages", "Agent messages", 30),
                ("messages", "Your messages", 10),
            ]
        );

        let refused = json!({"type": "control_response", "response": {"subtype": "error",
            "request_id": "qcc-context-9", "error": "unknown subtype"}});
        assert!(bridge.on_line(&refused.to_string()).deltas.is_empty());
    }

    #[test]
    fn tools_of_mcp_servers_and_skills_are_said_apart() {
        let tool = |name: &str, input: Value| match tool_shape(name, &input, None) {
            ItemShape::Tool(tool) => (tool.mcp_server, tool.skill),
            other => panic!("not a tool: {other:?}"),
        };
        assert_eq!(tool("mcp__docs__search", json!({})), (Some("docs".into()), None));
        assert_eq!(tool("Skill", json!({"skill": "tdd"})), (None, Some("tdd".into())));
        assert_eq!(tool("mcp__broken", json!({})), (None, None));
    }

    #[test]
    fn todo_write_sets_the_task_list() {
        let mut bridge = Bridge::new(None);
        bridge.prompt_message(&qcc_plugin_sdk::message("go", &[], &[], true));
        let input = json!({"todos": [
            {"content": "Read the code", "status": "completed", "activeForm": "Reading"},
            {"content": "Write the test", "status": "in_progress", "activeForm": "Writing"},
            {"content": "Fix it", "status": "pending", "activeForm": "Fixing"}]});
        let call = json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "id": "toolu_1", "name": "TodoWrite", "input": input}]}});
        let expected = vec![
            Todo {
                text: "Read the code".into(),
                status: TodoStatus::Completed,
                active_form: Some("Reading".into()),
            },
            Todo {
                text: "Write the test".into(),
                status: TodoStatus::InProgress,
                active_form: Some("Writing".into()),
            },
            Todo {
                text: "Fix it".into(),
                status: TodoStatus::Pending,
                active_form: Some("Fixing".into()),
            },
        ];
        let [Delta::ItemOpen(open)] = &bridge.on_line(&call.to_string()).deltas[..] else {
            panic!("expected the call to open");
        };
        assert_eq!(open.shape, ItemShape::Todos(expected.clone()));
        let result = json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "toolu_1",
             "content": "Todos have been modified successfully."}]}});
        let [Delta::ItemClose(close)] = &bridge.on_line(&result.to_string()).deltas[..] else {
            panic!("expected the call to close");
        };
        assert_eq!(
            (&close.shape, close.status),
            (&ItemShape::Todos(expected), ItemStatus::Completed)
        );
    }

    #[test]
    fn a_background_sub_agent_goes_on_after_the_turn_and_its_end_settles_what_it_left() {
        let mut bridge = Bridge::new(Some("s".into()));
        bridge.prompt_message(&qcc_plugin_sdk::message("go", &[], &[], true));
        let call = |id: &str, name: &str, input: Value, parent: Value| {
            json!({"type": "assistant", "parent_tool_use_id": parent, "message": {"content": [
                {"type": "tool_use", "id": id, "name": name, "input": input}]}})
            .to_string()
        };
        let result = |id: &str, parent: Value| {
            json!({"type": "user", "parent_tool_use_id": parent, "message": {"content": [
                {"type": "tool_result", "tool_use_id": id, "content": "ok"}]}})
            .to_string()
        };
        let agent = json!({"description": "Wait", "subagent_type": "general-purpose",
                           "prompt": "sleep", "run_in_background": true});
        bridge.on_line(&call("a1", "Agent", agent, Value::Null));
        bridge.on_line(
            &json!({"type": "system", "subtype": "task_started", "task_id": "t9",
                    "tool_use_id": "a1", "is_backgrounded": true})
            .to_string(),
        );
        let launched = bridge.on_line(&result("a1", Value::Null));
        let [Delta::ItemClose(ItemClose { shape: ItemShape::Tool(tool), .. })] =
            &launched.deltas[..]
        else {
            panic!("expected the call to close: {:?}", launched.deltas);
        };
        let subagent = tool.subagent.as_ref().expect("the call runs a sub-agent");
        assert_eq!(subagent.kind.as_deref(), Some("general-purpose"));
        assert_eq!(subagent.wait.as_deref(), Some("t9"));
        bridge.on_line(&super::tests::result(json!({})));

        // Its turn is over, and its steps still come, under its call.
        let step = bridge.on_line(&call("b1", "Bash", json!({"command": "sleep 9"}), json!("a1")));
        assert!(matches!(
            &step.deltas[..],
            [Delta::ItemOpen(ItemOpen { parent: Some(ItemKey::Provider(parent)), .. })] if parent == "a1"
        ));
        // A step of a sub-agent that is not in the background is not.
        let stray = bridge.on_line(&call("x1", "Bash", json!({"command": "ls"}), json!("zz")));
        assert!(stray.deltas.is_empty());

        let done = bridge.on_line(
            &json!({"type": "system", "subtype": "task_notification", "task_id": "t9",
                    "tool_use_id": "a1", "status": "killed"})
            .to_string(),
        );
        assert!(matches!(
            &done.deltas[..],
            [Delta::ItemClose(ItemClose { status: ItemStatus::Interrupted, key: ItemKey::Provider(id), .. })]
                if id == "b1"
        ));
        let late = bridge.on_line(&call("b2", "Bash", json!({"command": "ls"}), json!("a1")));
        assert!(late.deltas.is_empty());
    }

    #[test]
    fn task_tools_keep_the_list_and_sub_agents_keep_theirs_to_themselves() {
        let mut bridge = Bridge::new(Some("s".into()));
        bridge.prompt_message(&qcc_plugin_sdk::message("go", &[], &[], true));
        let call = |id: &str, name: &str, input: Value, parent: Value| {
            json!({"type": "assistant", "parent_tool_use_id": parent, "message": {"content": [
                {"type": "tool_use", "id": id, "name": name, "input": input}]}})
            .to_string()
        };
        let result = |id: &str, text: &str, details: Value, parent: Value| {
            json!({"type": "user", "parent_tool_use_id": parent, "tool_use_result": details,
                "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": text}]}})
            .to_string()
        };
        let closed = |output: Output| match &output.deltas[..] {
            [Delta::ItemClose(close)] => close.shape.clone(),
            other => panic!("expected one close: {other:?}"),
        };

        let create =
            json!({"subject": "Write a.txt", "description": "…", "activeForm": "Writing a.txt"});
        let open = bridge.on_line(&call("t1", "TaskCreate", create, Value::Null));
        assert!(matches!(
            &open.deltas[..],
            [Delta::ItemOpen(ItemOpen { shape: ItemShape::Todos(_), .. })]
        ));
        let details = json!({"task": {"id": "1", "subject": "Write a.txt"}});
        let shape = closed(bridge.on_line(&result(
            "t1",
            "Task #1 created successfully: Write a.txt",
            details,
            Value::Null,
        )));
        let written = Todo {
            text: "Write a.txt".into(),
            status: TodoStatus::Pending,
            active_form: Some("Writing a.txt".into()),
        };
        assert_eq!(shape, ItemShape::Todos(vec![written.clone()]));
        let (session, saved) = bridge.tasks_to_save().expect("the list changed");
        assert_eq!(session, "s");
        assert_eq!(bridge.tasks_to_save(), None, "handed out once");

        // A sub-agent's list is a plain tool call and leaves the thread's alone.
        let parent = json!("toolu_agent");
        let todo_write = json!({"todos": [{"content": "Other", "status": "pending"}]});
        bridge.on_line(&call("t2", "TodoWrite", todo_write, parent.clone()));
        let shape = closed(bridge.on_line(&result("t2", "ok", Value::Null, parent.clone())));
        assert!(matches!(shape, ItemShape::Tool(_)), "{shape:?}");
        let update = json!({"taskId": "1", "status": "completed"});
        bridge.on_line(&call("t3", "TaskUpdate", update.clone(), parent.clone()));
        let shape = closed(bridge.on_line(&result(
            "t3",
            "Updated task #1 status",
            json!({"success": true}),
            parent,
        )));
        assert!(matches!(shape, ItemShape::Tool(_)), "{shape:?}");
        assert_eq!(bridge.tasks_to_save(), None);

        // An update of a task the bridge never heard of says nothing of the list.
        let unknown = json!({"taskId": "9", "status": "completed"});
        bridge.on_line(&call("t4", "TaskUpdate", unknown, Value::Null));
        let shape = closed(bridge.on_line(&result(
            "t4",
            "Updated task #9 status",
            json!({"success": true}),
            Value::Null,
        )));
        assert!(matches!(shape, ItemShape::Tool(_)), "{shape:?}");

        let mut resumed = Bridge::new(Some("s".into())).with_tasks(Tasks::from_json(&saved));
        resumed.prompt_message(&qcc_plugin_sdk::message("go on", &[], &[], true));
        resumed.on_line(&call("t5", "TaskUpdate", update, Value::Null));
        let details =
            json!({"success": true, "statusChange": {"from": "pending", "to": "completed"}});
        let shape =
            closed(resumed.on_line(&result("t5", "Updated task #1 status", details, Value::Null)));
        assert_eq!(
            shape,
            ItemShape::Todos(vec![Todo { status: TodoStatus::Completed, ..written }])
        );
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
    fn images_go_as_image_blocks_and_other_files_by_path() {
        let attachments = [
            attachment("shot.png", "image/png", Some(b"abc")),
            attachment("a.txt", "text/plain", None),
        ];
        let message = qcc_plugin_sdk::message("look", &[], &attachments, true);
        let mut bridge = Bridge::new(None);
        let output = bridge.prompt_message(&message);
        assert_eq!(kinds(&output.deltas), ["turn.open"]);
        let written: Value = serde_json::from_str(&output.writes[0]).unwrap();
        let content = written["message"]["content"].as_array().unwrap();
        assert_eq!(
            content[0],
            json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "YWJj"}})
        );
        let text = content[1]["text"].as_str().unwrap();
        assert!(text.contains("a.txt (text/plain, 3 bytes): /data/attachments/a.txt"), "{text}");
        assert!(!text.contains("shot.png"), "{text}");
        assert!(text.ends_with("look"), "{text}");
    }

    #[test]
    fn a_command_goes_as_written_and_its_notes_with_the_next_message() {
        let mut bridge = Bridge::new(None);
        let attachments = [attachment("shot.png", "image/png", Some(b"abc"))];
        let notes = ["The user is looking at src/a.rs".to_owned()];
        let command = bridge.compose("/model haiku", &notes, &attachments);
        let written: Value =
            serde_json::from_str(&bridge.prompt_message(&command).writes[0]).unwrap();
        assert_eq!(written["message"]["content"], "/model haiku");

        let next = bridge.compose("go on", &[], &[]);
        assert!(next.text.contains("looking at src/a.rs"), "{}", next.text);
        assert!(next.text.contains("/data/attachments/shot.png"), "{}", next.text);
        assert!(next.text.ends_with("go on"), "{}", next.text);
        assert_eq!(bridge.compose("again", &[], &[]).text, "again");
    }
}
