//! The ACP dialect: JSON-RPC lines in, deltas and JSON-RPC lines out.
//!
//! Verified against opencode 1.19.4 and 2.0.32 (the recordings in `fixtures/`, the 2.0 ones named
//! `v2-*`). The bridge relies on: `initialize`, then `session/new` (or `session/resume`,
//! `session/load`, `session/fork`), then one `session/prompt` per turn, answered when the turn
//! ends; everything in between arrives as `session/update`; permission is asked with
//! `session/request_permission` (whether at all is the agent's own configuration);
//! `session/cancel` is a notification and the cancelled prompt still gets its response. The model
//! and the effort are the session's config options, set with `session/set_config_option`; the
//! effort one (category `thought_level`) appears only once the model is set.
//!
//! Sub-agents: opencode 1.x runs one (its `task` tool, whose input names a `subagent_type`) in a
//! session ACP does not report, so only its call and its result are seen. 2.0 calls the tool
//! `subagent` (its input names an `agent`) and sends the sub-agent's steps, text and permission
//! requests in the main session, marked with `_meta["opencode/child-session"]`; they go under the
//! call, as Claude's ACP agent's do under `_meta.claudeCode.parentToolUseId`.

use std::collections::{HashMap, HashSet, VecDeque};

use qcc_plugin_sdk::json::str_field;
use qcc_plugin_sdk::jsonrpc::{Incoming, Peer, RpcError};
pub use qcc_plugin_sdk::stdio::Output;
use qcc_plugin_sdk::stdio::{self, LineBridge};
use qcc_plugin_sdk::types::*;
use qcc_plugin_sdk::{add_usage, base64, boundary_at, slash_command};
use serde_json::{Value, json};

use crate::dialect::Dialect;
use crate::models::{ModelTable, ModelTraits, major_version};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Call {
    Initialize,
    NewSession,
    /// `session/resume` or `session/load`.
    Continue,
    Fork,
    SetModel,
    SetEffort,
    SetMode,
    Prompt,
    /// `session/list`, for the session's title.
    List,
}

#[derive(Clone, Copy, PartialEq)]
enum Stream {
    Message,
    Thought,
}

impl Stream {
    fn key(self) -> ItemKey {
        ItemKey::Anonymous(match self {
            Self::Message => "assistant".into(),
            Self::Thought => "thought".into(),
        })
    }

    fn channel(self) -> TextChannel {
        match self {
            Self::Message => TextChannel::AgentMessage,
            Self::Thought => TextChannel::Reasoning,
        }
    }
}

/// ACP sends a tool call piecemeal: a bare `tool_call`, then updates adding the input, the
/// locations and the result.
#[derive(Default)]
struct Tool {
    kind: String,
    title: String,
    status: String,
    input: Value,
    path: Option<String>,
    output: Option<String>,
    /// From the `diff` entries of its content, for a tool whose input carries none.
    diff: Option<String>,
    exit_code: Option<i32>,
    /// The output already told of as it came.
    printed: String,
    opened: bool,
    /// The sub-agent's call it runs under.
    parent: Option<String>,
    /// The sub-agent's session it runs in; `None` for the main one.
    session: Option<String>,
    /// For a sub-agent's call: the calls its sub-agent made.
    tool_uses: u64,
    /// When the turn first saw it, to tell calls apart by age.
    order: u64,
}

/// What opencode (2.0) says of the sub-agent session an update comes from, in its
/// `_meta["opencode/child-session"]`.
struct ChildSession {
    id: String,
    /// The session of the call that started it.
    parent: String,
    /// The description it was given.
    title: String,
}

impl ChildSession {
    fn of(update: &Value) -> Option<Self> {
        let meta = update["_meta"].get("opencode/child-session")?;
        Some(Self {
            id: meta.get("id")?.as_str()?.to_owned(),
            parent: str_field(meta, "parentID").to_owned(),
            title: str_field(meta, "title").to_owned(),
        })
    }

    /// opencode titles a sub-agent's steps `<description>: <step>`.
    fn strip(&self, title: &str) -> String {
        let prefix = format!("{}: ", self.title);
        title.strip_prefix(&prefix).unwrap_or(title).to_owned()
    }
}

struct Approval {
    id: Value,
    tool: String,
    /// Option ids that mean "no".
    rejecting: Vec<String>,
    offered: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Config {
    /// Names the agent in errors when its process dies.
    pub agent: &'static str,
    pub cwd: String,
    pub model: Option<String>,
    /// Set through the session's `thought_level` option, which the agent may offer only once it
    /// knows the model.
    pub effort: Option<String>,
    /// Set through the session's `mode` option (`default`, `accept-edits`, …) after model/effort.
    pub session_mode: Option<&'static str>,
    pub resume: Option<String>,
    /// Fork `resume` (a new session with all its conversation) instead of continuing it.
    pub fork: bool,
    pub mode: Option<PermissionMode>,
    pub context: Option<String>,
    /// Added to those of the agent's own configuration.
    pub mcp_servers: Vec<McpServer>,
    /// How an agent that takes only stdio servers reaches an HTTP one. `None`: it does not.
    pub mcp_stdio: Option<McpStdioBridge>,
    /// The prompt that makes the agent compact its context; `None`: it cannot.
    pub compact_command: Option<&'static str>,
    /// How the titles of sessions the agent has not named yet start (`New session - <date>`):
    /// they are no names for a thread.
    pub untitled_prefix: Option<&'static str>,
    /// What the agent's model listing said of each model.
    pub models: ModelTable,
    /// The agent's versions whose major is below this count only the turn's last model request in
    /// a prompt's `usage`: the session's total is then read some other way, which the bridge asks
    /// for with [`Bridge::take_usage_read`].
    pub last_request_usage_before: Option<u64>,
    /// What the agent does its own way.
    pub dialect: Dialect,
}

/// `qcc mcp connect <server>`: the HTTP server through the daemon, over stdio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpStdioBridge {
    /// The `qcc` CLI.
    pub program: String,
    /// What `qcc` needs to find the daemon and the thread.
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct Prompt {
    pub text: String,
    /// What qcc tells the agent along with it.
    pub notes: Vec<String>,
    pub attachments: Vec<Attachment>,
}

impl Prompt {
    /// Whether it is the agent's compact command, sent by qcc or typed by the user.
    fn compacts(&self, command: Option<&str>) -> bool {
        let (Some(command), Some((name, _))) = (command, slash_command(&self.text)) else {
            return false;
        };
        slash_command(command).is_some_and(|(compact, _)| compact == name)
    }
}

pub struct Bridge {
    agent: &'static str,
    peer: Peer<Call>,
    cwd: String,
    model: Option<String>,
    effort: Option<String>,
    mode: Option<PermissionMode>,
    session_mode: Option<&'static str>,
    /// The session's options as the agent last listed them (`configOptions`).
    config_options: Value,
    /// The model or the effort is being set: prompts wait, so that none runs on the agent's
    /// defaults.
    configuring: bool,
    /// The session being continued, until the agent accepted or refused it.
    resume: Option<String>,
    fork: bool,
    /// The agent forks sessions: each turn ends at a point to fork from.
    can_fork: bool,
    /// The agent lists its sessions with their titles (`session/list`).
    can_list: bool,
    untitled_prefix: Option<&'static str>,
    /// The session's title as last reported.
    title: Option<String>,
    /// The model and effort the session runs as last reported.
    running: Option<(Option<String>, Option<String>)>,
    /// The agent's session, once it is ready for prompts.
    session: Option<String>,
    /// `session/load` replays the old conversation as updates; they are not news.
    replaying: bool,
    /// Prompts not sent yet: the agent is not ready or another prompt is in flight.
    waiting: VecDeque<Prompt>,
    /// The agent said it takes image content in prompts.
    images: bool,
    in_flight: bool,
    turn_open: bool,
    /// The in-flight prompt was cancelled and settled; its response is to be ignored.
    cancelled: bool,
    /// The text each agent is streaming: the main one under `None`, a sub-agent under its call.
    streams: HashMap<Option<String>, Stream>,
    tools: HashMap<String, Tool>,
    /// Sub-agent sessions and the calls that run them.
    children: HashMap<String, String>,
    /// Tool calls the turn has seen so far.
    seen: u64,
    /// As the agent named it in its handshake.
    agent_version: Option<String>,
    closed: HashSet<String>,
    approvals: HashMap<String, Approval>,
    /// Tool calls the user refused: they settle as declined, not failed.
    refused: HashSet<String>,
    total: TokenUsage,
    context_window: Option<u64>,
    /// How much of the context the agent last said was taken. The usage of a prompt
    /// sums every request it made, so it cannot tell.
    context_used: Option<u64>,
    /// ACP has no system prompt, so qcc's session context (its skills, the project's other
    /// folders) goes in front of the first prompt of a fresh session; a continued session has it
    /// in its history already.
    context: Option<String>,
    /// qcc's MCP servers, added to the agent's own with every session request.
    mcp_servers: Vec<McpServer>,
    mcp_stdio: Option<McpStdioBridge>,
    /// `mcpServers` as the agent takes them, once it said what it supports.
    mcp_param: Value,
    compact_command: Option<&'static str>,
    /// The running turn compacts the context: how full it was before, and is after once the agent
    /// says.
    compaction: Option<Compaction>,
    models: ModelTable,
    /// The session was created for this process, so its context starts empty.
    fresh: bool,
    /// The context window and how much of it was taken, as last reported.
    reported_context: (Option<u64>, Option<u64>),
    last_request_usage_before: Option<u64>,
    /// This agent's prompt `usage` is its last request's, not the turn's.
    last_request_usage: bool,
    /// The last usage a prompt reported.
    last: TokenUsage,
    /// A turn ended; what the session spent should be read.
    usage_read_wanted: bool,
    dialect: Dialect,
}

const NOTHING: TokenUsage =
    TokenUsage { input_tokens: 0, output_tokens: 0, cached_input_tokens: None };

fn first_str<'a>(value: &'a Value, names: &[&str]) -> Option<&'a str> {
    names.iter().find_map(|name| value.get(*name).and_then(Value::as_str))
}

/// The part of `now` that follows `before`, when `now` is `before` with more after it, or
/// only the end of that.
fn appended<'a>(before: &str, now: &'a str) -> &'a str {
    /// Enough to find where the old output ended without comparing all of it.
    const TAIL: usize = 512;
    if let Some(rest) = now.strip_prefix(before) {
        return rest;
    }
    let from = (before.len().saturating_sub(TAIL)..=before.len())
        .find(|at| before.is_char_boundary(*at))
        .unwrap_or(before.len());
    let tail = &before[from..];
    now.rfind(tail).map_or(now, |at| &now[at + tail.len()..])
}

/// A positive whole number of lines; agents send them as numbers or, at times, strings.
fn line_number(input: &Value, name: &str) -> Option<u32> {
    let value = input.get(name)?;
    let number = value.as_u64().or_else(|| value.as_str()?.trim().parse().ok())?;
    u32::try_from(number).ok().filter(|number| *number > 0)
}

impl Tool {
    /// Fold a `tool_call`, a `tool_call_update` or a permission request's `toolCall`.
    fn merge(&mut self, update: &Value) {
        for (field, slot) in
            [("kind", &mut self.kind), ("title", &mut self.title), ("status", &mut self.status)]
        {
            if let Some(value) = update.get(field).and_then(Value::as_str) {
                *slot = value.to_owned();
            }
        }
        if let Some(input) = update.get("rawInput").filter(|input| !is_empty(input)) {
            // Updates repeat the input with different detail; keep every field seen.
            match (&mut self.input, input) {
                (Value::Object(known), Value::Object(new)) => known.extend(new.clone()),
                _ => self.input = input.clone(),
            }
        }
        let location = update["locations"].get(0).and_then(|location| location.get("path"));
        if let Some(path) = location.and_then(Value::as_str) {
            self.path = Some(path.to_owned());
        }
        let content = update["content"].as_array().into_iter().flatten();
        // opencode adds the exit code as a text of its own; the item has it apart.
        let text: Vec<&str> = content
            .clone()
            .filter_map(|entry| entry["content"].get("text").and_then(Value::as_str))
            .filter(|text| !is_exit_note(text))
            .collect();
        let diffs: Vec<String> = content
            .filter(|entry| str_field(entry, "type") == "diff")
            .filter_map(diff_of)
            .collect();
        if !diffs.is_empty() {
            self.diff = Some(diffs.join("\n"));
        }
        let raw = &update["rawOutput"];
        if !text.is_empty() {
            self.output = Some(text.join("\n"));
        } else if let Some(output) = raw.get("output").and_then(Value::as_str) {
            self.output = Some(output.to_owned());
        }
        if let Some(code) = [raw, &raw["metadata"]].into_iter().find_map(exit_code) {
            self.exit_code = Some(code);
        }
    }

    /// What it printed since it was last asked, for a command still running. The agent
    /// sends the whole output with every update, or its end once it is long.
    fn news(&mut self) -> Option<String> {
        if !matches!(self.shape(), ItemShape::Command(_)) {
            return None;
        }
        let output = self.output.as_deref()?;
        let news = appended(&self.printed, output);
        if news.is_empty() {
            return None;
        }
        let news = news.to_owned();
        self.printed = output.to_owned();
        Some(news)
    }

    /// The sub-agent kind, for a call that runs one: opencode 1.x's `task` names a
    /// `subagent_type`, 2.0's `subagent` an `agent` with a `prompt`.
    fn subagent_kind(&self) -> Option<&str> {
        first_str(&self.input, &["subagent_type"])
            .or_else(|| self.input.get("prompt").and_then(|_| first_str(&self.input, &["agent"])))
    }

    /// What the call is about to do, in one line.
    fn subject(&self) -> Option<String> {
        let subject = match self.shape() {
            ItemShape::Command(command) => command.command,
            ItemShape::FileChange(change) => change.path,
            _ => self.title.clone(),
        };
        Some(subject).filter(|subject| !subject.is_empty())
    }

    fn description(&self) -> &str {
        first_str(&self.input, &["description"]).unwrap_or(&self.title)
    }

    fn has_details(&self) -> bool {
        !is_empty(&self.input) || self.path.is_some() || self.status != "pending"
    }

    fn shape(&self) -> ItemShape {
        if let Some(todos) = todos(&self.input) {
            return ItemShape::Todos(todos);
        }
        let path = || {
            self.path
                .clone()
                .or_else(|| {
                    first_str(&self.input, &["filePath", "filepath", "path", "Path"])
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| self.title.clone())
        };
        match self.kind.as_str() {
            "edit" | "delete" | "move" => ItemShape::FileChange(FileChangeItem {
                path: path(),
                diff: first_str(&self.input, &["diff"])
                    .map(str::to_owned)
                    .or_else(|| self.diff.clone())
                    .or_else(|| proposed_diff(&self.input)),
            }),
            // opencode's read tool counts `offset` from 1; agy uses `StartLine`/`EndLine`.
            "read" => {
                let start_line = line_number(&self.input, "offset")
                    .or_else(|| line_number(&self.input, "StartLine"));
                let line_count = line_number(&self.input, "limit").or_else(|| {
                    let start = line_number(&self.input, "StartLine")?;
                    let end = line_number(&self.input, "EndLine")?;
                    end.checked_sub(start).map(|span| span + 1)
                });
                ItemShape::FileRead(FileReadItem { path: path(), start_line, line_count })
            }
            "execute" => ItemShape::Command(CommandItem {
                command: first_str(&self.input, &["command", "CommandLine"])
                    .unwrap_or(&self.title)
                    .to_owned(),
                cwd: first_str(&self.input, &["cwd", "workdir", "Cwd"]).map(str::to_owned),
                output: self.output.clone(),
                exit_code: self.exit_code,
            }),
            "search" => ItemShape::Search(
                first_str(&self.input, &["pattern", "query"]).unwrap_or(&self.title).to_owned(),
            ),
            _ => {
                let subagent = self.subagent_kind().map(|kind| Subagent {
                    duration_ms: None,
                    tokens: None,
                    tool_uses: Some(self.tool_uses).filter(|uses| *uses > 0),
                    description: self.description().to_owned(),
                    kind: Some(kind.to_owned()),
                    prompt: first_str(&self.input, &["prompt"]).map(str::to_owned),
                    wait: None,
                });
                let output = match &subagent {
                    Some(_) => {
                        self.output.as_deref().map(|output| subagent_report(output).to_owned())
                    }
                    None => self.output.clone(),
                };
                ItemShape::Tool(ToolItem {
                    subagent,
                    name: self.title.clone(),
                    input: self.input.to_string(),
                    output,
                    mcp_server: None,
                    skill: None,
                })
            }
        }
    }
}

/// opencode's note after a command's output: `Exited with code 2`.
fn is_exit_note(text: &str) -> bool {
    text.trim().strip_prefix("Exited with code ").is_some_and(|code| code.parse::<i32>().is_ok())
}

/// An ACP `diff` entry as lines taken out and put in; the lines both sides share at the ends are
/// left out.
fn diff_of(entry: &Value) -> Option<String> {
    let old: Vec<&str> = str_field(entry, "oldText").lines().collect();
    let new: Vec<&str> = entry.get("newText")?.as_str()?.lines().collect();
    let same_start = old.iter().zip(&new).take_while(|(old, new)| old == new).count();
    let same_end = old[same_start..]
        .iter()
        .rev()
        .zip(new[same_start..].iter().rev())
        .take_while(|(old, new)| old == new)
        .count();
    let mut lines: Vec<String> =
        old[same_start..old.len() - same_end].iter().map(|line| format!("-{line}")).collect();
    lines.extend(new[same_start..new.len() - same_end].iter().map(|line| format!("+{line}")));
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// What a file tool is about to do, from its input alone (opencode's write has its `content`, its
/// edit an `oldString` and a `newString`): all there is to show when the agent sends no diff.
fn proposed_diff(input: &Value) -> Option<String> {
    let prefixed = |prefix: char, text: &str| -> Vec<String> {
        text.lines().map(|line| format!("{prefix}{line}")).collect()
    };
    let mut lines =
        prefixed('-', first_str(input, &["oldString", "old_string", "Target"]).unwrap_or(""));
    let added = first_str(input, &["newString", "new_string", "Replacement", "content", "Content"])
        .unwrap_or("");
    lines.extend(prefixed('+', added));
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// What a sub-agent handed back, without the tags opencode wraps it in: 2.0's
/// `<subagent sessionID=… state="completed">…</subagent>`, 1.x's
/// `<task id=… state="completed"><task_result>…</task_result></task>`.
fn subagent_report(output: &str) -> &str {
    let mut report = output.trim();
    for tag in ["subagent", "task", "task_result"] {
        let Some(rest) = report.strip_prefix('<').and_then(|rest| rest.strip_prefix(tag)) else {
            continue;
        };
        if !rest.starts_with(['>', ' ']) {
            continue;
        }
        let Some((_, inner)) = rest.split_once('>') else { continue };
        report = inner.strip_suffix(&format!("</{tag}>")).unwrap_or(inner).trim();
    }
    report
}

/// The key of an agent's text stream: a sub-agent's under its call, so that it never continues
/// the main agent's.
fn stream_key(stream: Stream, parent: Option<&str>) -> ItemKey {
    match (stream.key(), parent) {
        (ItemKey::Anonymous(name), Some(parent)) => ItemKey::Anonymous(format!("{name}:{parent}")),
        (key, _) => key,
    }
}

fn parent_key(parent: Option<&str>) -> Option<ItemKey> {
    parent.map(|parent| ItemKey::Provider(parent.to_owned()))
}

/// A command's exit code under the names agents give it.
fn exit_code(output: &Value) -> Option<i32> {
    ["exit", "exitCode", "exit_code"]
        .iter()
        .find_map(|name| output.get(*name)?.as_i64())
        .and_then(|code| i32::try_from(code).ok())
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

impl Bridge {
    /// A bridge for a new agent process, and the handshake to send it.
    pub fn new(config: Config) -> (Self, Output) {
        let Config {
            agent,
            cwd,
            model,
            effort,
            session_mode,
            resume,
            fork,
            mode,
            context,
            mcp_servers,
            mcp_stdio,
            compact_command,
            untitled_prefix,
            models,
            last_request_usage_before,
            dialect,
        } = config;
        let mut bridge = Self {
            agent,
            peer: Peer::default(),
            cwd,
            model,
            effort,
            mode,
            session_mode,
            config_options: json!([]),
            configuring: false,
            resume,
            fork,
            can_fork: false,
            can_list: false,
            untitled_prefix,
            title: None,
            running: None,
            session: None,
            replaying: false,
            waiting: VecDeque::new(),
            images: false,
            in_flight: false,
            turn_open: false,
            cancelled: false,
            streams: HashMap::new(),
            tools: HashMap::new(),
            children: HashMap::new(),
            seen: 0,
            agent_version: None,
            closed: HashSet::new(),
            approvals: HashMap::new(),
            refused: HashSet::new(),
            total: TokenUsage { input_tokens: 0, output_tokens: 0, cached_input_tokens: None },
            context_window: None,
            context_used: None,
            context,
            mcp_servers,
            mcp_stdio,
            mcp_param: json!([]),
            compact_command,
            compaction: None,
            models,
            fresh: false,
            reported_context: (None, None),
            last_request_usage_before,
            last_request_usage: false,
            last: NOTHING,
            usage_read_wanted: false,
            dialect,
        };
        let initialize = bridge.peer.request(
            "initialize",
            json!({
                "protocolVersion": 1,
                // The agent works on the thread's directory itself; we lend it nothing.
                "clientCapabilities": {
                    "fs": {"readTextFile": false, "writeTextFile": false},
                    "terminal": false,
                },
                "clientInfo": {"name": "qcc", "version": env!("CARGO_PKG_VERSION")},
            }),
            Call::Initialize,
        );
        (bridge, Output { writes: vec![initialize], ..Output::default() })
    }

    #[cfg(test)]
    pub fn prompt(&mut self, text: &str) -> Output {
        self.prompt_with(Prompt { text: text.to_owned(), ..Prompt::default() })
    }

    /// Compacting is a prompt of the agent's own command, queued like any other; the turn it runs
    /// reports `context-compacted` when it ends well.
    pub fn compact(&mut self) -> Output {
        let text = self.compact_command.unwrap_or_default().to_owned();
        self.prompt_with(Prompt { text, ..Prompt::default() })
    }

    /// Queued until the agent can take it. How images go depends on the agent and its model,
    /// which the agent says only during the handshake.
    pub fn prompt_with(&mut self, prompt: Prompt) -> Output {
        self.waiting.push_back(prompt);
        let mut output = Output::default();
        self.send_next_prompt(&mut output);
        output
    }

    fn send_next_prompt(&mut self, output: &mut Output) {
        if self.session.is_none() || self.in_flight || self.configuring {
            return;
        }
        let (Some(next), Some(session)) = (self.waiting.pop_front(), &self.session) else {
            return;
        };
        // A model that cannot look at images is told where they are, as an agent that cannot is.
        let pictures = self.images && self.model_traits().images != Some(false);
        let message = qcc_plugin_sdk::message(&next.text, &next.notes, &next.attachments, pictures);
        let compacts = next.compacts(self.compact_command);
        let command = slash_command(&next.text).is_some();
        let mut prompt = Vec::new();
        // The session context is for the conversation; it waits for the prompt after.
        if !compacts && let Some(context) = self.context.take() {
            // An agent may join neighbouring texts with nothing between them (dsh does), so the
            // context brings its own blank line and the user's message stays as typed.
            let context = if command { format!("\n\n{context}") } else { format!("{context}\n\n") };
            prompt.push(json!({"type": "text", "text": context}));
        }
        for image in &message.images {
            let Some(data) = &image.data else { continue };
            prompt.push(json!({"type": "image", "mimeType": image.mime, "data": base64(data)}));
        }
        let text = json!({"type": "text", "text": message.text});
        // An agent runs a slash command only from a prompt that starts with it
        // (opencode looks at the first block), so the command goes first.
        if command {
            prompt.insert(0, text);
        } else {
            prompt.push(text);
        }
        output.writes.push(self.peer.request(
            "session/prompt",
            json!({"sessionId": session, "prompt": prompt}),
            Call::Prompt,
        ));
        self.in_flight = true;
        self.turn_open = true;
        self.compaction = compacts.then_some(Compaction {
            automatic: false,
            tokens_before: self.context_used,
            tokens_after: None,
        });
        output.deltas.push(Delta::TurnOpen);
    }

    /// The model the session runs: as the agent last listed its options, or as asked for.
    fn current_model(&self) -> Option<&str> {
        let option = self
            .config_options
            .as_array()
            .into_iter()
            .flatten()
            .find(|option| str_field(option, "category") == "model");
        option
            .and_then(|option| option.get("currentValue"))
            .and_then(Value::as_str)
            .or(self.model.as_deref())
    }

    fn report_usage(&mut self, last: TokenUsage, deltas: &mut Vec<Delta>) {
        self.reported_context = (self.context_window, self.context_used);
        deltas.push(Delta::Usage(UsageSnapshot {
            total: self.total,
            last,
            model_context_window: self.context_window,
            context_used: self.context_used,
        }));
    }

    fn model_traits(&self) -> ModelTraits {
        let Some(model) = self.current_model() else { return ModelTraits::default() };
        self.models.borrow().get(model).copied().unwrap_or_default()
    }

    /// Once the model is settled: its context window, until the agent tells it itself. A fresh
    /// session reports it at once, so the context can be shown before the first turn ends.
    fn learn_context_window(&mut self, deltas: &mut Vec<Delta>) {
        if self.context_window.is_some() {
            return;
        }
        let Some(window) = self.model_traits().context_window else { return };
        self.context_window = Some(window);
        if self.fresh {
            self.report_usage(NOTHING, deltas);
        }
    }

    /// Interrupt the running turn. The turn is settled right here; what the agent
    /// still says about it, up to the prompt's response, is ignored.
    pub fn interrupt(&mut self) -> Output {
        let mut output = Output::default();
        let (true, Some(session)) = (self.turn_open, &self.session) else {
            return output;
        };
        output.writes.push(self.peer.notify("session/cancel", json!({"sessionId": session})));
        // The protocol wants every pending permission request answered as cancelled.
        for (_, approval) in self.approvals.drain() {
            let cancelled = json!({"outcome": {"outcome": "cancelled"}});
            output.writes.push(self.peer.respond(&approval.id, cancelled));
        }
        self.cancelled = true;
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
        let outcome = match resolution {
            InteractionResolution::Selected(option) if approval.offered.contains(option) => {
                if approval.rejecting.contains(option) {
                    self.refused.insert(approval.tool.clone());
                }
                json!({"outcome": "selected", "optionId": option})
            }
            _ => {
                self.refused.insert(approval.tool.clone());
                json!({"outcome": "cancelled"})
            }
        };
        let response = self.peer.respond(&approval.id, json!({"outcome": outcome}));
        Ok(Output { writes: vec![response], ..Output::default() })
    }

    /// The session to read the spending of, once per ended turn of an agent whose prompts report
    /// only their last request.
    pub fn take_usage_read(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.usage_read_wanted) {
            return None;
        }
        self.session.clone()
    }

    /// What the whole session spent, as read; `None` when it could not be, and the last request's
    /// usage counts instead, which is less than the turn spent but better than nothing.
    pub fn session_usage(&mut self, total: Option<TokenUsage>) -> Vec<Delta> {
        match total {
            Some(total) => self.total = total,
            None => add_usage(&mut self.total, &self.last),
        }
        let mut deltas = Vec::new();
        self.report_usage(self.last, &mut deltas);
        deltas
    }

    /// The agent's major version, once its handshake told it.
    pub fn agent_major(&self) -> Option<u64> {
        major_version(self.agent_version.as_deref()?)
    }

    pub fn stopped(&mut self) -> Vec<Delta> {
        stdio::stopped(std::mem::take(&mut self.turn_open))
    }

    fn response(&mut self, call: Call, result: Result<Value, RpcError>, output: &mut Output) {
        match (call, result) {
            (Call::Initialize, Ok(result)) => {
                let capabilities = &result["agentCapabilities"];
                let can_resume = capabilities["sessionCapabilities"].get("resume").is_some();
                let can_load = capabilities["loadSession"].as_bool().unwrap_or(false);
                self.can_fork = capabilities["sessionCapabilities"].get("fork").is_some();
                self.can_list = capabilities["sessionCapabilities"].get("list").is_some();
                let http = capabilities["mcpCapabilities"]["http"].as_bool().unwrap_or(false);
                self.images =
                    capabilities["promptCapabilities"]["image"].as_bool().unwrap_or(false);
                let version = str_field(&result["agentInfo"], "version");
                self.agent_version = Some(version.to_owned()).filter(|version| !version.is_empty());
                let major = major_version(version);
                self.last_request_usage = matches!(
                    (major, self.last_request_usage_before),
                    (Some(major), Some(before)) if major < before
                );
                self.mcp_param = self.session_mcp_servers(http, &mut output.deltas);
                let request = match &self.resume {
                    Some(session) if self.fork => {
                        if !self.can_fork {
                            let reason = format!("{} cannot fork a session", self.agent);
                            output.deltas.push(Delta::ProviderError(reason.clone()));
                            output.deltas.push(Delta::SessionEnded(Some(reason)));
                            output.fatal = true;
                            return;
                        }
                        let params = json!({"sessionId": session, "cwd": self.cwd, "mcpServers": self.mcp_param});
                        self.peer.request("session/fork", params, Call::Fork)
                    }
                    Some(session) if can_resume || can_load => {
                        // `resume` picks the session up silently; `load` replays it.
                        self.replaying = !can_resume;
                        let method = if can_resume { "session/resume" } else { "session/load" };
                        let params = json!({"sessionId": session, "cwd": self.cwd, "mcpServers": self.mcp_param});
                        self.peer.request(method, params, Call::Continue)
                    }
                    Some(_) => {
                        let warning = "the agent cannot continue sessions; starting a new one";
                        output.deltas.push(Delta::ProviderWarning(warning.into()));
                        self.new_session()
                    }
                    None => self.new_session(),
                };
                output.writes.push(request);
            }
            (Call::NewSession, Ok(result)) => {
                self.remember_options(&result);
                self.fresh = true;
                let session = str_field(&result, "sessionId").to_owned();
                output.deltas.push(Delta::SessionIdentity(session.clone()));
                self.session_ready(session, output);
            }
            (Call::Continue, Ok(result)) => {
                self.remember_options(&result);
                self.replaying = false;
                self.context = None;
                let session = self.resume.take().unwrap_or_default();
                self.session_ready(session, output);
            }
            (Call::Fork, Ok(result)) => {
                self.remember_options(&result);
                // The fork has the conversation already: what qcc tells a fresh
                // session went with it.
                self.context = None;
                self.resume = None;
                let session = str_field(&result, "sessionId").to_owned();
                output.deltas.push(Delta::SessionIdentity(session.clone()));
                self.session_ready(session, output);
            }
            (Call::NewSession | Call::Continue, Err(error))
                if self.leave_out_failed_server(&error, &mut output.deltas) =>
            {
                let request = match (call, &self.resume) {
                    (Call::Continue, Some(session)) => {
                        let method = if self.replaying { "session/load" } else { "session/resume" };
                        let params = json!({"sessionId": session, "cwd": self.cwd, "mcpServers": self.mcp_param});
                        self.peer.request(method, params, Call::Continue)
                    }
                    _ => self.new_session(),
                };
                output.writes.push(request);
            }
            (Call::Continue, Err(error)) => {
                // The old session is gone on the agent's side; the user has to know a fresh one
                // loses the context.
                self.replaying = false;
                self.resume = None;
                output.deltas.push(Delta::ProviderWarning(format!(
                    "could not continue the previous session ({}); starting a new one",
                    self.why(&error)
                )));
                output.writes.push(self.new_session());
            }
            // A fork that failed must not quietly become a conversation of its own.
            (Call::Initialize | Call::NewSession | Call::Fork, Err(error)) => {
                let reason = format!("the agent refused to start a session: {}", self.why(&error));
                output.deltas.push(Delta::ProviderError(reason.clone()));
                output.deltas.push(Delta::SessionEnded(Some(reason)));
                output.fatal = true;
            }
            (Call::SetModel, result) => {
                match result {
                    Ok(result) => self.remember_options(&result),
                    Err(error) => output.deltas.push(Delta::ProviderWarning(format!(
                        "could not select the model: {}",
                        self.why(&error)
                    ))),
                }
                self.learn_context_window(&mut output.deltas);
                // Even on the old model the effort is worth setting if the agent offers it.
                self.configuring = self.set_effort(output) || self.set_mode(output);
                self.report_running(&mut output.deltas);
                self.send_next_prompt(output);
            }
            (Call::SetEffort, result) => {
                match result {
                    Ok(result) => self.remember_options(&result),
                    Err(error) => output.deltas.push(Delta::ProviderWarning(format!(
                        "could not set the effort: {}",
                        self.why(&error)
                    ))),
                }
                self.configuring = self.set_mode(output);
                self.report_running(&mut output.deltas);
                self.send_next_prompt(output);
            }
            (Call::SetMode, result) => {
                match result {
                    Ok(result) => self.remember_options(&result),
                    Err(error) => output.deltas.push(Delta::ProviderWarning(format!(
                        "could not set the permission mode: {}",
                        self.why(&error)
                    ))),
                }
                self.configuring = false;
                self.report_running(&mut output.deltas);
                self.send_next_prompt(output);
            }
            (Call::Prompt, result) => {
                self.in_flight = false;
                if std::mem::take(&mut self.cancelled) {
                    // Settled when it was cancelled.
                } else {
                    self.prompt_finished(result, &mut output.deltas);
                }
                self.ask_title(output);
                self.send_next_prompt(output);
            }
            (Call::List, Ok(result)) => self.listed(&result, &mut output.deltas),
            // Only the title is lost; the next turn asks again.
            (Call::List, Err(_)) => {}
        }
    }

    /// `mcpServers` for the session requests. An agent that does not say it takes
    /// HTTP servers gets them as stdio ones, which every ACP agent must take:
    /// `qcc mcp connect` carries them over to the daemon's proxy.
    fn session_mcp_servers(&self, http: bool, deltas: &mut Vec<Delta>) -> Value {
        let pairs = |pairs: &[(String, String)]| -> Vec<Value> {
            pairs.iter().map(|(name, value)| json!({"name": name, "value": value})).collect()
        };
        let mut servers = Vec::new();
        for server in &self.mcp_servers {
            match &server.transport {
                McpTransport::Stdio(stdio) => servers.push(json!({
                    "name": server.name,
                    "command": stdio.command,
                    "args": stdio.args,
                    "env": pairs(&stdio.env),
                })),
                McpTransport::Http(http_server) if http => servers.push(json!({
                    "type": "http",
                    "name": server.name,
                    "url": http_server.url,
                    "headers": pairs(&http_server.headers),
                })),
                McpTransport::Http(_) => match &self.mcp_stdio {
                    Some(bridge) => servers.push(json!({
                        "name": server.name,
                        "command": bridge.program,
                        "args": ["mcp", "connect", server.name],
                        "env": pairs(&bridge.env),
                    })),
                    None => deltas.push(Delta::ProviderWarning(format!(
                        "the agent does not take HTTP MCP servers; {} is left out",
                        server.name
                    ))),
                },
            }
        }
        for server in &mut servers {
            (self.dialect.mcp_server)(server);
        }
        Value::Array(servers)
    }

    /// An error in words for the user, with what to do about it when the agent's dialect knows.
    fn why(&self, error: &RpcError) -> String {
        let mut why = error.message.clone();
        if let Some(details) = error.details.as_deref().filter(|details| !details.is_empty()) {
            why = format!("{why}: {details}");
        }
        if let Some(hint) = (self.dialect.explain)(&why) {
            why = format!("{why}. {hint}");
        }
        why
    }

    /// Takes the MCP server the agent says it could not reach off `mcpServers`, so that one dead
    /// server does not cost the whole session. Whether there was one.
    fn leave_out_failed_server(&mut self, error: &RpcError, deltas: &mut Vec<Delta>) -> bool {
        let Some(details) = error.details.as_deref() else { return false };
        let Some(servers) = self.mcp_param.as_array_mut() else { return false };
        let Some(failed) = servers
            .iter()
            .position(|server| (self.dialect.mcp_failure)(details, str_field(server, "name")))
        else {
            return false;
        };
        let server = servers.remove(failed);
        deltas.push(Delta::ProviderWarning(format!(
            "{} could not reach the MCP server {}; the session goes without it: {details}",
            self.agent,
            str_field(&server, "name")
        )));
        true
    }

    fn new_session(&mut self) -> String {
        self.peer.request(
            "session/new",
            json!({"cwd": self.cwd, "mcpServers": self.mcp_param}),
            Call::NewSession,
        )
    }

    /// The model goes first: an agent may offer effort levels only for the model it has.
    fn session_ready(&mut self, session: String, output: &mut Output) {
        self.configuring = if let Some(model) = &self.model {
            let value = self.model_value(model);
            output.writes.push(self.peer.request(
                "session/set_config_option",
                json!({"sessionId": session, "configId": "model", "value": value}),
                Call::SetModel,
            ));
            true
        } else {
            false
        };
        self.session = Some(session);
        if !self.configuring {
            self.learn_context_window(&mut output.deltas);
            self.configuring = self.set_effort(output) || self.set_mode(output);
            self.report_running(&mut output.deltas);
        }
        self.send_next_prompt(output);
    }

    /// The value of the `model` option that stands for `model`; `model` itself when none does, for
    /// the agent to refuse.
    fn model_value(&self, model: &str) -> String {
        self.config_options
            .as_array()
            .into_iter()
            .flatten()
            .filter(|option| str_field(option, "category") == "model")
            .flat_map(|option| select_values(&option["options"]))
            .find(|value| *value == model || (self.dialect.model_id)(value) == model)
            .unwrap_or(model)
            .to_owned()
    }

    /// The model and effort the session runs, once qcc is done choosing them and whenever they
    /// change. An effort level called `default` is the agent's choice, which it does not name.
    fn report_running(&mut self, deltas: &mut Vec<Delta>) {
        if self.configuring || self.session.is_none() {
            return;
        }
        let current = |category: &str| {
            let option = self
                .config_options
                .as_array()
                .into_iter()
                .flatten()
                .find(|option| str_field(option, "category") == category)?;
            let value = option.get("currentValue")?.as_str()?;
            Some(value.to_owned()).filter(|value| !value.is_empty())
        };
        let model = current("model").map(|value| (self.dialect.model_id)(&value));
        let effort = current("thought_level").filter(|effort| effort != "default");
        if model.is_none() && effort.is_none() {
            return;
        }
        let running = (model, effort);
        if self.running.as_ref() == Some(&running) {
            return;
        }
        self.running = Some(running.clone());
        let (model, effort) = running;
        deltas.push(Delta::SessionModel(SessionModel { model, effort }));
    }

    /// After each turn, an agent that lists its sessions is asked for this one's title: agents
    /// name a session after its first messages, and may not say so (opencode does not).
    fn ask_title(&mut self, output: &mut Output) {
        let (true, Some(_)) = (self.can_list, &self.session) else { return };
        output.writes.push(self.peer.request("session/list", json!({"cwd": self.cwd}), Call::List));
    }

    /// The listing is newest first, and the session has just been worked on: it is on the first
    /// page if it is anywhere.
    fn listed(&mut self, result: &Value, deltas: &mut Vec<Delta>) {
        let Some(session) = &self.session else { return };
        let title = result["sessions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|listed| str_field(listed, "sessionId") == session)
            .and_then(|listed| listed.get("title"))
            .and_then(Value::as_str);
        if let Some(title) = title {
            self.titled(title, deltas);
        }
    }

    fn titled(&mut self, title: &str, deltas: &mut Vec<Delta>) {
        let title = title.trim();
        let untitled = self.untitled_prefix.is_some_and(|prefix| title.starts_with(prefix));
        if title.is_empty() || untitled || self.title.as_deref() == Some(title) {
            return;
        }
        self.title = Some(title.to_owned());
        deltas.push(Delta::SessionTitle(title.to_owned()));
    }

    /// Selects `value` in the session's `select` config option of `category`, warning when the
    /// option is absent or does not offer `value`. When `skip_if_current` is true and the option's
    /// `currentValue` already matches `value`, no request is sent. Returns whether a request went
    /// out.
    fn set_select_option(
        &mut self,
        category: &str,
        value: &str,
        call: Call,
        skip_if_current: bool,
        warnings: (impl FnOnce() -> String, impl FnOnce() -> String),
        output: &mut Output,
    ) -> bool {
        let Some(session) = &self.session else { return false };
        let option = self.config_options.as_array().into_iter().flatten().find(|option| {
            str_field(option, "category") == category && str_field(option, "type") == "select"
        });
        let Some(option) = option else {
            output.deltas.push(Delta::ProviderWarning(warnings.0()));
            return false;
        };
        if skip_if_current && str_field(option, "currentValue") == value {
            return false;
        }
        let offered = select_values(&option["options"]);
        // qcc calls the agent's own choice `default`; an agent may spell it as an empty value.
        let value = if value == "default" && !offered.contains(&value) { "" } else { value };
        if !offered.contains(&value) {
            output.deltas.push(Delta::ProviderWarning(warnings.1()));
            return false;
        }
        let params =
            json!({"sessionId": session, "configId": str_field(option, "id"), "value": value});
        output.writes.push(self.peer.request("session/set_config_option", params, call));
        true
    }

    /// Asks for the chosen effort through the session's `thought_level` option. Whether a request
    /// went out.
    fn set_effort(&mut self, output: &mut Output) -> bool {
        let Some(effort) = self.effort.clone() else { return false };
        self.set_select_option(
            "thought_level",
            &effort,
            Call::SetEffort,
            false,
            (
                || {
                    format!(
                        "the agent offers no effort levels for this model; effort {effort} is not applied"
                    )
                },
                || {
                    format!(
                        "the agent does not offer effort {effort} for this model; it keeps its own"
                    )
                },
            ),
            output,
        )
    }

    /// Asks for the chosen session mode through the session's `mode` option. On a fresh session,
    /// skips the round trip when the option is already at the requested mode; on a resumed or
    /// forked session, always sends it because the session may have been left in another mode.
    /// Whether a request went out.
    fn set_mode(&mut self, output: &mut Output) -> bool {
        let Some(mode) = self.session_mode else { return false };
        self.set_select_option(
            "mode",
            mode,
            Call::SetMode,
            self.fresh,
            (
                || format!("the agent offers no mode option; {mode} is not applied"),
                || format!("the agent does not offer mode {mode}; it keeps its own"),
            ),
            output,
        )
    }

    /// The agent sends the whole list with every change: the last one is what holds.
    fn remember_options(&mut self, result: &Value) {
        if let Some(options) = result.get("configOptions").filter(|options| options.is_array()) {
            self.config_options = options.clone();
        }
    }

    fn prompt_finished(&mut self, result: Result<Value, RpcError>, deltas: &mut Vec<Delta>) {
        let result = match result {
            Ok(result) => result,
            Err(error) => return self.settle(TurnStatus::Failed, Some(self.why(&error)), deltas),
        };
        // The answer is complete; close it before the turn's bookkeeping. Sub-agents' first.
        let mut streams: Vec<_> = self.streams.drain().collect();
        streams.sort_by_key(|(parent, _)| parent.is_none());
        for (parent, stream) in streams {
            close_stream(stream, parent.as_deref(), deltas);
        }
        if let Some(usage) = result.get("usage") {
            let last = prompt_usage(usage);
            self.last = last;
            if self.last_request_usage {
                // The total waits for the read of the whole session.
                self.usage_read_wanted = true;
            } else {
                // ACP reports per prompt; the session total is ours to keep.
                add_usage(&mut self.total, &last);
            }
            self.report_usage(last, deltas);
        } else if self.reported_context != (self.context_window, self.context_used) {
            // A prompt that spent nothing worth telling (opencode's `/compact`) may still have
            // changed the context.
            self.report_usage(NOTHING, deltas);
        }
        match str_field(&result, "stopReason") {
            "end_turn" | "" => {
                if let Some(compaction) = self.compaction.take() {
                    deltas.push(Delta::ContextCompacted(compaction));
                }
                self.settle(TurnStatus::Completed, None, deltas);
            }
            "cancelled" => self.settle(TurnStatus::Interrupted, None, deltas),
            reason => self.settle(
                TurnStatus::Failed,
                Some(format!("the agent stopped: {reason}")),
                deltas,
            ),
        }
    }

    fn settle(&mut self, status: TurnStatus, error: Option<String>, deltas: &mut Vec<Delta>) {
        self.streams.clear();
        self.compaction = None;
        self.tools.clear();
        self.children.clear();
        self.closed.clear();
        self.approvals.clear();
        self.refused.clear();
        if std::mem::take(&mut self.turn_open) {
            // A fork takes the whole session, so the point is the session itself.
            let point = self.session.clone().filter(|_| self.can_fork);
            deltas.push(boundary_at(status, error, point));
        }
    }

    /// `own`: about this session, not one of the agent's others (a sub-agent's).
    fn update(&mut self, update: &Value, own: bool, deltas: &mut Vec<Delta>) {
        // What the session is rather than what a turn does: it counts whenever it comes.
        match str_field(update, "sessionUpdate") {
            "config_option_update" | "available_commands_update" | "session_info_update"
                if !own => {}
            "config_option_update" => {
                self.remember_options(update);
                self.report_running(deltas);
                return;
            }
            "available_commands_update" => {
                deltas.push(Delta::SessionCommands(commands(&update["availableCommands"])));
                return;
            }
            "session_info_update" => {
                let child = update["_meta"].get("opencode/child-session").is_some();
                if let (false, Some(title)) = (child, update.get("title").and_then(Value::as_str)) {
                    self.titled(title, deltas);
                }
            }
            _ => {}
        }
        // Outside a turn there is only replayed history and the tail of a cancelled
        // prompt.
        if self.replaying || !self.turn_open {
            return;
        }
        match str_field(update, "sessionUpdate") {
            "agent_message_chunk" => self.chunk(Stream::Message, update, deltas),
            "agent_thought_chunk" => self.chunk(Stream::Thought, update, deltas),
            "tool_call" | "tool_call_update" => {
                let mut update = update.clone();
                (self.dialect.tool_call)(&mut update, &self.cwd);
                self.tool_update(&update, deltas);
            }
            "plan" => {
                // Each update is the whole plan: a new snapshot item every time. The
                // core ends the text stream above it; so do we.
                self.streams.remove(&None);
                deltas.push(Delta::ItemClose(ItemClose {
                    parent: None,
                    key: ItemKey::Anonymous("plan".into()),
                    shape: ItemShape::Todos(plan_entries(&update["entries"])),
                    status: ItemStatus::Completed,
                }));
            }
            "usage_update" => {
                if let Some(size) = update.get("size").and_then(Value::as_u64) {
                    self.context_window = Some(size);
                }
                if let Some(used) = update.get("used").and_then(Value::as_u64) {
                    self.context_used = Some(used);
                    if let Some(compaction) = &mut self.compaction {
                        compaction.tokens_after = Some(used);
                    }
                }
            }
            "session_info_update" => self.compacted(update, deltas),
            // Echoes the timeline has no use for.
            "current_mode_update" | "user_message_chunk" => {}
            _ => deltas.push(Delta::Unhandled(update.to_string())),
        }
    }

    /// opencode 2.0 says when it compacted the context, in `_meta["opencode/compaction"]`. One
    /// that qcc's own compact turn did not ask for is the agent's own doing.
    fn compacted(&mut self, update: &Value, deltas: &mut Vec<Delta>) {
        let Some(compaction) = update["_meta"].get("opencode/compaction") else { return };
        if self.compaction.is_some() || str_field(compaction, "status") != "completed" {
            return;
        }
        deltas.push(Delta::ContextCompacted(Compaction {
            automatic: str_field(compaction, "reason") != "manual",
            tokens_before: self.context_used,
            tokens_after: None,
        }));
    }

    /// The sub-agent's call an update belongs to, when a sub-agent sent it: named outright by
    /// Claude's ACP agent (`_meta.claudeCode.parentToolUseId`); for opencode's child session, the
    /// open sub-agent call of the session that started it, given the same description, or the
    /// oldest one with no session yet.
    fn parent_of(&mut self, update: &Value) -> Option<String> {
        if let Some(call) = update["_meta"]["claudeCode"]["parentToolUseId"].as_str() {
            return Some(call.to_owned());
        }
        let child = ChildSession::of(update)?;
        if let Some(call) = self.children.get(&child.id) {
            return Some(call.clone());
        }
        let started_in = Some(child.parent.as_str())
            .filter(|parent| !parent.is_empty() && Some(*parent) != self.session.as_deref());
        let taken: HashSet<&String> = self.children.values().collect();
        let call = self
            .tools
            .iter()
            .filter(|(id, tool)| {
                tool.subagent_kind().is_some()
                    && !taken.contains(id)
                    && tool.session.as_deref() == started_in
            })
            .min_by_key(|(_, tool)| (tool.description() != child.title, tool.order))
            .map(|(id, _)| id.clone())?;
        self.children.insert(child.id, call.clone());
        Some(call)
    }

    fn chunk(&mut self, stream: Stream, update: &Value, deltas: &mut Vec<Delta>) {
        let text = str_field(&update["content"], "text");
        if text.is_empty() {
            return;
        }
        let parent = self.parent_of(update);
        // A sub-agent's text with no call to put it under must not join the main agent's.
        if parent.is_none() && (ChildSession::of(update).is_some()) {
            return;
        }
        // The agent switches between thinking and answering without saying so.
        if let Some(previous) =
            self.streams.get(&parent).copied().filter(|previous| *previous != stream)
        {
            close_stream(previous, parent.as_deref(), deltas);
        }
        self.streams.insert(parent.clone(), stream);
        deltas.push(Delta::ItemTextDelta(TextDelta {
            parent: parent_key(parent.as_deref()),
            key: stream_key(stream, parent.as_deref()),
            channel: stream.channel(),
            text: text.to_owned(),
        }));
        if self.dialect.whole_messages {
            self.streams.remove(&parent);
            close_stream(stream, parent.as_deref(), deltas);
        }
    }

    /// The tool a call or a permission request is about, made when it is new.
    fn tool(&mut self, id: &str, update: &Value) -> &mut Tool {
        let parent = self.parent_of(update);
        let child = ChildSession::of(update);
        if !self.tools.contains_key(id) {
            if let Some(call) = parent.as_ref().and_then(|parent| self.tools.get_mut(parent)) {
                call.tool_uses += 1;
            }
            self.seen += 1;
            let tool = Tool {
                parent,
                session: child.as_ref().map(|child| child.id.clone()),
                order: self.seen,
                ..Tool::default()
            };
            self.tools.insert(id.to_owned(), tool);
        }
        let tool = self.tools.get_mut(id).expect("inserted above");
        tool.merge(update);
        if let Some(child) = &child {
            tool.title = child.strip(&tool.title);
        }
        tool
    }

    fn tool_update(&mut self, update: &Value, deltas: &mut Vec<Delta>) {
        let id = str_field(update, "toolCallId").to_owned();
        if id.is_empty() || self.closed.contains(&id) {
            return;
        }
        let refused = self.refused.contains(&id);
        let tool = self.tool(&id, update);
        let key = ItemKey::Provider(id.clone());
        let parent = tool.parent.clone();
        let status = match tool.status.as_str() {
            "completed" => Some(ItemStatus::Completed),
            "failed" if refused => Some(ItemStatus::Declined),
            "failed" => Some(ItemStatus::Failed),
            _ => None,
        };
        match status {
            Some(status) => {
                let shape = tool.shape();
                // What its sub-agent was saying ends with it.
                if let Some(stream) = self.streams.remove(&Some(id.clone())) {
                    close_stream(stream, Some(&id), deltas);
                }
                deltas.push(Delta::ItemClose(ItemClose {
                    parent: parent_key(parent.as_deref()),
                    key,
                    shape,
                    status,
                }));
                self.tools.remove(&id);
                self.closed.insert(id);
                return;
            }
            None if !tool.opened && tool.has_details() => {
                tool.opened = true;
                let shape = tool.shape();
                // The core ends the text stream above a tool call; so do we.
                self.streams.remove(&parent);
                deltas.push(Delta::ItemOpen(ItemOpen {
                    parent: parent_key(parent.as_deref()),
                    key,
                    shape,
                }));
            }
            None => {}
        }
        if let Some(tool) = self.tools.get_mut(&id).filter(|tool| tool.opened)
            && let Some(text) = tool.news()
        {
            deltas.push(Delta::ItemOutputDelta(OutputDelta { key: ItemKey::Provider(id), text }));
        }
    }

    fn permission(&mut self, id: Value, params: &Value, output: &mut Output) {
        if !self.turn_open {
            let cancelled = json!({"outcome": {"outcome": "cancelled"}});
            output.writes.push(self.peer.respond(&id, cancelled));
            return;
        }
        let mut call = params["toolCall"].clone();
        (self.dialect.tool_call)(&mut call, &self.cwd);
        let call = &call;
        let tool_id = str_field(call, "toolCallId").to_owned();
        // The request often knows more about the call than the updates so far did. A
        // sub-agent's request (opencode 2.0) comes in the main session, about its own call.
        let tool = self.tool(&tool_id, call);
        let parent = tool.parent.clone();
        if !tool.opened {
            tool.opened = true;
            let shape = tool.shape();
            self.streams.remove(&parent);
            output.deltas.push(Delta::ItemOpen(ItemOpen {
                parent: parent_key(parent.as_deref()),
                key: ItemKey::Provider(tool_id.clone()),
                shape,
            }));
        }
        let tool = &self.tools[&tool_id];
        let child = ChildSession::of(call);

        // Full answers for the user: whatever the agent's rules still ask about is allowed.
        let approved = self.mode == Some(PermissionMode::Full);
        let allow = ["allow_once", "allow_always"].iter().find_map(|kind| {
            params["options"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|offered| str_field(offered, "kind") == *kind)
                .map(|offered| str_field(offered, "optionId").to_owned())
        });
        if let (true, Some(option)) = (approved, allow) {
            let outcome = json!({"outcome": {"outcome": "selected", "optionId": option}});
            output.writes.push(self.peer.respond(&id, outcome));
            return;
        }
        // Read-only asks nobody: what needs permission is refused.
        if self.mode == Some(PermissionMode::ReadOnly) {
            let reject = params["options"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|offered| str_field(offered, "kind").starts_with("reject"));
            let outcome = match reject {
                Some(offered) => {
                    json!({"outcome": "selected", "optionId": str_field(offered, "optionId")})
                }
                None => json!({"outcome": "cancelled"}),
            };
            self.refused.insert(tool_id);
            output.writes.push(self.peer.respond(&id, json!({"outcome": outcome})));
            return;
        }

        let mut options = Vec::new();
        let mut rejecting = Vec::new();
        for offered in params["options"].as_array().into_iter().flatten() {
            let option_id = str_field(offered, "optionId").to_owned();
            let kind = match str_field(offered, "kind") {
                "allow_once" | "allow_always" => OptionKind::Allow,
                "reject_once" | "reject_always" => {
                    rejecting.push(option_id.clone());
                    OptionKind::Deny
                }
                _ => OptionKind::Other,
            };
            options.push(InteractionOption {
                id: option_id,
                label: str_field(offered, "name").to_owned(),
                kind,
            });
        }
        let request_id = id.to_string();
        output.deltas.push(Delta::InteractionRequest(InteractionAsk {
            request_id: request_id.clone(),
            item: Some(ItemKey::Provider(tool_id.clone())),
            request: InteractionRequest::Approval(ApprovalRequest {
                title: format!("Allow {}?", if tool.kind.is_empty() { "this" } else { &tool.kind }),
                detail: Some(str_field(call, "title"))
                    .filter(|title| !title.is_empty())
                    .map(|title| {
                        child.as_ref().map_or(title.to_owned(), |child| child.strip(title))
                    })
                    // A request that only names the call: what it is about is what it does.
                    .or_else(|| tool.subject()),
                options: options.clone(),
            }),
        }));
        let offered = options.into_iter().map(|option| option.id).collect();
        self.approvals.insert(request_id, Approval { id, tool: tool_id, rejecting, offered });
    }
}

fn close_stream(stream: Stream, parent: Option<&str>, deltas: &mut Vec<Delta>) {
    deltas.push(Delta::ItemTextClose(TextClose {
        parent: parent_key(parent),
        key: stream_key(stream, parent),
        channel: stream.channel(),
        text: None,
    }));
}

impl LineBridge for Bridge {
    fn on_line(&mut self, line: &str) -> Output {
        let mut output = Output::default();
        match self.peer.classify(line) {
            Incoming::Response { tag, result } => self.response(tag, result, &mut output),
            Incoming::Notification { method, params } => {
                if method == "session/update" {
                    let own = match (str_field(&params, "sessionId"), &self.session) {
                        ("", _) | (_, None) => true,
                        (id, Some(session)) => id == session,
                    };
                    self.update(&params["update"], own, &mut output.deltas);
                }
            }
            Incoming::Request { id, method, params } => {
                if method == "session/request_permission" {
                    self.permission(id, &params, &mut output);
                } else {
                    output.writes.push(self.peer.refuse(&id, &method));
                }
            }
            Incoming::Unknown(_) => {}
        }
        output
    }

    /// A prompt still waiting for the agent is lost with it, which is an error too.
    fn exited(&mut self, code: Option<i32>, stderr: Option<&str>) -> Vec<Delta> {
        let turn_open = std::mem::take(&mut self.turn_open);
        let error_if_idle = code != Some(0) || !self.waiting.is_empty();
        stdio::exited(self.agent, turn_open, error_if_idle, code, stderr)
    }
}

/// ACP's `availableCommands`: a name, a description and, for a command that takes input, a hint
/// of what it takes.
fn commands(listed: &Value) -> Vec<AgentCommand> {
    let mut seen = HashSet::new();
    listed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|command| {
            let name = command.get("name")?.as_str()?.trim_start_matches('/');
            if name.is_empty() || !seen.insert(name) {
                return None;
            }
            Some(AgentCommand {
                name: name.to_owned(),
                description: str_field(command, "description").to_owned(),
                argument_hint: command["input"]
                    .get("hint")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                source: None,
            })
        })
        .collect()
}

/// The values of a select option, whose choices may come in groups.
fn select_values(options: &Value) -> Vec<&str> {
    let mut values = Vec::new();
    for option in options.as_array().into_iter().flatten() {
        match option.get("options") {
            Some(group) => values.extend(select_values(group)),
            None => values.extend(option.get("value").and_then(Value::as_str)),
        }
    }
    values
}

/// A task list written by a tool rather than sent as a `plan` (opencode's `todowrite`): its
/// input's `todos`, entries like the plan's.
fn todos(input: &Value) -> Option<Vec<Todo>> {
    let todos = input.get("todos")?.as_array()?;
    todos
        .iter()
        .all(|todo| todo.get("content").is_some_and(Value::is_string))
        .then(|| plan_entries(&input["todos"]))
}

/// ACP's usage of a prompt. ACP counts the cache apart from the input, as qcc does; writes to it
/// count as cached input, as they do for Claude. Thought tokens are output: when the total says
/// they are not in `outputTokens` (opencode counts them apart), they are added to it.
fn prompt_usage(usage: &Value) -> TokenUsage {
    let tokens = |name: &str| usage.get(name).and_then(Value::as_u64);
    let cached = match (tokens("cachedReadTokens"), tokens("cachedWriteTokens")) {
        (None, None) => None,
        (read, write) => Some(read.unwrap_or(0) + write.unwrap_or(0)),
    };
    let input = tokens("inputTokens").unwrap_or(0);
    let output = tokens("outputTokens").unwrap_or(0);
    let counted = input + output + cached.unwrap_or(0);
    let thought = tokens("thoughtTokens").unwrap_or(0);
    let output = match tokens("totalTokens") {
        Some(total) if total >= counted + thought && thought > 0 => output + thought,
        _ => output,
    };
    TokenUsage { input_tokens: input, output_tokens: output, cached_input_tokens: cached }
}

/// The plan entries' priority is left out.
fn plan_entries(entries: &Value) -> Vec<Todo> {
    entries
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| Todo {
            text: str_field(entry, "content").to_owned(),
            status: match str_field(entry, "status") {
                "completed" => TodoStatus::Completed,
                "in_progress" => TodoStatus::InProgress,
                _ => TodoStatus::Pending,
            },
            active_form: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_keeps_the_lines_it_asked_for() {
        let mut tool = Tool::default();
        tool.merge(&json!({"kind": "read", "title": "a.rs", "status": "pending",
            "rawInput": {"filePath": "/work/a.rs", "offset": 10, "limit": 5}}));
        let ItemShape::FileRead(read) = tool.shape() else { panic!("expected a read") };
        assert_eq!(
            (read.path.as_str(), read.start_line, read.line_count),
            ("/work/a.rs", Some(10), Some(5))
        );
    }

    #[test]
    fn diffs_from_the_content_or_else_the_input() {
        let entry =
            json!({"type": "diff", "oldText": "one\ntwo\nthree\n", "newText": "one\n2\nthree\n"});
        assert_eq!(diff_of(&entry).as_deref(), Some("-two\n+2"));
        let created = json!({"type": "diff", "oldText": null, "newText": "ok"});
        assert_eq!(diff_of(&created).as_deref(), Some("+ok"));
        assert_eq!(diff_of(&json!({"type": "diff", "oldText": "same", "newText": "same"})), None);

        let mut write = Tool::default();
        write.merge(
            &json!({"kind": "edit", "status": "in_progress", "locations": [{"path": "/w/a"}],
            "rawInput": {"path": "a", "content": "hi\nthere"}}),
        );
        let ItemShape::FileChange(change) = write.shape() else { panic!("a file change") };
        assert_eq!((change.path.as_str(), change.diff.as_deref()), ("/w/a", Some("+hi\n+there")));
        // The agent's own diff wins once it comes.
        write.merge(&json!({"content": [{"type": "diff", "oldText": "", "newText": "hi"}]}));
        let ItemShape::FileChange(change) = write.shape() else { panic!("a file change") };
        assert_eq!(change.diff.as_deref(), Some("+hi"));
    }

    #[test]
    fn opencode_s_exit_note_and_sub_agent_tags_are_left_out() {
        let mut shell = Tool::default();
        shell.merge(&json!({"kind": "execute", "status": "completed",
            "rawInput": {"command": "ls x"},
            "content": [{"type": "content", "content": {"type": "text", "text": "no x\n"}},
                        {"type": "content", "content": {"type": "text", "text": "Exited with code 2"}}],
            "rawOutput": {"metadata": {"exit": 2}}}));
        let ItemShape::Command(command) = shell.shape() else { panic!("a command") };
        assert_eq!((command.output.as_deref(), command.exit_code), (Some("no x\n"), Some(2)));

        assert_eq!(
            subagent_report(
                "<subagent sessionID=\"ses_1\" state=\"completed\">\nDone.\n</subagent>"
            ),
            "Done."
        );
        assert_eq!(
            subagent_report(
                "<task id=\"ses_1\" state=\"completed\">\n<task_result>\nEmpty.\n</task_result>\n</task>"
            ),
            "Empty."
        );
        assert_eq!(subagent_report("plain"), "plain");
        assert_eq!(subagent_report("<tasks>x</tasks>"), "<tasks>x</tasks>");
    }

    #[test]
    fn a_task_for_a_sub_agent_is_a_sub_agent_s_call() {
        let mut tool = Tool::default();
        tool.merge(&json!({"kind": "think", "title": "Explore the repo", "status": "pending",
            "rawInput": {"description": "Explore the repo", "prompt": "Find X",
                         "subagent_type": "explore"}}));
        let ItemShape::Tool(ToolItem { subagent: Some(subagent), .. }) = tool.shape() else {
            panic!("expected a sub-agent's call");
        };
        assert_eq!(subagent.kind.as_deref(), Some("explore"));
        assert_eq!(subagent.prompt.as_deref(), Some("Find X"));
        assert_eq!(subagent.description, "Explore the repo");
    }

    fn config() -> Config {
        Config { agent: "agent", cwd: "/work".into(), ..Config::default() }
    }

    const INIT: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"resume":{}}}}}"#;
    const INIT_LOAD_ONLY: &str =
        r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{"loadSession":true}}}"#;
    const INIT_BARE: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{}}}"#;

    fn method(line: &str) -> String {
        let value: Value = serde_json::from_str(line).unwrap();
        value["method"].as_str().unwrap_or("response").to_owned()
    }

    fn methods(output: &Output) -> Vec<String> {
        output.writes.iter().map(|line| method(line)).collect()
    }

    fn chunk(kind: &str, text: &str) -> String {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"update": {
            "sessionUpdate": kind, "content": {"type": "text", "text": text}}}})
        .to_string()
    }

    /// A bridge with a ready session `s` and a running turn (prompt request id 3).
    fn running() -> Bridge {
        let (mut bridge, _) = Bridge::new(config());
        bridge.on_line(INIT);
        bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#);
        assert_eq!(bridge.prompt("go").deltas, [Delta::TurnOpen]);
        bridge
    }

    fn subagent_call(id: &str, description: &str, child: Option<Value>) -> String {
        let mut call = json!({"sessionUpdate": "tool_call_update", "toolCallId": id,
            "kind": "think", "title": "subagent", "status": "in_progress",
            "rawInput": {"agent": "general", "description": description, "prompt": "p"}});
        if let Some(child) = child {
            call["_meta"] = json!({"opencode/child-session": child});
        }
        update(call)
    }

    fn opened_parent(output: &Output) -> Option<ItemKey> {
        output.deltas.iter().find_map(|delta| match delta {
            Delta::ItemOpen(open) => open.parent.clone(),
            _ => None,
        })
    }

    #[test]
    fn sub_agents_steps_find_their_calls() {
        let mut bridge = running();
        bridge.on_line(&subagent_call("a1", "Look at A", None));
        bridge.on_line(&subagent_call("a2", "Look at B", None));
        let step = |id: &str, child: Value| {
            update(json!({"sessionUpdate": "tool_call", "toolCallId": id, "kind": "read",
                "title": format!("{}: read", child["title"].as_str().unwrap()), "status": "pending",
                "rawInput": {"path": "x"}, "_meta": {"opencode/child-session": child}}))
        };
        let child_b = json!({"id": "chB", "parentID": "s", "depth": 1, "title": "Look at B"});
        let child_a = json!({"id": "chA", "parentID": "s", "depth": 1, "title": "Look at A"});
        // By description, whichever starts first.
        let b = bridge.on_line(&step("chB:c1", child_b.clone()));
        assert_eq!(opened_parent(&b), Some(ItemKey::Provider("a2".into())));
        let a = bridge.on_line(&step("chA:c1", child_a.clone()));
        assert_eq!(opened_parent(&a), Some(ItemKey::Provider("a1".into())));
        assert_eq!(bridge.tools["chA:c1"].title, "read", "the description prefix goes");

        // A sub-agent's own sub-agent goes under the call its session made.
        bridge.on_line(&subagent_call("chA:c2", "Deeper", Some(child_a.clone())));
        let grandchild = json!({"id": "chG", "parentID": "chA", "depth": 2, "title": "Deeper"});
        let deep = bridge.on_line(&step("chG:c1", grandchild));
        assert_eq!(opened_parent(&deep), Some(ItemKey::Provider("chA:c2".into())));

        // A child nobody started is shown flat, and its text is left out.
        let stray = json!({"id": "chX", "parentID": "s", "depth": 1, "title": "?"});
        assert_eq!(opened_parent(&bridge.on_line(&step("chX:c1", stray.clone()))), None);
        let text = update(json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "hi"}, "_meta": {"opencode/child-session": stray}}));
        assert!(bridge.on_line(&text).deltas.is_empty());

        // Claude's ACP agent names the call outright.
        let named =
            update(json!({"sessionUpdate": "tool_call", "toolCallId": "t9", "kind": "read",
            "title": "read", "status": "pending", "rawInput": {"path": "y"},
            "_meta": {"claudeCode": {"parentToolUseId": "a1"}}}));
        assert_eq!(opened_parent(&bridge.on_line(&named)), Some(ItemKey::Provider("a1".into())));

        // The calls count their sub-agent's steps.
        assert_eq!(bridge.tools["a1"].tool_uses, 3);
        assert_eq!(bridge.tools["a2"].tool_uses, 1);
    }

    #[test]
    fn an_agent_that_forks_ends_each_turn_at_its_session_and_forks_it_whole() {
        const INIT_FORK: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{"sessionCapabilities":{"resume":{},"fork":{}}}}}"#;
        let point = |deltas: &[Delta]| {
            deltas.iter().find_map(|delta| match delta {
                Delta::TurnBoundary(boundary) => Some(boundary.point.clone()),
                _ => None,
            })
        };
        // Without `fork`, a turn has no point.
        let mut bridge = running();
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#);
        assert_eq!(point(&done.deltas), Some(None));

        let fork = || Config { resume: Some("old".into()), fork: true, ..config() };
        let (mut bridge, _) = Bridge::new(fork());
        let asked = bridge.on_line(INIT_FORK);
        assert_eq!(methods(&asked), ["session/fork"]);
        assert!(asked.writes[0].contains(r#""sessionId":"old""#), "{:?}", asked.writes);
        let forked = bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"new"}}"#);
        assert_eq!(forked.deltas, [Delta::SessionIdentity("new".into())]);
        bridge.prompt("go");
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#);
        assert_eq!(point(&done.deltas), Some(Some("new".into())));

        // An agent that cannot, or a fork it refuses, ends the session.
        let (mut bridge, _) = Bridge::new(fork());
        assert!(bridge.on_line(INIT).fatal);
        let (mut bridge, _) = Bridge::new(fork());
        bridge.on_line(INIT_FORK);
        let refused =
            bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32603,"message":"no"}}"#);
        assert!(refused.fatal && refused.writes.is_empty(), "{refused:?}");
    }

    #[test]
    fn a_prompt_waits_for_the_handshake() {
        let (mut bridge, handshake) = Bridge::new(Config { model: Some("m1".into()), ..config() });
        assert_eq!(methods(&handshake), ["initialize"]);
        // Nothing is sent and no turn opens before the agent has a session.
        assert_eq!(bridge.prompt("hello"), Output::default());
        assert_eq!(methods(&bridge.on_line(INIT)), ["session/new"]);

        // The prompt waits for the model too: it must not run on the agent's default.
        let ready = bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}"#);
        assert_eq!(methods(&ready), ["session/set_config_option"]);
        assert_eq!(ready.deltas, [Delta::SessionIdentity("s1".into())]);
        assert!(ready.writes[0].contains("\"value\":\"m1\""));

        // A model the agent does not know is a warning, not a failure.
        let refused = bridge.on_line(
            r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32602,"message":"model not found"}}"#,
        );
        assert_eq!(methods(&refused), ["session/prompt"]);
        assert_eq!(
            refused.deltas,
            [
                Delta::ProviderWarning("could not select the model: model not found".into()),
                Delta::TurnOpen
            ]
        );
        assert!(refused.writes[0].contains("\"sessionId\":\"s1\""));
    }

    fn params(line: &str) -> Value {
        serde_json::from_str::<Value>(line).unwrap()["params"].clone()
    }

    /// `configOptions` as opencode lists them once the model has effort levels.
    fn options_with_effort(current: &str) -> Value {
        json!([
            {"id": "model", "category": "model", "type": "select", "currentValue": "openai/gpt-5.4",
             "options": [{"value": "openai/gpt-5.4", "name": "GPT-5.4"}]},
            {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
             "currentValue": current,
             "options": [{"value": "none"}, {"value": "low"}, {"value": "high"}, {"value": "default"}]},
        ])
    }

    #[test]
    fn the_effort_is_set_after_the_model_and_before_the_prompt() {
        let (mut bridge, _) = Bridge::new(Config {
            model: Some("openai/gpt-5.4".into()),
            effort: Some("high".into()),
            ..config()
        });
        bridge.prompt("hello");
        bridge.on_line(INIT);
        // Before the model is set there is no effort option yet.
        let new = json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s", "configOptions": [
            {"id": "model", "category": "model", "type": "select", "currentValue": "opencode/big-pickle",
             "options": []}]}});
        let ready = bridge.on_line(&new.to_string());
        assert_eq!(methods(&ready), ["session/set_config_option"]);
        assert_eq!(params(&ready.writes[0])["configId"], "model");

        // The notification may come before the answer; the answer names the effort option.
        let notice = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s",
            "update": {"sessionUpdate": "config_option_update", "configOptions": options_with_effort("none")}}});
        assert_eq!(bridge.on_line(&notice.to_string()), Output::default());
        let model_set = json!({"jsonrpc": "2.0", "id": 3,
            "result": {"configOptions": options_with_effort("none")}});
        let model_set = bridge.on_line(&model_set.to_string());
        assert_eq!(methods(&model_set), ["session/set_config_option"]);
        assert_eq!(
            params(&model_set.writes[0]),
            json!({"sessionId": "s", "configId": "effort", "value": "high"})
        );
        assert!(model_set.deltas.is_empty(), "{:?}", model_set.deltas);

        let effort_set = json!({"jsonrpc": "2.0", "id": 4,
            "result": {"configOptions": options_with_effort("high")}});
        let effort_set = bridge.on_line(&effort_set.to_string());
        assert_eq!(methods(&effort_set), ["session/prompt"]);
        // What it runs is told once qcc is done choosing.
        let running =
            SessionModel { model: Some("openai/gpt-5.4".into()), effort: Some("high".into()) };
        assert_eq!(effort_set.deltas, [Delta::SessionModel(running), Delta::TurnOpen]);
    }

    #[test]
    fn an_effort_the_agent_does_not_offer_is_a_warning() {
        let start = |effort: &str| {
            let (mut bridge, _) = Bridge::new(Config { effort: Some(effort.into()), ..config() });
            bridge.prompt("hello");
            bridge.on_line(INIT);
            bridge
        };
        // No `thought_level` option at all: the prompt goes on the agent's own effort.
        let mut bridge = start("high");
        let ready = bridge
            .on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s","configOptions":[]}}"#);
        assert_eq!(methods(&ready), ["session/prompt"]);
        assert!(
            matches!(
                &ready.deltas[..],
                [Delta::SessionIdentity(_), Delta::ProviderWarning(w), Delta::TurnOpen]
                    if w.contains("no effort levels") && w.contains("high")
            ),
            "{:?}",
            ready.deltas
        );

        // An option without that level.
        let mut bridge = start("max");
        let new = json!({"jsonrpc": "2.0", "id": 2,
            "result": {"sessionId": "s", "configOptions": options_with_effort("none")}});
        let ready = bridge.on_line(&new.to_string());
        assert_eq!(methods(&ready), ["session/prompt"]);
        assert!(
            matches!(
                &ready.deltas[..],
                [Delta::SessionIdentity(_), Delta::ProviderWarning(w), Delta::SessionModel(_), Delta::TurnOpen]
                    if w.contains("max")
            ),
            "{:?}",
            ready.deltas
        );

        // The agent refusing the level is a warning too, and the prompt still goes.
        let mut bridge = start("low");
        let new = json!({"jsonrpc": "2.0", "id": 2,
            "result": {"sessionId": "s", "configOptions": options_with_effort("none")}});
        assert_eq!(methods(&bridge.on_line(&new.to_string())), ["session/set_config_option"]);
        let refused =
            bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32602,"message":"no"}}"#);
        assert_eq!(methods(&refused), ["session/prompt"]);
        // The session then runs the level it had.
        let running =
            SessionModel { model: Some("openai/gpt-5.4".into()), effort: Some("none".into()) };
        assert_eq!(
            refused.deltas,
            [
                Delta::ProviderWarning("could not set the effort: no".into()),
                Delta::SessionModel(running),
                Delta::TurnOpen
            ]
        );
    }

    #[test]
    fn a_resumed_or_forked_session_gets_its_effort_too() {
        const INIT_FORK: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{"sessionCapabilities":{"resume":{},"fork":{}}}}}"#;
        for fork in [false, true] {
            let (mut bridge, _) = Bridge::new(Config {
                resume: Some("old".into()),
                fork,
                effort: Some("low".into()),
                ..config()
            });
            bridge.on_line(INIT_FORK);
            let continued = json!({"jsonrpc": "2.0", "id": 2,
                "result": {"sessionId": "new", "configOptions": options_with_effort("high")}});
            let continued = bridge.on_line(&continued.to_string());
            assert_eq!(methods(&continued), ["session/set_config_option"], "fork: {fork}");
            let session = if fork { "new" } else { "old" };
            assert_eq!(
                params(&continued.writes[0]),
                json!({"sessionId": session, "configId": "effort", "value": "low"})
            );
            assert_eq!(bridge.prompt("hi"), Output::default(), "held until the effort is set");
            let set = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#);
            assert_eq!(methods(&set), ["session/prompt"]);
        }
    }

    #[test]
    fn grouped_choices_count_as_choices() {
        let grouped = json!([{"group": "g", "name": "G", "options": [{"value": "a"}, {"value": "b"}]},
                             {"value": "c"}]);
        assert_eq!(select_values(&grouped), ["a", "b", "c"]);
    }

    #[test]
    fn continuing_prefers_resume_then_load_then_a_new_session() {
        let resume = || Bridge::new(Config { resume: Some("old".into()), ..config() }).0;

        let mut bridge = resume();
        let request = bridge.on_line(INIT);
        assert_eq!(methods(&request), ["session/resume"]);
        assert!(request.writes[0].contains("\"sessionId\":\"old\""));
        // A resumed session is already known to the core: nothing to announce.
        assert_eq!(bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{}}"#), Output::default());
        assert_eq!(methods(&bridge.prompt("hi")), ["session/prompt"]);

        let mut bridge = resume();
        assert_eq!(methods(&bridge.on_line(INIT_LOAD_ONLY)), ["session/load"]);
        // `load` replays the conversation; none of it is new.
        assert_eq!(bridge.on_line(&chunk("agent_message_chunk", "old answer")), Output::default());
        bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{}}"#);
        bridge.prompt("hi");
        assert_eq!(bridge.on_line(&chunk("agent_message_chunk", "new")).deltas.len(), 1);

        let mut bridge = resume();
        let fallback = bridge.on_line(INIT_BARE);
        assert_eq!(methods(&fallback), ["session/new"]);
        assert!(matches!(fallback.deltas[..], [Delta::ProviderWarning(_)]));

        // The agent no longer has the session: say so and start over.
        let mut bridge = resume();
        bridge.on_line(INIT);
        let gone = bridge
            .on_line(r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32002,"message":"not found"}}"#);
        assert_eq!(methods(&gone), ["session/new"]);
        assert!(matches!(&gone.deltas[..], [Delta::ProviderWarning(w)] if w.contains("not found")));
        let fresh = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"sessionId":"new"}}"#);
        assert_eq!(fresh.deltas, [Delta::SessionIdentity("new".into())]);
    }

    #[test]
    fn mcp_servers_go_with_every_session_request() {
        let servers = vec![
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
        let docs = json!({"name": "docs", "command": "npx", "args": ["docs-mcp"],
                          "env": [{"name": "TOKEN", "value": "t"}]});
        let request = |line: &str| -> Value { serde_json::from_str(line).unwrap() };

        // An agent without HTTP support gets the stdio server and a warning.
        let (mut bridge, _) = Bridge::new(Config { mcp_servers: servers.clone(), ..config() });
        let new = bridge.on_line(INIT);
        assert_eq!(request(&new.writes[0])["params"]["mcpServers"], json!([docs]));
        assert!(matches!(&new.deltas[..], [Delta::ProviderWarning(w)] if w.contains("web")));

        // With the qcc CLI at hand, it reaches the HTTP one through the daemon.
        let mcp_stdio = McpStdioBridge {
            program: "/opt/qcc/qcc".into(),
            env: vec![("QCC_SOCKET".into(), "/run/qcc.sock".into())],
        };
        let config_with =
            Config { mcp_servers: servers.clone(), mcp_stdio: Some(mcp_stdio), ..config() };
        let (mut bridge, _) = Bridge::new(config_with);
        let new = bridge.on_line(INIT);
        let bridged = json!({"name": "web", "command": "/opt/qcc/qcc", "args": ["mcp", "connect", "web"],
                             "env": [{"name": "QCC_SOCKET", "value": "/run/qcc.sock"}]});
        assert_eq!(request(&new.writes[0])["params"]["mcpServers"], json!([docs, bridged]));
        assert!(new.deltas.is_empty());

        // One that takes HTTP gets both, on a resumed session too.
        let init = r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{"sessionCapabilities":{"resume":{}},"mcpCapabilities":{"http":true}}}}"#;
        let (mut bridge, _) =
            Bridge::new(Config { resume: Some("s".into()), mcp_servers: servers, ..config() });
        let resume = bridge.on_line(init);
        assert_eq!(method(&resume.writes[0]), "session/resume");
        assert_eq!(
            request(&resume.writes[0])["params"]["mcpServers"],
            json!([docs, {"type": "http", "name": "web", "url": "https://example.com/mcp",
                          "headers": [{"name": "Authorization", "value": "Bearer x"}]}])
        );
        assert!(resume.deltas.is_empty());
    }

    #[test]
    fn a_refused_handshake_ends_the_session() {
        let (mut bridge, _) = Bridge::new(config());
        bridge.prompt("hello");
        let refused = bridge.on_line(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"Authentication required"}}"#);
        assert!(refused.fatal);
        assert!(matches!(
            &refused.deltas[..],
            [Delta::ProviderError(e), Delta::SessionEnded(Some(_))] if e.contains("Authentication required")
        ));
    }

    #[test]
    fn thought_and_message_are_separate_items() {
        let mut bridge = running();
        let thought = bridge.on_line(&chunk("agent_thought_chunk", "hm"));
        assert!(
            matches!(&thought.deltas[..], [Delta::ItemTextDelta(d)] if d.channel == TextChannel::Reasoning)
        );
        let answer = bridge.on_line(&chunk("agent_message_chunk", "yes"));
        assert!(matches!(
            &answer.deltas[..],
            [Delta::ItemTextClose(c), Delta::ItemTextDelta(d)]
                if c.channel == TextChannel::Reasoning && d.channel == TextChannel::AgentMessage
        ));
        assert_eq!(bridge.on_line(&chunk("agent_message_chunk", "")), Output::default());
    }

    #[test]
    fn a_plan_is_a_task_list_snapshot_that_ends_the_text_above_it() {
        let mut bridge = running();
        bridge.on_line(&chunk("agent_message_chunk", "let me plan"));
        let plan = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"update": {
            "sessionUpdate": "plan", "entries": [
                {"content": "Read the code", "priority": "high", "status": "completed"},
                {"content": "Fix it", "priority": "medium", "status": "in_progress"},
                {"content": "Ship it", "priority": "low", "status": "pending"}]}}});
        let updated = bridge.on_line(&plan.to_string());
        assert_eq!(
            updated.deltas,
            [Delta::ItemClose(ItemClose {
                parent: None,
                key: ItemKey::Anonymous("plan".into()),
                shape: ItemShape::Todos(vec![
                    Todo {
                        text: "Read the code".into(),
                        status: TodoStatus::Completed,
                        active_form: None
                    },
                    Todo {
                        text: "Fix it".into(),
                        status: TodoStatus::InProgress,
                        active_form: None
                    },
                    Todo { text: "Ship it".into(), status: TodoStatus::Pending, active_form: None },
                ]),
                status: ItemStatus::Completed,
            })]
        );
        // The message goes on as a new stream, not as the end of the old one.
        let more = bridge.on_line(&chunk("agent_message_chunk", "done"));
        assert!(matches!(&more.deltas[..], [Delta::ItemTextDelta(_)]), "{:?}", more.deltas);
    }

    #[test]
    fn reads_and_writes_of_the_cache_are_cached_input() {
        let mut bridge = running();
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn","usage":{"inputTokens":5,"outputTokens":1,"cachedReadTokens":2,"cachedWriteTokens":3}}}"#);
        let Some(Delta::Usage(usage)) = done.deltas.first() else { panic!("{:?}", done.deltas) };
        let expected =
            TokenUsage { input_tokens: 5, output_tokens: 1, cached_input_tokens: Some(5) };
        assert_eq!((usage.total, usage.last), (expected, expected));
    }

    #[test]
    fn queued_prompts_run_one_at_a_time() {
        let mut bridge = running();
        assert_eq!(bridge.prompt("second"), Output::default(), "held while a prompt is in flight");
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn","usage":{"inputTokens":5,"outputTokens":1,"cachedReadTokens":2}}}"#);
        assert_eq!(methods(&done), ["session/prompt"]);
        assert!(matches!(
            &done.deltas[..],
            [Delta::Usage(_), Delta::TurnBoundary(b), Delta::TurnOpen]
                if b.status == TurnStatus::Completed
        ));
        let failed =
            bridge.on_line(r#"{"jsonrpc":"2.0","id":4,"result":{"stopReason":"max_tokens"}}"#);
        assert!(matches!(
            &failed.deltas[..],
            [Delta::TurnBoundary(b)] if b.status == TurnStatus::Failed
                && b.error.as_deref() == Some("the agent stopped: max_tokens")
        ));
    }

    #[test]
    fn cancel_settles_now_and_holds_the_next_prompt_until_the_agent_caught_up() {
        let mut bridge = running();
        let permission = bridge.on_line(r#"{"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{"toolCall":{"toolCallId":"t","kind":"execute","title":"rm -rf x"},"options":[{"optionId":"once","kind":"allow_once","name":"Allow"}]}}"#);
        assert!(matches!(
            &permission.deltas[..],
            [Delta::ItemOpen(_), Delta::InteractionRequest(_)]
        ));

        let cancel = bridge.interrupt();
        assert_eq!(methods(&cancel), ["session/cancel", "response"]);
        assert!(cancel.writes[1].contains("\"outcome\":\"cancelled\""));
        assert!(
            matches!(&cancel.deltas[..], [Delta::TurnBoundary(b)] if b.status == TurnStatus::Interrupted)
        );
        assert_eq!(bridge.interrupt(), Output::default());

        assert_eq!(bridge.prompt("next"), Output::default());
        assert_eq!(bridge.on_line(&chunk("agent_message_chunk", "late")), Output::default());
        let caught_up =
            bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"cancelled"}}"#);
        assert_eq!(methods(&caught_up), ["session/prompt"]);
        assert_eq!(caught_up.deltas, [Delta::TurnOpen]);
    }

    #[test]
    fn the_permission_mode_answers_for_the_user() {
        let ask = |kind: &str| {
            json!({"jsonrpc": "2.0", "id": 5, "method": "session/request_permission", "params": {
            "toolCall": {"toolCallId": "t", "kind": kind, "title": "x"},
            "options": [
                {"optionId": "always", "kind": "allow_always", "name": "Always"},
                {"optionId": "once", "kind": "allow_once", "name": "Once"},
                {"optionId": "no", "kind": "reject_once", "name": "No"},
            ]}})
            .to_string()
        };
        let with_mode = |mode| {
            let (mut bridge, _) = Bridge::new(Config { mode, ..config() });
            bridge.on_line(INIT);
            bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#);
            bridge.prompt("go");
            bridge
        };
        let answered = |output: &Output| {
            // Allowed once, never "always": a mode is not a standing rule in the agent.
            output.writes.len() == 1
                && output.writes[0].contains("\"optionId\":\"once\"")
                && !output.deltas.iter().any(|d| matches!(d, Delta::InteractionRequest(_)))
        };
        let asked = |output: &Output| {
            output.writes.is_empty()
                && output.deltas.iter().any(|d| matches!(d, Delta::InteractionRequest(_)))
        };

        assert!(answered(&with_mode(Some(PermissionMode::Full)).on_line(&ask("execute"))));
        assert!(answered(&with_mode(Some(PermissionMode::Full)).on_line(&ask("edit"))));
        for kind in ["edit", "execute"] {
            assert!(asked(&with_mode(Some(PermissionMode::Ask)).on_line(&ask(kind))));
            assert!(asked(&with_mode(None).on_line(&ask(kind))));
        }

        // The user's refusal goes back to the agent, and the call settles as declined.
        let mut bridge = with_mode(Some(PermissionMode::Ask));
        let request = bridge.on_line(&ask("edit"));
        let Some(Delta::InteractionRequest(interaction)) = request.deltas.last() else {
            panic!("{request:?}")
        };
        let refused = bridge
            .resolve(&interaction.request_id, &InteractionResolution::Selected("no".into()))
            .unwrap();
        assert!(refused.writes[0].contains("\"optionId\":\"no\""), "{refused:?}");
        let failed = bridge.on_line(&update(json!({"sessionUpdate": "tool_call_update",
            "toolCallId": "t", "status": "failed"})));
        assert!(
            matches!(
                &failed.deltas[..],
                [Delta::ItemClose(ItemClose { status: ItemStatus::Declined, .. })]
            ),
            "{failed:?}"
        );
    }

    #[test]
    fn a_todo_list_written_by_a_tool_is_a_task_list() {
        // opencode 1.19.4's `todowrite`, as recorded.
        let mut bridge = running();
        let pending = bridge.on_line(&update(json!({"sessionUpdate": "tool_call",
            "toolCallId": "c", "title": "todowrite", "kind": "other", "status": "pending",
            "locations": [], "rawInput": {}})));
        assert_eq!(pending.deltas, []);
        let todos = json!([
            {"content": "First task", "status": "in_progress", "priority": "medium"},
            {"content": "Second task", "status": "pending", "priority": "medium"}]);
        let expected = ItemShape::Todos(vec![
            Todo { text: "First task".into(), status: TodoStatus::InProgress, active_form: None },
            Todo { text: "Second task".into(), status: TodoStatus::Pending, active_form: None },
        ]);
        let running_ = bridge.on_line(&update(json!({"sessionUpdate": "tool_call_update",
            "toolCallId": "c", "status": "in_progress", "kind": "other", "title": "todowrite",
            "rawInput": {"todos": todos}})));
        assert!(matches!(&running_.deltas[..], [Delta::ItemOpen(open)] if open.shape == expected));
        let done = bridge.on_line(&update(json!({"sessionUpdate": "tool_call_update",
            "toolCallId": "c", "status": "completed", "title": "2 todos",
            "rawOutput": {"output": "[...]", "metadata": {"todos": todos}}})));
        assert_eq!(
            done.deltas,
            [Delta::ItemClose(ItemClose {
                parent: None,
                key: ItemKey::Provider("c".into()),
                shape: expected,
                status: ItemStatus::Completed,
            })]
        );
        // Other tools with a `todos` field of another shape stay tools.
        let mut tool = Tool::default();
        tool.merge(&json!({"kind": "other", "title": "x", "rawInput": {"todos": 3}}));
        assert!(matches!(tool.shape(), ItemShape::Tool(_)));
    }

    #[test]
    fn thought_tokens_counted_apart_from_the_output_are_output() {
        // opencode: the total has input, output, thoughts and the cache.
        let usage = json!({"inputTokens": 316, "outputTokens": 24, "thoughtTokens": 140,
            "totalTokens": 14816, "cachedReadTokens": 14336});
        assert_eq!(
            prompt_usage(&usage),
            TokenUsage { input_tokens: 316, output_tokens: 164, cached_input_tokens: Some(14336) }
        );
        // An agent whose output already holds its thoughts.
        let usage = json!({"inputTokens": 10, "outputTokens": 5, "thoughtTokens": 3,
            "totalTokens": 15});
        assert_eq!(prompt_usage(&usage).output_tokens, 5);
    }

    #[test]
    fn an_agent_that_reports_only_the_last_request_has_its_session_read() {
        let init = |version: &str| {
            json!({"jsonrpc": "2.0", "id": 1, "result": {"agentCapabilities": {},
                "agentInfo": {"name": "OpenCode", "version": version}}})
            .to_string()
        };
        let session = |version: &str| {
            let (mut bridge, _) =
                Bridge::new(Config { last_request_usage_before: Some(2), ..config() });
            bridge.on_line(&init(version));
            bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#);
            bridge.prompt("go");
            bridge
        };
        const DONE: &str = r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn","usage":{"inputTokens":400,"outputTokens":8,"totalTokens":13208,"cachedReadTokens":12800}}}"#;
        let step =
            TokenUsage { input_tokens: 400, output_tokens: 8, cached_input_tokens: Some(12800) };
        let usage = |deltas: &[Delta]| {
            deltas.iter().find_map(|delta| match delta {
                Delta::Usage(usage) => Some((usage.total, usage.last)),
                _ => None,
            })
        };

        // 2.x counts the turn: nothing to read.
        let mut new = session("2.0.32");
        assert_eq!(usage(&new.on_line(DONE).deltas), Some((step, step)));
        assert_eq!(new.take_usage_read(), None);

        // 1.x: the total waits for the session's own count.
        let mut old = session("1.19.4");
        assert_eq!(usage(&old.on_line(DONE).deltas), Some((NOTHING, step)));
        assert_eq!(old.take_usage_read().as_deref(), Some("s"));
        assert_eq!(old.take_usage_read(), None, "once per turn");
        let whole = TokenUsage {
            input_tokens: 13825,
            output_tokens: 151,
            cached_input_tokens: Some(25600),
        };
        assert_eq!(usage(&old.session_usage(Some(whole))), Some((whole, step)));
        // A read that failed counts the last request rather than nothing.
        let mut failed = session("1.19.4");
        failed.on_line(DONE);
        assert_eq!(usage(&failed.session_usage(None)), Some((step, step)));
    }

    #[test]
    fn after_each_turn_the_agent_is_asked_the_session_s_title() {
        const INIT_LIST: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{"sessionCapabilities":{"list":{}}}}}"#;
        let (mut bridge, _) =
            Bridge::new(Config { untitled_prefix: Some("New session - "), ..config() });
        bridge.on_line(INIT_LIST);
        bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#);
        bridge.prompt("go");
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#);
        assert_eq!(methods(&done), ["session/list"]);
        assert_eq!(params(&done.writes[0]), json!({"cwd": "/work"}));
        let listed = |id: u64, title: &str| {
            json!({"jsonrpc": "2.0", "id": id, "result": {"sessions": [
                {"sessionId": "other", "title": "Not this one"},
                {"sessionId": "s", "title": title}]}})
            .to_string()
        };
        // Not named yet: nothing to tell.
        assert_eq!(bridge.on_line(&listed(4, "New session - 2026-12-07T18:20:53.126Z")).deltas, []);

        bridge.prompt("more");
        bridge.on_line(r#"{"jsonrpc":"2.0","id":5,"result":{"stopReason":"end_turn"}}"#);
        let named = bridge.on_line(&listed(6, " What calc.py defines "));
        assert_eq!(named.deltas, [Delta::SessionTitle("What calc.py defines".into())]);
        // Told once; a title the agent sends itself counts the same.
        bridge.prompt("again");
        bridge.on_line(r#"{"jsonrpc":"2.0","id":7,"result":{"stopReason":"end_turn"}}"#);
        assert_eq!(bridge.on_line(&listed(8, "What calc.py defines")).deltas, []);
        let info = update(json!({"sessionUpdate": "session_info_update", "title": "Renamed"}));
        assert_eq!(bridge.on_line(&info).deltas, [Delta::SessionTitle("Renamed".into())]);

        // An agent that cannot list is not asked.
        let mut bridge = running();
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#);
        assert!(methods(&done).is_empty());
    }

    #[test]
    fn the_session_s_commands_are_told_whenever_they_come() {
        let (mut bridge, _) = Bridge::new(config());
        bridge.on_line(INIT);
        bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#);
        // Outside a turn, as opencode 2 sends them right after `session/new`.
        let listed = update(
            json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "init", "description": "guided AGENTS.md setup"},
            {"name": "review", "description": "review changes", "input": {"hint": "[commit|branch|pr]"}}]}),
        );
        let deltas = bridge.on_line(&listed).deltas;
        let command = |name: &str, description: &str, hint: Option<&str>| AgentCommand {
            name: name.into(),
            description: description.into(),
            argument_hint: hint.map(Into::into),
            source: None,
        };
        assert_eq!(
            deltas,
            [Delta::SessionCommands(vec![
                command("init", "guided AGENTS.md setup", None),
                command("review", "review changes", Some("[commit|branch|pr]")),
            ])]
        );
        // Another session's (a sub-agent's) are not this one's.
        let theirs = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "child",
            "update": {"sessionUpdate": "available_commands_update", "availableCommands": []}}});
        assert_eq!(bridge.on_line(&theirs.to_string()).deltas, []);
    }

    #[test]
    fn the_model_the_session_runs_is_told_and_followed() {
        let (mut bridge, _) = Bridge::new(config());
        bridge.on_line(INIT);
        // No model chosen: the agent's default, and its `default` effort, which it does not name.
        let new = json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s",
            "configOptions": options_with_effort("default")}});
        let ready = bridge.on_line(&new.to_string());
        let running = |model: &str, effort: Option<&str>| {
            Delta::SessionModel(SessionModel {
                model: Some(model.into()),
                effort: effort.map(Into::into),
            })
        };
        assert_eq!(
            ready.deltas,
            [Delta::SessionIdentity("s".into()), running("openai/gpt-5.4", None)]
        );
        // The same again is no news; a change the agent made is.
        let same = update(json!({"sessionUpdate": "config_option_update",
            "configOptions": options_with_effort("default")}));
        assert_eq!(bridge.on_line(&same).deltas, []);
        let changed = update(json!({"sessionUpdate": "config_option_update",
            "configOptions": options_with_effort("high")}));
        assert_eq!(bridge.on_line(&changed).deltas, [running("openai/gpt-5.4", Some("high"))]);
    }

    #[test]
    fn requests_we_do_not_serve_are_refused() {
        let mut bridge = running();
        let refused =
            bridge.on_line(r#"{"jsonrpc":"2.0","id":1,"method":"fs/write_text_file","params":{}}"#);
        assert!(refused.writes[0].contains("-32601"));
        assert!(refused.deltas.is_empty());
        assert!(bridge.resolve("nope", &InteractionResolution::Cancelled).is_err());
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

    fn prompt_of(output: &Output) -> Value {
        let line = output.writes.iter().find(|line| method(line) == "session/prompt").unwrap();
        serde_json::from_str::<Value>(line).unwrap()["params"]["prompt"].clone()
    }

    #[test]
    fn images_go_as_image_content_only_to_an_agent_that_takes_them() {
        let attachments = vec![
            attachment("shot.png", "image/png", Some(b"abc")),
            attachment("a.txt", "text/plain", None),
        ];
        let prompt =
            || Prompt { text: "look".into(), notes: Vec::new(), attachments: attachments.clone() };

        let (mut bridge, _) = Bridge::new(config());
        bridge.prompt_with(prompt());
        bridge.on_line(
            r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{"promptCapabilities":{"image":true}}}}"#,
        );
        let ready = bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#);
        let sent = prompt_of(&ready);
        assert_eq!(sent[0], json!({"type": "image", "mimeType": "image/png", "data": "YWJj"}));
        let text = sent[1]["text"].as_str().unwrap();
        assert!(
            text.contains("a.txt (text/plain, 3 bytes)") && !text.contains("shot.png"),
            "{text}"
        );

        // An agent that does not say it takes images is told where they are.
        let (mut bridge, _) = Bridge::new(config());
        bridge.prompt_with(prompt());
        bridge.on_line(INIT_BARE);
        let ready = bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#);
        let sent = prompt_of(&ready);
        assert_eq!(sent.as_array().unwrap().len(), 1);
        let text = sent[0]["text"].as_str().unwrap();
        assert!(
            text.contains("shot.png (image/png, 3 bytes): /data/attachments/shot.png"),
            "{text}"
        );
        assert!(text.ends_with("look"), "{text}");
    }

    #[test]
    fn a_command_goes_first_before_the_session_context() {
        let (mut bridge, _) =
            Bridge::new(Config { context: Some("qcc context".into()), ..config() });
        bridge.prompt_with(Prompt {
            text: "/review src".into(),
            notes: vec!["a note".into()],
            attachments: Vec::new(),
        });
        bridge.on_line(INIT_BARE);
        let sent =
            prompt_of(&bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#));
        let first = sent[0]["text"].as_str().unwrap();
        assert!(first.starts_with("/review src\n\n<qcc-notes>"), "{first}");
        assert_eq!(sent[1]["text"], "\n\nqcc context");
    }

    #[test]
    fn texts_joined_by_the_agent_keep_the_context_apart_from_the_message() {
        let (mut bridge, _) =
            Bridge::new(Config { context: Some("qcc context".into()), ..config() });
        bridge.prompt("ping");
        bridge.on_line(INIT_BARE);
        let sent =
            prompt_of(&bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#));
        let joined: String =
            sent.as_array().unwrap().iter().filter_map(|block| block["text"].as_str()).collect();
        assert_eq!(joined, "qcc context\n\nping");
        assert_eq!(sent[1]["text"], "ping", "the user's message stays as typed");
    }

    fn update(update: Value) -> String {
        json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": "s", "update": update}})
        .to_string()
    }

    fn context_usage(used: u64) -> String {
        update(json!({"sessionUpdate": "usage_update", "used": used, "size": 200_000,
            "cost": {"amount": 0, "currency": "USD"}}))
    }

    #[test]
    fn compacting_is_a_prompt_of_the_agent_s_command_that_reports_the_compaction() {
        let (mut bridge, _) = Bridge::new(Config {
            resume: Some("s".into()),
            compact_command: Some("/compact"),
            context: Some("qcc context".into()),
            ..config()
        });
        assert_eq!(bridge.compact(), Output::default(), "held until the session is up");
        bridge.on_line(INIT);
        let resumed = bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{}}"#);
        assert_eq!(prompt_of(&resumed), json!([{"type": "text", "text": "/compact"}]));
        assert_eq!(resumed.deltas, [Delta::TurnOpen]);

        bridge.on_line(&context_usage(14_547));
        bridge.on_line(&chunk("agent_message_chunk", "summary"));
        bridge.on_line(&context_usage(563));
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#);
        assert!(
            matches!(
                &done.deltas[..],
                [
                    Delta::ItemTextClose(_),
                    Delta::Usage(usage),
                    Delta::ContextCompacted(c),
                    Delta::TurnBoundary(b)
                ] if *c == Compaction { automatic: false, tokens_before: None, tokens_after: Some(563) }
                    && usage.context_used == Some(563)
                    && usage.total == NOTHING
                    && b.status == TurnStatus::Completed
            ),
            "{:?}",
            done.deltas
        );

        // The context was known this time; the user typed the command, with instructions.
        bridge.prompt("/compact keep the plan");
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":4,"result":{"stopReason":"end_turn"}}"#);
        assert!(!done.deltas.iter().any(|d| matches!(d, Delta::Usage(_))), "nothing changed");
        assert_eq!(
            done.deltas[0],
            Delta::ContextCompacted(Compaction {
                automatic: false,
                tokens_before: Some(563),
                tokens_after: None
            })
        );

        // A plain prompt, a failed or an interrupted compaction compacted nothing.
        bridge.prompt("hi");
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":5,"result":{"stopReason":"end_turn"}}"#);
        assert!(!done.deltas.iter().any(|d| matches!(d, Delta::ContextCompacted(_))));
        bridge.compact();
        let failed = bridge
            .on_line(r#"{"jsonrpc":"2.0","id":6,"error":{"code":-32603,"message":"no model"}}"#);
        assert!(
            matches!(&failed.deltas[..], [Delta::TurnBoundary(b)] if b.status == TurnStatus::Failed)
        );
        bridge.compact();
        let interrupted = bridge.interrupt();
        assert!(!interrupted.deltas.iter().any(|d| matches!(d, Delta::ContextCompacted(_))));
    }

    #[test]
    fn without_a_compact_command_compact_lookalikes_are_plain_prompts() {
        let mut bridge = running();
        bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#);
        bridge.prompt("/compact");
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":4,"result":{"stopReason":"end_turn"}}"#);
        assert!(matches!(&done.deltas[..], [Delta::TurnBoundary(_)]), "{:?}", done.deltas);
    }

    #[test]
    fn a_command_s_exit_code_and_output_come_from_its_raw_output() {
        let command = |raw_output: Value, content: Value| {
            let mut tool = Tool::default();
            tool.merge(&json!({"kind": "execute", "title": "false", "status": "pending",
                "rawInput": {"command": "false"}}));
            tool.merge(&json!({"status": "failed", "rawOutput": raw_output, "content": content}));
            let ItemShape::Command(command) = tool.shape() else { panic!("expected a command") };
            (command.output, command.exit_code)
        };
        // opencode's bash: the code in `metadata.exit`, and no content.
        assert_eq!(
            command(
                json!({"output": "hi\n", "metadata": {"output": "hi\n", "exit": 0, "truncated": false}}),
                Value::Null
            ),
            (Some("hi\n".into()), Some(0))
        );
        // Other names; content, when there is any, is the output.
        let content = json!([{"type": "content", "content": {"type": "text", "text": "boom"}}]);
        assert_eq!(
            command(json!({"output": "raw", "exitCode": 2}), content),
            (Some("boom".into()), Some(2))
        );
        assert_eq!(command(json!({"exit_code": 127}), json!([])), (None, Some(127)));
        assert_eq!(command(Value::Null, json!([])), (None, None));
    }

    fn table(models: &[(&str, ModelTraits)]) -> ModelTable {
        let table = ModelTable::default();
        table.borrow_mut().extend(models.iter().map(|(id, traits)| ((*id).to_owned(), *traits)));
        table
    }

    const INIT_IMAGES: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"agentCapabilities":{"promptCapabilities":{"image":true}}}}"#;

    #[test]
    fn a_model_that_cannot_look_at_images_is_told_where_they_are() {
        let models = table(&[
            ("opencode/big-pickle", ModelTraits { context_window: None, images: Some(false) }),
            ("openai/gpt-5.4", ModelTraits { context_window: None, images: Some(true) }),
        ]);
        let send = |model: &str| {
            let (mut bridge, _) = Bridge::new(Config { models: models.clone(), ..config() });
            bridge.prompt_with(Prompt {
                text: "look".into(),
                notes: Vec::new(),
                attachments: vec![attachment("shot.png", "image/png", Some(b"abc"))],
            });
            bridge.on_line(INIT_IMAGES);
            // The agent's default model, as its options name it.
            let new = json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s", "configOptions": [
                {"id": "model", "category": "model", "type": "select", "currentValue": model, "options": []}]}});
            prompt_of(&bridge.on_line(&new.to_string()))
        };
        let blind = send("opencode/big-pickle");
        assert_eq!(blind.as_array().unwrap().len(), 1, "{blind}");
        assert!(blind[0]["text"].as_str().unwrap().contains("/data/attachments/shot.png"));
        assert_eq!(send("openai/gpt-5.4")[0]["type"], "image");
        // A model the listing did not name goes by what the agent says.
        assert_eq!(send("other/model")[0]["type"], "image");
    }

    #[test]
    fn a_fresh_session_tells_its_model_s_context_window_before_any_turn() {
        let models = table(&[(
            "openai/gpt-5.4",
            ModelTraits { context_window: Some(400_000), images: None },
        )]);
        let window = |deltas: &[Delta]| {
            deltas.iter().find_map(|delta| match delta {
                Delta::Usage(usage) => Some((usage.model_context_window, usage.context_used)),
                _ => None,
            })
        };
        // The chosen model: known once the agent switched to it.
        let (mut bridge, _) = Bridge::new(Config {
            model: Some("openai/gpt-5.4".into()),
            models: models.clone(),
            ..config()
        });
        bridge.on_line(INIT);
        let new = bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#);
        assert_eq!(window(&new.deltas), None);
        let set = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#);
        assert_eq!(window(&set.deltas), Some((Some(400_000), None)));
        // It goes with the turn's usage too, until the agent says otherwise.
        bridge.prompt("hi");
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":4,"result":{"stopReason":"end_turn","usage":{"inputTokens":5,"outputTokens":1}}}"#);
        assert_eq!(window(&done.deltas), Some((Some(400_000), None)));
        bridge.prompt("again");
        bridge.on_line(&context_usage(900));
        let done = bridge.on_line(r#"{"jsonrpc":"2.0","id":5,"result":{"stopReason":"end_turn","usage":{"inputTokens":5,"outputTokens":1}}}"#);
        assert_eq!(window(&done.deltas), Some((Some(200_000), Some(900))));

        // A continued session has its context in the thread already: nothing to report.
        let (mut bridge, _) = Bridge::new(Config {
            model: Some("openai/gpt-5.4".into()),
            resume: Some("old".into()),
            models,
            ..config()
        });
        bridge.on_line(INIT);
        bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{}}"#);
        assert_eq!(window(&bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#).deltas), None);
    }

    #[test]
    fn session_mode_is_set_after_model_and_effort_and_before_the_prompt() {
        let options = json!([
            {"id": "model", "category": "model", "type": "select", "currentValue": "gemini-4-neon",
             "options": [{"value": "gemini-4-neon"}, {"value": "gemini-4-carbon"}]},
            {"id": "thought_level", "category": "thought_level", "type": "select",
             "currentValue": "high", "options": [{"value": "low"}, {"value": "high"}]},
            {"id": "mode", "category": "mode", "type": "select", "currentValue": "default",
             "options": [{"value": "default"}, {"value": "accept-edits"}, {"value": "plan"}]},
        ]);
        let (mut bridge, _) = Bridge::new(Config {
            model: Some("gemini-4-carbon".into()),
            effort: Some("low".into()),
            session_mode: Some("accept-edits"),
            ..config()
        });
        bridge.prompt("go");
        bridge.on_line(INIT);
        let ready = bridge.on_line(
            &json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s", "configOptions": options}})
                .to_string(),
        );
        assert_eq!(methods(&ready), ["session/set_config_option"]);
        assert_eq!(params(&ready.writes[0])["configId"], "model");

        let model_set = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#);
        assert_eq!(params(&model_set.writes[0])["configId"], "thought_level");

        let effort_set = bridge.on_line(r#"{"jsonrpc":"2.0","id":4,"result":{}}"#);
        assert_eq!(
            params(&effort_set.writes[0]),
            json!({"sessionId": "s", "configId": "mode", "value": "accept-edits"})
        );
        assert!(effort_set.deltas.is_empty(), "{:?}", effort_set.deltas);

        let mode_set = bridge.on_line(
            &json!({"jsonrpc": "2.0", "id": 5, "result": {"configOptions": [
                {"id": "model", "category": "model", "type": "select", "currentValue": "gemini-4-carbon"},
                {"id": "thought_level", "category": "thought_level", "type": "select", "currentValue": "low"},
                {"id": "mode", "category": "mode", "type": "select", "currentValue": "accept-edits"},
            ]}})
            .to_string(),
        );
        assert_eq!(methods(&mode_set), ["session/prompt"]);
        assert_eq!(
            mode_set.deltas,
            [
                Delta::SessionModel(SessionModel {
                    model: Some("gemini-4-carbon".into()),
                    effort: Some("low".into()),
                }),
                Delta::TurnOpen
            ]
        );
    }

    #[test]
    fn pascal_case_tool_inputs_shape_reads_edits_and_commands() {
        let mut read = Tool::default();
        read.merge(&json!({"kind": "read", "title": "File a.rs", "status": "completed",
            "rawInput": {"Path": "/work/a.rs", "StartLine": 10, "EndLine": 19}}));
        assert_eq!(
            read.shape(),
            ItemShape::FileRead(FileReadItem {
                path: "/work/a.rs".into(),
                start_line: Some(10),
                line_count: Some(10),
            })
        );

        let mut edit = Tool::default();
        edit.merge(&json!({"kind": "edit", "title": "File b.rs", "status": "pending",
            "rawInput": {"Path": "/work/b.rs", "Target": "old", "Replacement": "new"}}));
        assert_eq!(
            edit.shape(),
            ItemShape::FileChange(FileChangeItem {
                path: "/work/b.rs".into(),
                diff: Some("-old\n+new".into()),
            })
        );

        let mut cmd = Tool::default();
        cmd.merge(&json!({"kind": "execute", "title": "echo hi", "status": "completed",
            "rawInput": {"CommandLine": "echo hi", "Cwd": "/work"},
            "rawOutput": {"output": "hi\n", "exit_code": 0}}));
        assert_eq!(
            cmd.shape(),
            ItemShape::Command(CommandItem {
                command: "echo hi".into(),
                cwd: Some("/work".into()),
                output: Some("hi\n".into()),
                exit_code: Some(0),
            })
        );
    }

    #[test]
    fn session_mode_is_set_directly_when_model_and_effort_are_unset() {
        let options = json!([
            {"id": "mode", "category": "mode", "type": "select", "currentValue": "default",
             "options": [{"value": "default"}, {"value": "accept-edits"}]},
        ]);
        let (mut bridge, _) =
            Bridge::new(Config { session_mode: Some("accept-edits"), ..config() });
        bridge.prompt("go");
        bridge.on_line(INIT);
        let ready = bridge.on_line(
            &json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s", "configOptions": options}})
                .to_string(),
        );
        assert!(bridge.configuring);
        assert_eq!(methods(&ready), ["session/set_config_option"]);
        assert_eq!(
            params(&ready.writes[0]),
            json!({"sessionId": "s", "configId": "mode", "value": "accept-edits"})
        );
        assert_eq!(ready.deltas, [Delta::SessionIdentity("s".into())]);

        let mode_set = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#);
        assert!(!bridge.configuring);
        assert_eq!(methods(&mode_set), ["session/prompt"]);
        assert_eq!(mode_set.deltas, [Delta::TurnOpen]);
    }

    #[test]
    fn a_missing_unsupported_or_refused_session_mode_warns_and_still_prompts() {
        let start = |mode: &'static str| {
            let (mut bridge, _) = Bridge::new(Config { session_mode: Some(mode), ..config() });
            bridge.prompt("go");
            bridge.on_line(INIT);
            bridge
        };

        // Missing `mode` option.
        let mut bridge = start("accept-edits");
        let ready = bridge
            .on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s","configOptions":[]}}"#);
        assert!(!bridge.configuring);
        assert_eq!(methods(&ready), ["session/prompt"]);
        assert_eq!(
            ready.deltas,
            [
                Delta::SessionIdentity("s".into()),
                Delta::ProviderWarning(
                    "the agent offers no mode option; accept-edits is not applied".into()
                ),
                Delta::TurnOpen,
            ]
        );

        // `mode` option does not offer the requested value.
        let mut bridge = start("accept-edits");
        let options = json!([
            {"id": "mode", "category": "mode", "type": "select", "currentValue": "default",
             "options": [{"value": "default"}, {"value": "plan"}]},
        ]);
        let ready = bridge.on_line(
            &json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s", "configOptions": options}})
                .to_string(),
        );
        assert!(!bridge.configuring);
        assert_eq!(methods(&ready), ["session/prompt"]);
        assert_eq!(
            ready.deltas,
            [
                Delta::SessionIdentity("s".into()),
                Delta::ProviderWarning(
                    "the agent does not offer mode accept-edits; it keeps its own".into()
                ),
                Delta::TurnOpen,
            ]
        );

        // `Call::SetMode` returns an RPC error.
        let mut bridge = start("accept-edits");
        let options = json!([
            {"id": "mode", "category": "mode", "type": "select", "currentValue": "default",
             "options": [{"value": "default"}, {"value": "accept-edits"}]},
        ]);
        let ready = bridge.on_line(
            &json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s", "configOptions": options}})
                .to_string(),
        );
        assert!(bridge.configuring);
        assert_eq!(methods(&ready), ["session/set_config_option"]);
        let refused = bridge
            .on_line(r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32602,"message":"mode denied"}}"#);
        assert!(!bridge.configuring);
        assert_eq!(methods(&refused), ["session/prompt"]);
        assert_eq!(
            refused.deltas,
            [
                Delta::ProviderWarning("could not set the permission mode: mode denied".into()),
                Delta::TurnOpen,
            ]
        );
    }

    #[test]
    fn commands_deduplicates_leading_slashes_and_skips_empty_names() {
        let listed = json!([
            {"name": "/plan", "description": "first"},
            {"name": "plan", "description": "duplicate"},
            {"name": "", "description": "empty"},
            {"name": "/", "description": "slash only"},
            {"name": "///", "description": "slashes only"},
            {"name": "review", "description": "review changes"},
        ]);
        let parsed = commands(&listed);
        assert_eq!(
            parsed,
            vec![
                AgentCommand {
                    name: "plan".into(),
                    description: "first".into(),
                    argument_hint: None,
                    source: None,
                },
                AgentCommand {
                    name: "review".into(),
                    description: "review changes".into(),
                    argument_hint: None,
                    source: None,
                },
            ]
        );
    }

    #[test]
    fn reversed_start_end_lines_and_pascal_case_content_diff() {
        let mut read = Tool::default();
        read.merge(&json!({"kind": "read", "title": "File a.rs", "status": "completed",
            "rawInput": {"Path": "/work/a.rs", "StartLine": 20, "EndLine": 10}}));
        assert_eq!(
            read.shape(),
            ItemShape::FileRead(FileReadItem {
                path: "/work/a.rs".into(),
                start_line: Some(20),
                line_count: None,
            })
        );

        let mut write = Tool::default();
        write.merge(&json!({"kind": "edit", "title": "Write c.rs", "status": "pending",
            "rawInput": {"Path": "/work/c.rs", "Content": "line 1\nline 2"}}));
        assert_eq!(
            write.shape(),
            ItemShape::FileChange(FileChangeItem {
                path: "/work/c.rs".into(),
                diff: Some("+line 1\n+line 2".into()),
            })
        );
    }

    #[test]
    fn session_mode_skips_when_already_current_on_new_session_but_sends_on_resume() {
        let options = json!([
            {"id": "mode", "category": "mode", "type": "select", "currentValue": "default",
             "options": [{"value": "default"}, {"value": "accept-edits"}]},
        ]);

        // New session: already at `default`, so no `session/set_config_option` is sent.
        let (mut bridge, _) = Bridge::new(Config { session_mode: Some("default"), ..config() });
        bridge.prompt("go");
        bridge.on_line(INIT);
        let ready = bridge.on_line(
            &json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "s", "configOptions": options}})
                .to_string(),
        );
        assert!(!bridge.configuring);
        assert_eq!(methods(&ready), ["session/prompt"]);
        assert_eq!(ready.deltas, [Delta::SessionIdentity("s".into()), Delta::TurnOpen]);

        // Resumed session: still sends `session/set_config_option` even when `currentValue`
        // matches, because the resumed session may have been left in another mode.
        let (mut bridge, _) = Bridge::new(Config {
            resume: Some("old".into()),
            session_mode: Some("default"),
            ..config()
        });
        bridge.prompt("go");
        bridge.on_line(INIT);
        let resumed = bridge.on_line(
            &json!({"jsonrpc": "2.0", "id": 2, "result": {"configOptions": options}}).to_string(),
        );
        assert!(bridge.configuring);
        assert_eq!(methods(&resumed), ["session/set_config_option"]);
        assert_eq!(
            params(&resumed.writes[0]),
            json!({"sessionId": "old", "configId": "mode", "value": "default"})
        );
        let mode_set = bridge.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#);
        assert!(!bridge.configuring);
        assert_eq!(methods(&mode_set), ["session/prompt"]);
        assert_eq!(mode_set.deltas, [Delta::TurnOpen]);
    }

    #[test]
    fn what_a_command_adds_to_its_output_is_found_in_the_whole_of_it() {
        assert_eq!(appended("", "one\n"), "one\n");
        assert_eq!(appended("one\n", "one\ntwo\n"), "two\n");
        assert_eq!(appended("one\n", "one\n"), "");
        // Only the end is sent once it is long.
        let long: String = (0..400).map(|n| format!("line {n}\n")).collect();
        let slid = format!("...\n\n{}line 400\n", &long[500..]);
        assert_eq!(appended(&long, &slid), "line 400\n");
        // More came than it keeps: nothing to join it to.
        assert_eq!(appended("one\n", "nine\nten\n"), "nine\nten\n");
    }

    /// The `n`th line an output writes, as JSON.
    fn written(output: &Output, n: usize) -> Value {
        serde_json::from_str(&output.writes[n]).unwrap()
    }

    #[test]
    fn a_dead_mcp_server_is_left_out_and_the_session_still_starts() {
        let server = |name: &str| McpServer {
            name: name.into(),
            transport: McpTransport::Stdio(McpStdio {
                command: "/bin/mcp".into(),
                args: Vec::new(),
                env: Vec::new(),
            }),
        };
        let dialect = Dialect {
            mcp_failure: |error, server| error.contains(&format!("mcp({server})")),
            ..Dialect::PLAIN
        };
        let failed = |id: u64| {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "Internal error",
                   "data": {"details": "mcp(dead): no connection"}}})
            .to_string()
        };
        for resume in [None, Some("old".to_owned())] {
            let method = if resume.is_some() { "session/resume" } else { "session/new" };
            let (mut bridge, _) = Bridge::new(Config {
                mcp_servers: vec![server("dead"), server("live")],
                resume,
                dialect,
                ..config()
            });
            bridge.on_line(INIT);
            let retried = bridge.on_line(&failed(2));
            let request = written(&retried, 0);
            assert_eq!(request["method"], method);
            assert_eq!(request["params"]["mcpServers"].as_array().unwrap().len(), 1);
            assert_eq!(request["params"]["mcpServers"][0]["name"], "live");
            assert!(matches!(&retried.deltas[..], [Delta::ProviderWarning(w)]
                if w.contains("dead") && w.contains("no connection")));
        }

        // Any other failure ends the session, with what the agent said behind its message.
        let (mut bridge, _) = Bridge::new(Config { dialect, ..config() });
        bridge.on_line(INIT);
        let refused = bridge.on_line(&failed(2));
        assert!(refused.fatal);
        assert!(matches!(&refused.deltas[0], Delta::ProviderError(e)
            if e.ends_with("Internal error: mcp(dead): no connection")));
    }

    #[test]
    fn read_only_refuses_what_the_agent_asks_to_be_allowed() {
        let (mut bridge, _) =
            Bridge::new(Config { mode: Some(PermissionMode::ReadOnly), ..config() });
        bridge.on_line(INIT);
        bridge.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#);
        bridge.prompt("go");
        let asked = bridge.on_line(
            &json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission", "params": {
                "toolCall": {"toolCallId": "t", "kind": "execute", "title": "rm x"},
                "options": [{"optionId": "yes", "kind": "allow_once", "name": "Allow"},
                            {"optionId": "no", "kind": "reject_once", "name": "Reject"}]}})
            .to_string(),
        );
        assert_eq!(written(&asked, 0)["result"]["outcome"]["optionId"], "no");
        assert!(!asked.deltas.iter().any(|d| matches!(d, Delta::InteractionRequest(_))));
    }

    #[test]
    fn a_dialect_names_models_and_takes_whole_messages() {
        let dialect = Dialect {
            model_id: |value| value.replace('|', "/"),
            whole_messages: true,
            ..Dialect::PLAIN
        };
        let (mut bridge, _) = Bridge::new(Config {
            model: Some("p/b".into()),
            effort: Some("default".into()),
            dialect,
            ..config()
        });
        bridge.on_line(INIT);
        let options = |model: &str| {
            json!([
                {"id": "model", "category": "model", "type": "select", "currentValue": model,
                 "options": [{"group": "g", "options": [{"value": "p|a"}, {"value": "p|b"}]}]},
                {"id": "effort", "category": "thought_level", "type": "select", "currentValue": "",
                 "options": [{"value": ""}, {"value": "high"}]},
            ])
        };
        let response = |id: u64, result: Value| {
            json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
        };
        let ready = bridge
            .on_line(&response(2, json!({"sessionId": "s", "configOptions": options("p|a")})));
        assert_eq!(written(&ready, 0)["params"]["value"], "p|b");
        let model = bridge.on_line(&response(3, json!({"configOptions": options("p|b")})));
        assert_eq!(written(&model, 0)["params"]["value"], "");
        let effort = bridge.on_line(&response(4, json!({"configOptions": options("p|b")})));
        assert_eq!(
            effort.deltas,
            [Delta::SessionModel(SessionModel { model: Some("p/b".into()), effort: None })]
        );

        bridge.prompt("go");
        let said = bridge.on_line(&chunk("agent_message_chunk", "One."));
        assert!(matches!(&said.deltas[..], [Delta::ItemTextDelta(_), Delta::ItemTextClose(_)]));
    }
}
