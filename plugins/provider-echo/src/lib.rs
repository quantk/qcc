//! The smallest provider: it echoes prompts back.
//!
//! It doubles as the daemon's test provider, so a few prompts exercise the rest of the
//! plugin contract:
//!
//! | prompt               | behaviour                                                    |
//! | -------------------- | ------------------------------------------------------------ |
//! | anything else        | streams the prompt back word by word                         |
//! | `/slow <text>`       | streams one word per timer tick; can be interrupted          |
//! | `/tool <name>`       | a tool call that opens and closes; `server__tool` is MCP     |
//! | `/subagent <task>`   | a call that runs a sub-agent, which thinks, searches, runs a |
//! |                      | command and answers before the call returns                  |
//! | `/subagent-bg <ms> <task>` | a sub-agent in the background: the call returns and  |
//! |                      | the turn ends; it takes a step every `<ms>` and is waited on |
//! | `/ask <question>`    | asks the user a question and echoes the answer               |
//! | `/survey`            | asks three questions at once (one takes several options, one |
//! |                      | shows previews) and echoes the answers                       |
//! | `/approve <command>` | asks for approval of a command item (not in `auto`/`full`;  |
//! |                      | refused without asking in `read-only`)                       |
//! | `/exec <prog> <args>`| runs a process and streams its stdout                        |
//! | `/commands`          | runs made-up commands, one per further line of the prompt,   |
//! |                      | `<ms> <command> ::: <output>`: each stays open `<ms>`, then  |
//! |                      | closes with that output (`\n` in it is a line break)         |
//! | `/run <ms> <n> <command>` | runs a made-up command that prints `line 1` … `line   |
//! |                      | <n>`, one every `<ms>`, and is over with the last one        |
//! | `/run-bg <ms> <n> <command>` | the same in the background: the turn ends at     |
//! |                      | once and the command is waited on                            |
//! | `/serve <ms> <n> <command>` | as `/run-bg`, but nothing waits on it, as with a |
//! |                      | server left running; like the others it can be stopped,      |
//! |                      | unless the command has the word `stubborn` in it             |
//! | `/kv`                | counts invocations in the plugin's key-value store           |
//! | `/secret <NAME>`     | says how long the secret is, for the thread's project; only  |
//! |                      | names starting with `ECHO_` are allowed                      |
//! | `/card <text>`       | an item of the plugin's own kind, drawn by the plugin        |
//! | `/todo <a>; <b>`     | sets its task list: `[x] a` done, `[~] a` in progress, else  |
//! |                      | pending; `/todo` alone clears it                             |
//! | `/wake <secs> <text>`| ends the turn with a wakeup set: it waits on a timer, and    |
//! |                      | when that fires starts a turn of its own that says `<text>`  |
//! | `/wake-after <ms> <gap ms> <text>` | waits `<ms>` in the background, says that    |
//! |                      | the wait is over and starts the turn that says `<text>` only |
//! |                      | `<gap ms>` later, as Claude Code does; without `<text>` no   |
//! |                      | turn comes. With 0 `<ms>` the wait ends within its own turn  |
//! | `/fail <message>`    | the turn fails                                               |
//! | `/skills`            | says what the session was told (skills, project folders,     |
//! |                      | what plugins added)                                          |
//! | `/memory`            | says whether the session keeps its own memory                |
//! | `/mcp`               | lists the MCP servers the session was given                  |
//! | `/agent`             | says the model and effort the session was started with       |
//! | `/notes`             | says what qcc told it along with the message                 |
//! | `/attachments`       | lists the files attached to the message and how each came    |
//! | `/settings`          | lists the plugin's own settings as the daemon told them      |
//! | `/context`           | reports a made-up breakdown of its context window            |
//! | `/say <text>`        | answers with the text as it is, up to a line `---`; after a  |
//! |                      | line `===` comes the answer to the next message, whatever it |
//! |                      | is, also in a later session and in a fork; one that begins   |
//! |                      | with `/` is done as a command                                |
//! | `/limits <percent>`  | reports its account's 5-hour window spent that much (`42`)   |
//! | `/limit-hit <secs>`  | reports its 5-hour window exhausted, starting over in        |
//! |                      | `<secs>` seconds, and the turn fails with a usage-limit error |
//! | `/crash`             | the plugin traps                                             |
//! | `/linger <ms>`       | the session, once told to stop, takes `<ms>` to do so        |
//! | `/spin`              | a timer that restarts itself with no delay until interrupted |
//! | `/history`           | lists the prompts of the session's turns so far              |
//!
//! A message steered into a running `/slow` turn is appended to what it streams.
//!
//! It forks from any turn: a session's history (its prompts) is kept in kv under its
//! handle, and a turn's point is the number of turns so far. An MCP server whose command
//! or URL contains `fail` is reported failed, any other ready at once; servers can change
//! in a running session (`mcp-live`). Usage limits asked without a session: 5-hour 10%,
//! weekly 20%.
//!
//! With its `transcribe` setting on it also stands in for voice input (permission
//! `transcription`), so that it can be tried without a service or a model. Its recognizer
//! `whole` makes `heard <n> bytes of <mime>` of a recording, or the hint when one is given;
//! `live`, which has to be installed first, counts the bytes while they come. A recording
//! of an odd number of bytes fails when it ends.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use qcc_plugin_sdk::prelude::*;
use qcc_plugin_sdk::ui;

fn todos(spec: &str) -> Vec<Todo> {
    spec.split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (status, text) = if let Some(text) = entry.strip_prefix("[x]") {
                (TodoStatus::Completed, text)
            } else if let Some(text) = entry.strip_prefix("[~]") {
                (TodoStatus::InProgress, text)
            } else {
                (TodoStatus::Pending, entry)
            };
            Todo { text: text.trim().to_owned(), status, active_form: None }
        })
        .collect()
}

/// A kind is always `<plugin-id>/<name>`.
const CARD_KIND: &str = "provider-echo/card";
const PLAYGROUND_VIEW: &str = "playground";
/// A view that is a page of the plugin's web bundle instead of UI nodes.
const CANVAS_VIEW: &str = "canvas";

const SLOW_TICK_MS: u64 = 10;

#[derive(Default)]
struct Echo {
    sessions: HashMap<String, Session>,
    settings: Vec<(String, String)>,
    /// Whether the `live` recognizer was installed.
    live_installed: bool,
    /// Bytes heard so far, by recording.
    recordings: HashMap<u64, usize>,
}

fn mcp_line(server: &McpServer) -> String {
    match &server.transport {
        McpTransport::Stdio(stdio) => {
            format!("{} stdio {} {}", server.name, stdio.command, stdio.args.join(" "))
        }
        McpTransport::Http(http) => format!("{} http {}", server.name, http.url),
    }
}

fn mcp_status(server: &McpServer) -> McpStatus {
    let target = match &server.transport {
        McpTransport::Stdio(stdio) => &stdio.command,
        McpTransport::Http(http) => &http.url,
    };
    let failed = target.contains("fail");
    McpStatus {
        name: server.name.clone(),
        state: if failed { McpState::Failed } else { McpState::Ready },
        error: failed.then(|| format!("echo was told to fail {target}")),
    }
}

#[derive(Default)]
struct Session {
    input_tokens: u64,
    output_tokens: u64,
    turn: Option<Turn>,
    next_request: u64,
    mode: Option<PermissionMode>,
    skills: Option<String>,
    /// `session-start.native-memory`: echo pretends to have a memory it can turn off.
    native_memory: bool,
    linger: Duration,
    agent: String,
    mcp_servers: Vec<McpServer>,
    id: String,
    history: Vec<String>,
    prompt: Option<String>,
    wakeup: Option<Wakeup>,
    /// The wakeup is over, and the turn it starts opens with this timer.
    waking: Option<Waking>,
    /// A sub-agent in the background (`/subagent-bg`).
    background: Option<Background>,
    runs: Vec<Run>,
}

/// Set with `/wake`.
struct Wakeup {
    timer: u64,
    ms: u64,
    says: String,
    /// `/wake-after`: how long after the wait its turn opens.
    gap_ms: Option<u64>,
}

struct Waking {
    timer: u64,
    says: String,
}

/// A made-up command that prints as it goes (`/run`, `/run-bg`).
struct Run {
    timer: u64,
    tick_ms: u64,
    lines: u64,
    task: String,
    command: String,
    output: String,
    printed: u64,
    background: bool,
    /// `/serve`: echo does not come back when it ends.
    passive: bool,
}

/// A command with this word in it does not let itself be stopped.
const STUBBORN: &str = "stubborn";

impl Run {
    fn key(&self) -> ItemKey {
        ItemKey::Provider(self.task.clone())
    }

    fn close(self, status: ItemStatus, exit_code: Option<i32>) -> Delta {
        let key = self.key();
        let shape = ItemShape::Command(CommandItem {
            command: self.command,
            cwd: None,
            output: Some(self.output),
            exit_code,
        });
        Delta::ItemClose(ItemClose { key, shape, status, parent: None })
    }
}

struct Background {
    timer: u64,
    tick_ms: u64,
    /// The id of the call that runs it.
    call: String,
    task: String,
    steps: u32,
}

fn subagent_call(task: &str, wait: Option<String>, output: Option<String>) -> ItemShape {
    let reported = output.is_some();
    ItemShape::Tool(ToolItem {
        name: "Agent".into(),
        input: serde_json::json!({ "description": task, "prompt": task }).to_string(),
        output,
        mcp_server: None,
        skill: None,
        subagent: Some(Subagent {
            // Once it reported, it says what it spent, made up.
            tokens: reported.then_some(12_345),
            tool_uses: reported.then_some(2),
            duration_ms: reported.then_some(1_500),
            description: task.to_owned(),
            kind: Some("echo".into()),
            prompt: Some(format!("Do this: {task}")),
            wait,
        }),
    })
}

/// The `step`th step of a sub-agent under `call`, whole, or `None` past the last.
fn subagent_step(call: &str, task: &str, step: u32) -> Option<Vec<Delta>> {
    let parent = || Some(ItemKey::Provider(call.to_owned()));
    let key = |name: &str| ItemKey::Provider(format!("{call}-{name}"));
    let closed = |name: &str, shape: ItemShape| {
        vec![
            Delta::ItemOpen(ItemOpen { key: key(name), shape: shape.clone(), parent: parent() }),
            Delta::ItemClose(ItemClose {
                key: key(name),
                shape,
                status: ItemStatus::Completed,
                parent: parent(),
            }),
        ]
    };
    Some(match step {
        0 => vec![Delta::ItemTextClose(TextClose {
            key: ItemKey::Anonymous(format!("thinking:{call}")),
            channel: TextChannel::Reasoning,
            text: Some(format!("How to {task}?")),
            parent: parent(),
        })],
        1 => closed("search", ItemShape::Search(task.to_owned())),
        2 => closed("run", command_item(&format!("echo {task}"), Some(0))),
        3 => vec![Delta::ItemTextClose(TextClose {
            key: ItemKey::Anonymous(format!("assistant:{call}")),
            channel: TextChannel::AgentMessage,
            text: Some(format!("Did: {task}")),
            parent: parent(),
        })],
        _ => return None,
    })
}

fn history_key(session: &str) -> String {
    format!("history/{session}")
}

fn load_history(session: &str) -> Result<Vec<String>, String> {
    Ok(match kv::get(&history_key(session))? {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string())?,
        None => Vec::new(),
    })
}

/// Without the kv permission (a test that granted less) history is only lost on a
/// restart, which is not worth failing a turn over.
fn save_history(session: &str, history: &[String]) {
    let saved = serde_json::to_vec(history).unwrap_or_default();
    if let Err(error) = kv::put(&history_key(session), &saved) {
        log::warn(format!("the history of {session} is not kept: {error}"));
    }
}

impl Session {
    /// A turn boundary's point is the number of turns so far: where a fork from it starts.
    fn mark_points(&mut self, out: &mut [Delta]) {
        for delta in out {
            let Delta::TurnBoundary(boundary) = delta else { continue };
            if let Some(prompt) = self.prompt.take() {
                self.history.push(prompt);
                save_history(&self.id, &self.history);
            }
            boundary.point = Some(self.history.len().to_string());
        }
    }
}

enum Turn {
    Slow {
        words: VecDeque<String>,
        timer: u64,
    },
    /// Busy on timers alone: each one starts the next with no delay.
    Spin {
        timer: u64,
    },
    Asking {
        request_id: String,
    },
    Approving {
        request_id: String,
        command: String,
    },
    Exec {
        process: u64,
    },
    /// `/run`: the run of `Session::runs` that is not in the background.
    Running,
    /// `/commands`: the one open now is the front of `steps`.
    Commands {
        steps: VecDeque<FakeCommand>,
        key: ItemKey,
        timer: u64,
    },
}

struct FakeCommand {
    ms: u64,
    command: String,
    output: String,
}

/// `<ms> <command> ::: <output>`; a line that is not one is skipped.
fn fake_commands(text: &str) -> VecDeque<FakeCommand> {
    text.lines()
        .filter_map(|line| {
            let (ms, rest) = line.trim().split_once(char::is_whitespace)?;
            let (command, output) = rest.split_once(":::").unwrap_or((rest, ""));
            Some(FakeCommand {
                ms: ms.parse().ok()?,
                command: command.trim().to_owned(),
                output: output.trim().replace("\\n", "\n"),
            })
        })
        .collect()
}

fn assistant() -> ItemKey {
    ItemKey::Anonymous("assistant".into())
}

fn text(text: impl Into<String>) -> Delta {
    Delta::ItemTextDelta(TextDelta {
        parent: None,
        key: assistant(),
        channel: TextChannel::AgentMessage,
        text: text.into(),
    })
}

fn text_close() -> Delta {
    Delta::ItemTextClose(TextClose {
        parent: None,
        key: assistant(),
        channel: TextChannel::AgentMessage,
        text: None,
    })
}

fn completed() -> Delta {
    boundary(TurnStatus::Completed, None)
}

fn command_item(command: &str, exit_code: Option<i32>) -> ItemShape {
    ItemShape::Command(CommandItem {
        command: command.to_owned(),
        cwd: None,
        output: None,
        exit_code,
    })
}

fn words(text: &str) -> u64 {
    text.split_whitespace().count() as u64
}

impl Session {
    fn usage(&mut self, input: &str, output: &str) -> Delta {
        let last = TokenUsage {
            input_tokens: words(input),
            output_tokens: words(output),
            cached_input_tokens: None,
        };
        self.input_tokens += last.input_tokens;
        self.output_tokens += last.output_tokens;
        let total = TokenUsage {
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
            cached_input_tokens: None,
        };
        let context_used = Some(last.input_tokens);
        Delta::Usage(UsageSnapshot { total, last, model_context_window: None, context_used })
    }

    fn context(&self) -> ContextUsage {
        const WINDOW: u64 = 10_000;
        let messages = self.input_tokens + self.output_tokens;
        let category = |id: &str, name: &str, tokens: u64, kind: ContextKind| ContextCategory {
            id: id.into(),
            name: name.into(),
            tokens,
            kind,
        };
        let used = 1_000 + 500 + 200 + messages;
        ContextUsage {
            used,
            window: Some(WINDOW),
            estimated: false,
            categories: vec![
                category("system_prompt", "System prompt", 1_000, ContextKind::Used),
                category("system_tools", "System tools", 500, ContextKind::Used),
                category("skills", "Skills", 200, ContextKind::Used),
                category("messages", "Messages", messages, ContextKind::Used),
                category("autocompact_buffer", "Autocompact buffer", 1_000, ContextKind::Buffer),
                category(
                    "free_space",
                    "Free space",
                    WINDOW.saturating_sub(used + 1_000),
                    ContextKind::Free,
                ),
            ],
            entries: vec![ContextEntry {
                category: "skills".into(),
                name: "echo-demo".into(),
                tokens: 200,
            }],
        }
    }

    /// Everything it waits on now.
    fn waits(&self) -> Delta {
        let wait = |id: &str, kind, label: &str| AgentWait {
            id: id.to_owned(),
            kind,
            label: label.to_owned(),
            at: None,
            after_ms: None,
            every: None,
            can_stop: true,
            passive: false,
        };
        let wakeup = self.wakeup.iter().map(|wakeup| AgentWait {
            after_ms: Some(wakeup.ms),
            can_stop: false,
            ..wait("wakeup", WaitKind::Timer, &wakeup.says)
        });
        let agent = self
            .background
            .iter()
            .map(|agent| wait(&format!("wait-{}", agent.call), WaitKind::Agent, &agent.task));
        let runs = self.runs.iter().filter(|run| run.background).map(|run| AgentWait {
            passive: run.passive,
            ..wait(&run.task, WaitKind::Command, &run.command)
        });
        Delta::Waits(wakeup.chain(agent).chain(runs).collect())
    }

    /// The wakeup of `/wake-after` is over: its turn comes later, if at all.
    fn wait_over(&mut self) -> Result<Vec<Delta>, String> {
        if let Some(Wakeup { says, gap_ms: Some(gap), .. }) = self.wakeup.take()
            && !says.is_empty()
        {
            self.waking = Some(Waking { timer: timers::start(gap)?, says });
        }
        Ok(vec![self.waits()])
    }

    /// The next line of a made-up command, or its end.
    fn run_tick(&mut self, timer: u64) -> Option<Vec<Delta>> {
        let index = self.runs.iter().position(|run| run.timer == timer)?;
        let run = &mut self.runs[index];
        let mut out = Vec::new();
        if run.printed < run.lines {
            run.printed += 1;
            let line = format!("line {}\n", run.printed);
            run.output.push_str(&line);
            out.push(Delta::ItemOutputDelta(OutputDelta { key: run.key(), text: line }));
        }
        if run.printed < run.lines {
            match timers::start(run.tick_ms) {
                Ok(next) => run.timer = next,
                Err(error) => log::error(format!("the command hangs: {error}")),
            }
            return Some(out);
        }
        let run = self.runs.remove(index);
        let background = run.background;
        out.push(run.close(ItemStatus::Completed, Some(0)));
        if background {
            out.push(self.waits());
        } else {
            self.turn = None;
            out.push(completed());
            self.mark_points(&mut out);
        }
        Some(out)
    }

    /// The task ends as if killed; a turn that waited for it goes on to its end.
    fn stop_task(&mut self, task: &str) -> Result<Vec<Delta>, String> {
        if let Some(agent) =
            self.background.take_if(|agent| task.strip_prefix("wait-") == Some(&agent.call))
        {
            timers::cancel(agent.timer);
            return Ok(vec![self.waits()]);
        }
        let index = self
            .runs
            .iter()
            .position(|run| run.task == task)
            .ok_or_else(|| format!("no task {task:?} runs"))?;
        if self.runs[index].command.contains(STUBBORN) {
            return Ok(vec![Delta::TaskStopFailed(TaskStopFailure {
                id: task.to_owned(),
                message: "it is stubborn".into(),
            })]);
        }
        let run = self.runs.remove(index);
        timers::cancel(run.timer);
        let background = run.background;
        let mut out = vec![run.close(ItemStatus::Interrupted, None)];
        if background {
            out.push(self.waits());
        } else {
            self.turn = None;
            out.extend([text("The command was killed."), text_close(), completed()]);
            self.mark_points(&mut out);
        }
        Ok(out)
    }

    fn request_id(&mut self) -> String {
        self.next_request += 1;
        format!("echo-request-{}", self.next_request)
    }
}

/// Where the answer to the next message of a session is kept.
fn due_key(session: &str) -> String {
    format!("say/{session}")
}

fn describe_attachment(attachment: &Attachment) -> String {
    let how = match &attachment.data {
        Some(data) => format!("image, {} bytes inline", data.len()),
        None => "by path".to_owned(),
    };
    format!(
        "{} ({}, {} bytes) {how}: {}",
        attachment.name, attachment.mime, attachment.size, attachment.path
    )
}

impl Echo {
    fn run(
        &mut self,
        thread: &str,
        prompt: &str,
        notes: &[String],
        attachments: &[Attachment],
    ) -> Result<(), String> {
        let session = self.sessions.get_mut(thread).ok_or("the session was not started")?;
        if session.turn.is_some() {
            return Err("a turn is already running".into());
        }
        session.prompt = Some(prompt.to_owned());
        let mut out = vec![Delta::TurnOpen];
        let due = due_key(&session.id);
        let reply = kv::get(&due).ok().flatten();
        if reply.is_some() {
            kv::remove(&due)?;
        }
        let reply = reply.map(|reply| String::from_utf8_lossy(&reply).into_owned());
        let asked = reply.as_deref().filter(|reply| reply.starts_with('/')).unwrap_or(prompt);
        let (command, rest) = match asked.trim().split_once(char::is_whitespace) {
            Some((command, rest)) => (command, rest.trim()),
            None => (asked.trim(), ""),
        };
        if let Some(reply) = reply.as_ref().filter(|reply| !reply.starts_with('/')) {
            out.extend([text(reply.clone()), text_close(), session.usage(prompt, reply)]);
            out.push(completed());
            session.mark_points(&mut out);
            return deltas::emit(thread, &out);
        }
        match command {
            "/say" => {
                let said = rest.split("\n---").next().unwrap_or(rest).trim();
                let (reply, next) = said.split_once("\n===\n").unwrap_or((said, ""));
                if !next.is_empty() {
                    kv::put(&due, next.as_bytes())?;
                }
                out.push(text(reply.to_owned()));
                out.push(text_close());
                out.push(session.usage(prompt, reply));
                out.push(completed());
            }
            "/history" => {
                let reply = if session.history.is_empty() {
                    "no history".to_owned()
                } else {
                    let lines: Vec<String> = session
                        .history
                        .iter()
                        .enumerate()
                        .map(|(index, prompt)| format!("{}. {prompt}", index + 1))
                        .collect();
                    lines.join("\n")
                };
                out.push(text(reply.clone()));
                out.push(text_close());
                out.push(session.usage(prompt, &reply));
                out.push(completed());
            }
            "/slow" => {
                let words = rest.split_whitespace().map(str::to_owned).collect();
                let timer = timers::start(SLOW_TICK_MS)?;
                session.turn = Some(Turn::Slow { words, timer });
            }
            "/spin" => {
                let timer = timers::start(0)?;
                session.turn = Some(Turn::Spin { timer });
            }
            "/tool" => {
                let key = ItemKey::Provider(format!("call-{}", session.request_id()));
                let tool = |output: Option<String>| {
                    ItemShape::Tool(ToolItem {
                        subagent: None,
                        name: rest.to_owned(),
                        input: "{}".into(),
                        output,
                        // `/tool server__name` is a tool of an MCP server.
                        mcp_server: rest.split_once("__").map(|(server, _)| server.to_owned()),
                        skill: None,
                    })
                };
                out.push(text("Calling a tool."));
                out.push(Delta::ItemOpen(ItemOpen {
                    parent: None,
                    key: key.clone(),
                    shape: tool(None),
                }));
                out.push(Delta::ItemClose(ItemClose {
                    parent: None,
                    key,
                    shape: tool(Some(format!("{rest} ok"))),
                    status: ItemStatus::Completed,
                }));
                out.push(text("Done."));
                out.push(text_close());
                out.push(completed());
            }
            "/subagent" => {
                let call = format!("agent-{}", session.request_id());
                out.push(Delta::ItemOpen(ItemOpen {
                    key: ItemKey::Provider(call.clone()),
                    shape: subagent_call(rest, None, None),
                    parent: None,
                }));
                (0..).map_while(|step| subagent_step(&call, rest, step)).for_each(|steps| {
                    out.extend(steps);
                });
                out.push(Delta::ItemClose(ItemClose {
                    key: ItemKey::Provider(call),
                    shape: subagent_call(rest, None, Some(format!("Did: {rest}"))),
                    status: ItemStatus::Completed,
                    parent: None,
                }));
                out.push(text("The sub-agent is done."));
                out.push(text_close());
                out.push(completed());
            }
            "/subagent-bg" => {
                let (tick, task) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let tick_ms: u64 = tick.parse().map_err(|_| "/subagent-bg takes ms first")?;
                let task = task.trim().to_owned();
                let call = format!("agent-{}", session.request_id());
                let wait = format!("wait-{call}");
                out.push(Delta::ItemOpen(ItemOpen {
                    key: ItemKey::Provider(call.clone()),
                    shape: subagent_call(&task, None, None),
                    parent: None,
                }));
                out.push(Delta::ItemClose(ItemClose {
                    key: ItemKey::Provider(call.clone()),
                    shape: subagent_call(&task, Some(wait), None),
                    status: ItemStatus::Completed,
                    parent: None,
                }));
                if let Some(running) = session.background.take() {
                    timers::cancel(running.timer);
                }
                let timer = timers::start(tick_ms)?;
                session.background = Some(Background { timer, tick_ms, call, task, steps: 0 });
                out.push(session.waits());
                out.push(text("A sub-agent is at it in the background."));
                out.push(text_close());
                out.push(completed());
            }
            "/wake" => {
                let (seconds, said) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let seconds: u64 = seconds.parse().map_err(|_| "/wake takes seconds first")?;
                let said = match said.trim() {
                    "" => "woke up".to_owned(),
                    said => said.to_owned(),
                };
                if let Some(wakeup) = session.wakeup.take() {
                    timers::cancel(wakeup.timer);
                }
                let ms = seconds * 1000;
                let timer = timers::start(ms)?;
                session.wakeup = Some(Wakeup { timer, ms, says: said, gap_ms: None });
                out.push(session.waits());
                out.push(text(format!("Waking up in {seconds}s.")));
                out.push(text_close());
                out.push(completed());
            }
            "/wake-after" => {
                let mut words = rest.splitn(3, char::is_whitespace);
                let mut number = || words.next().and_then(|word| word.parse::<u64>().ok());
                let (Some(ms), Some(gap_ms)) = (number(), number()) else {
                    return Err("/wake-after takes two numbers of ms first".into());
                };
                let says = words.next().unwrap_or_default().trim().to_owned();
                if let Some(wakeup) = session.wakeup.take() {
                    timers::cancel(wakeup.timer);
                }
                let timer = timers::start(ms)?;
                session.wakeup = Some(Wakeup { timer, ms, says, gap_ms: Some(gap_ms) });
                out.push(session.waits());
                if ms == 0 {
                    timers::cancel(timer);
                    out.extend(session.wait_over()?);
                }
                out.push(text("Waiting for the build."));
                out.push(text_close());
                out.push(completed());
            }
            "/todo" => {
                let key = ItemKey::Provider(format!("todos-{}", session.request_id()));
                let shape = ItemShape::Todos(todos(rest));
                out.push(Delta::ItemOpen(ItemOpen {
                    parent: None,
                    key: key.clone(),
                    shape: shape.clone(),
                }));
                out.push(Delta::ItemClose(ItemClose {
                    parent: None,
                    key,
                    shape,
                    status: ItemStatus::Completed,
                }));
                out.push(completed());
            }
            "/card" => {
                let key = ItemKey::Provider(format!("card-{}", session.request_id()));
                let payload = serde_json::json!({ "title": "A card from echo", "body": rest });
                let shape = ItemShape::Extension(ExtensionItem {
                    kind: CARD_KIND.into(),
                    payload: payload.to_string(),
                });
                out.push(Delta::ItemOpen(ItemOpen {
                    parent: None,
                    key: key.clone(),
                    shape: shape.clone(),
                }));
                out.push(Delta::ItemClose(ItemClose {
                    parent: None,
                    key,
                    shape,
                    status: ItemStatus::Completed,
                }));
                out.push(completed());
            }
            "/ask" => {
                let request_id = session.request_id();
                out.push(Delta::InteractionRequest(InteractionAsk {
                    request_id: request_id.clone(),
                    item: None,
                    request: InteractionRequest::Questions(vec![Question {
                        header: None,
                        question: rest.to_owned(),
                        options: vec![choice("yes", "Yes", None), choice("no", "No", None)],
                        multi_select: false,
                        allow_text: true,
                    }]),
                }));
                session.turn = Some(Turn::Asking { request_id });
            }
            "/survey" => {
                let request_id = session.request_id();
                out.push(Delta::InteractionRequest(InteractionAsk {
                    request_id: request_id.clone(),
                    item: None,
                    request: InteractionRequest::Questions(survey()),
                }));
                session.turn = Some(Turn::Asking { request_id });
            }
            "/approve" if session.mode == Some(PermissionMode::ReadOnly) => {
                let key = ItemKey::Provider(session.request_id());
                out.push(Delta::ItemOpen(ItemOpen {
                    parent: None,
                    key: key.clone(),
                    shape: command_item(rest, None),
                }));
                out.push(Delta::ItemClose(ItemClose {
                    parent: None,
                    key,
                    shape: command_item(rest, None),
                    status: ItemStatus::Declined,
                }));
                out.push(completed());
            }
            "/approve"
                if matches!(session.mode, Some(PermissionMode::Auto | PermissionMode::Full)) =>
            {
                let key = ItemKey::Provider(session.request_id());
                out.push(Delta::ItemOpen(ItemOpen {
                    parent: None,
                    key: key.clone(),
                    shape: command_item(rest, None),
                }));
                out.push(Delta::ItemClose(ItemClose {
                    parent: None,
                    key,
                    shape: command_item(rest, Some(0)),
                    status: ItemStatus::Completed,
                }));
                out.push(completed());
            }
            "/approve" => {
                let request_id = session.request_id();
                let key = ItemKey::Provider(request_id.clone());
                out.push(Delta::ItemOpen(ItemOpen {
                    parent: None,
                    key: key.clone(),
                    shape: command_item(rest, None),
                }));
                out.push(Delta::InteractionRequest(InteractionAsk {
                    request_id: request_id.clone(),
                    item: Some(key),
                    request: InteractionRequest::Approval(ApprovalRequest {
                        title: "Run command?".into(),
                        detail: Some(rest.to_owned()),
                        options: vec![
                            option("allow", "Allow", OptionKind::Allow),
                            option("deny", "Deny", OptionKind::Deny),
                        ],
                    }),
                }));
                session.turn = Some(Turn::Approving { request_id, command: rest.to_owned() });
            }
            "/commands" => {
                let steps = fake_commands(rest);
                match steps.front() {
                    None => out.push(boundary(TurnStatus::Failed, Some("no commands".into()))),
                    Some(first) => {
                        let key = ItemKey::Provider(session.request_id());
                        out.push(Delta::ItemOpen(ItemOpen {
                            parent: None,
                            key: key.clone(),
                            shape: command_item(&first.command, None),
                        }));
                        let timer = timers::start(first.ms)?;
                        session.turn = Some(Turn::Commands { steps, key, timer });
                    }
                }
            }
            "/run" | "/run-bg" | "/serve" => {
                let background = command != "/run";
                let mut words = rest.splitn(3, char::is_whitespace);
                let mut number = || words.next().and_then(|word| word.parse::<u64>().ok());
                let (Some(tick_ms), Some(lines)) = (number(), number()) else {
                    return Err(format!("{command} takes ms and a number of lines first"));
                };
                let run = Run {
                    timer: timers::start(tick_ms)?,
                    tick_ms,
                    lines,
                    task: format!("run-{}", session.request_id()),
                    command: words.next().unwrap_or("run").to_owned(),
                    output: String::new(),
                    printed: 0,
                    background,
                    passive: command == "/serve",
                };
                let key = run.key();
                out.push(Delta::ItemOpen(ItemOpen {
                    parent: None,
                    key: key.clone(),
                    shape: command_item(&run.command, None),
                }));
                out.push(Delta::ItemTask(ItemTask {
                    key,
                    id: run.task.clone(),
                    background,
                    can_stop: true,
                }));
                session.runs.push(run);
                if background {
                    out.push(session.waits());
                    out.push(text("It runs in the background."));
                    out.push(text_close());
                    out.push(completed());
                } else {
                    session.turn = Some(Turn::Running);
                }
            }
            "/exec" => {
                let mut args = rest.split_whitespace().map(str::to_owned);
                let program = args.next().unwrap_or_default();
                let spawned = process::spawn(&process::SpawnOptions {
                    program,
                    args: args.collect(),
                    env: Vec::new(),
                    cwd: None,
                    // It stands in for an agent's session.
                    workload: Some(thread.to_owned()),
                });
                match spawned {
                    Ok(process) => {
                        process::close_stdin(process)?;
                        session.turn = Some(Turn::Exec { process });
                    }
                    Err(error) => out.push(boundary(TurnStatus::Failed, Some(error))),
                }
            }
            "/kv" => {
                let count = match kv::get("count")? {
                    Some(bytes) => String::from_utf8_lossy(&bytes).parse::<u64>().unwrap_or(0),
                    None => 0,
                } + 1;
                kv::put("count", count.to_string().as_bytes())?;
                let reply = format!("count {count}");
                out.push(text(reply.clone()));
                out.push(text_close());
                out.push(session.usage(prompt, &reply));
                out.push(completed());
            }
            "/secret" => match secrets::get(rest, Some(thread)) {
                // Only the length: the value must not reach the timeline.
                Ok(value) => {
                    let reply = match value {
                        Some(value) => format!("{rest}: {} characters", value.chars().count()),
                        None => format!("no secret {rest}"),
                    };
                    out.push(text(reply.clone()));
                    out.push(text_close());
                    out.push(session.usage(prompt, &reply));
                    out.push(completed());
                }
                Err(error) => out.push(boundary(TurnStatus::Failed, Some(error))),
            },
            "/fail" => out.push(boundary(TurnStatus::Failed, Some(rest.to_owned()))),
            "/mcp" => {
                let reply = if session.mcp_servers.is_empty() {
                    "no MCP servers".to_owned()
                } else {
                    session.mcp_servers.iter().map(mcp_line).collect::<Vec<_>>().join("\n")
                };
                out.push(text(reply.clone()));
                out.push(text_close());
                out.push(session.usage(prompt, &reply));
                out.push(completed());
            }
            "/crash" => panic!("echo provider was asked to crash"),
            "/linger" => {
                let ms: u64 = rest.trim().parse().map_err(|_| "/linger takes milliseconds")?;
                session.linger = Duration::from_millis(ms);
                out.push(completed());
            }
            "/settings" => {
                let reply = if self.settings.is_empty() {
                    "no settings".to_owned()
                } else {
                    let lines: Vec<String> =
                        self.settings.iter().map(|(id, value)| format!("{id}={value}")).collect();
                    lines.join("\n")
                };
                out.push(text(reply.clone()));
                out.push(text_close());
                out.push(session.usage(prompt, &reply));
                out.push(completed());
            }
            "/notes" => {
                let reply = if notes.is_empty() { "no notes".into() } else { notes.join("\n") };
                out.push(text(reply.clone()));
                out.push(text_close());
                out.push(session.usage(prompt, &reply));
                out.push(completed());
            }
            "/attachments" => {
                let reply = if attachments.is_empty() {
                    "no attachments".to_owned()
                } else {
                    let lines: Vec<String> = attachments.iter().map(describe_attachment).collect();
                    lines.join("\n")
                };
                out.push(text(reply.clone()));
                out.push(text_close());
                out.push(session.usage(prompt, &reply));
                out.push(completed());
            }
            "/agent" => {
                let reply = session.agent.clone();
                out.push(text(reply.clone()));
                out.push(text_close());
                out.push(session.usage(prompt, &reply));
                out.push(completed());
            }
            "/context" => {
                let reply = "context reported".to_owned();
                out.push(text(reply.clone()));
                out.push(text_close());
                out.push(session.usage(prompt, &reply));
                out.push(Delta::ContextUsage(session.context()));
                out.push(completed());
            }
            "/limits" => {
                let used = rest.trim().parse().unwrap_or(42);
                let reply = format!("limits reported: 5-hour {used}%");
                out.push(text(reply.clone()));
                out.push(text_close());
                out.push(session.usage(prompt, &reply));
                // Only the window the turn spent, as a real agent's rate-limit event does.
                let window = limit_window("five_hour", "5-hour", 300, used);
                let limits = RateLimits { plan: None, windows: vec![window], complete: false };
                out.push(Delta::RateLimits(limits));
                out.push(completed());
            }
            "/limit-hit" => {
                let secs = rest.split_whitespace().next().and_then(|secs| secs.parse().ok());
                let secs: u64 = secs.unwrap_or(60);
                let mut window = limit_window("five_hour", "5-hour", 300, 100);
                window.resets_at = Some(now_ms() + secs * 1_000);
                let limits = RateLimits { plan: None, windows: vec![window], complete: false };
                out.push(Delta::RateLimits(limits));
                out.push(boundary(TurnStatus::Failed, Some("usage limit reached".to_owned())));
            }
            "/memory" => {
                let state = if session.native_memory { "on" } else { "off" };
                let reply = format!("native memory {state}");
                out.push(text(reply.clone()));
                out.push(text_close());
                out.push(session.usage(prompt, &reply));
                out.push(completed());
            }
            "/skills" => {
                let reply = session.skills.clone().unwrap_or_else(|| "no skills".into());
                out.push(text(reply.clone()));
                out.push(text_close());
                out.push(session.usage(prompt, &reply));
                out.push(completed());
            }
            _ => {
                for (index, word) in prompt.split_whitespace().enumerate() {
                    out.push(text(if index == 0 { word.to_owned() } else { format!(" {word}") }));
                }
                out.push(text_close());
                out.push(session.usage(prompt, prompt));
                out.push(completed());
            }
        }
        session.mark_points(&mut out);
        deltas::emit(thread, &out)
    }

    fn interrupt_turn(&mut self, thread: &str) -> Result<(), String> {
        let Some(session) = self.sessions.get_mut(thread) else {
            return Ok(());
        };
        match session.turn.take() {
            None => return Ok(()),
            Some(
                Turn::Slow { timer, .. } | Turn::Spin { timer } | Turn::Commands { timer, .. },
            ) => timers::cancel(timer),
            Some(Turn::Exec { process }) => {
                // It may have exited already; its exit event then finds no turn.
                let _ = process::kill(process);
            }
            Some(Turn::Running) => {
                for run in session.runs.extract_if(.., |run| !run.background) {
                    timers::cancel(run.timer);
                }
            }
            Some(Turn::Asking { .. } | Turn::Approving { .. }) => {}
        }
        let mut out = [boundary(TurnStatus::Interrupted, None)];
        session.mark_points(&mut out);
        deltas::emit(thread, &out)
    }

    fn thread_of_process(&self, process: u64) -> Option<String> {
        self.sessions.iter().find_map(|(thread, session)| match session.turn {
            Some(Turn::Exec { process: running }) if running == process => Some(thread.clone()),
            _ => None,
        })
    }
}

impl Provider for Echo {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: "echo".into(),
            name: "Echo".into(),
            // A test agent has no mark: the app shows its initials.
            icon: None,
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
                read_native_memory: false,
                list_folders: false,
                live_output: true,
            },
            // Runs no program: always there.
            program: None,
        }
    }

    fn start(&mut self, start: SessionStart) -> Result<SessionStarted, String> {
        let (id, history) = match (&start.resume, &start.fork_at) {
            (Some(resume), Some(point)) => {
                let kept: usize =
                    point.parse().map_err(|_| format!("{point:?} is not a point of echo's"))?;
                let mut history = load_history(resume)?;
                if kept > history.len() {
                    return Err(format!("session {resume} has no turn {kept}"));
                }
                history.truncate(kept);
                let id = format!("echo-{}-fork-{kept}", start.thread);
                save_history(&id, &history);
                if let Some(reply) = kv::get(&due_key(resume)).ok().flatten() {
                    kv::put(&due_key(&id), &reply)?;
                }
                (id, history)
            }
            (None, Some(_)) => return Err("a fork needs the session it forks".into()),
            (Some(resume), None) => (resume.clone(), load_history(resume).unwrap_or_default()),
            (None, None) => {
                let id = format!("echo-{}", start.thread);
                save_history(&id, &[]);
                (id, Vec::new())
            }
        };
        let session = Session {
            id: id.clone(),
            history,
            mode: start.permission_mode,
            skills: session_context(&start),
            native_memory: start.native_memory,
            agent: format!(
                "model {}, effort {}",
                start.model.as_deref().unwrap_or("default"),
                start.effort.as_deref().unwrap_or("default")
            ),
            mcp_servers: start.mcp_servers.clone(),
            ..Session::default()
        };
        self.sessions.insert(start.thread.clone(), session);
        let mut reset = vec![Delta::SessionReset];
        reset.extend(start.mcp_servers.iter().map(|server| Delta::McpStatus(mcp_status(server))));
        deltas::emit(&start.thread, &reset)?;
        if let Some(prompt) = &start.prompt {
            self.run(&start.thread, prompt, &start.prompt_notes, &start.prompt_attachments)?;
        }
        Ok(SessionStarted { provider_session: Some(id) })
    }

    fn input(&mut self, input: ThreadInput) -> Result<(), String> {
        self.run(&input.thread, &input.text, &input.notes, &input.attachments)
    }

    fn compact(&mut self, thread: String) -> Result<(), String> {
        let session = self.sessions.get_mut(&thread).ok_or("the session was not started")?;
        if session.turn.is_some() {
            return Err("a turn is running".into());
        }
        let before = session.input_tokens + session.output_tokens;
        session.input_tokens = 0;
        session.output_tokens = 0;
        let compaction =
            Compaction { automatic: false, tokens_before: Some(before), tokens_after: Some(0) };
        let mut out = [Delta::TurnOpen, Delta::ContextCompacted(compaction), completed()];
        session.mark_points(&mut out);
        deltas::emit(&thread, &out)
    }

    fn set_mcp_servers(&mut self, update: McpServersUpdate) -> Result<(), String> {
        let session = self.sessions.get_mut(&update.thread).ok_or("the session was not started")?;
        let before = std::mem::replace(&mut session.mcp_servers, update.servers.clone());
        let removed = before
            .iter()
            .filter(|old| !update.servers.iter().any(|server| server.name == old.name))
            .map(|old| Delta::McpRemoved(old.name.clone()));
        let changed = update
            .servers
            .iter()
            .filter(|server| !before.contains(server))
            .map(|server| Delta::McpStatus(mcp_status(server)));
        let out: Vec<Delta> = removed.chain(changed).collect();
        if out.is_empty() { Ok(()) } else { deltas::emit(&update.thread, &out) }
    }

    fn steer(&mut self, input: ThreadInput) -> Result<(), String> {
        let session = self.sessions.get_mut(&input.thread).ok_or("the session was not started")?;
        match &mut session.turn {
            Some(Turn::Slow { words, .. }) => {
                words.extend(input.text.split_whitespace().map(str::to_owned));
                Ok(())
            }
            Some(_) => Err("this turn is waiting for an answer, not for more input".into()),
            None => Err("no turn is running".into()),
        }
    }

    fn interrupt(&mut self, thread: String) -> Result<(), String> {
        self.interrupt_turn(&thread)
    }

    fn stop_task(&mut self, stop: TaskStop) -> Result<(), String> {
        let session = self.sessions.get_mut(&stop.thread).ok_or("the session was not started")?;
        let out = session.stop_task(&stop.task)?;
        deltas::emit(&stop.thread, &out)
    }

    fn stop(&mut self, thread: String) -> Result<(), String> {
        self.interrupt_turn(&thread)?;
        if let Some(session) = self.sessions.remove(&thread) {
            std::thread::sleep(session.linger);
            // What it waited on goes with it.
            if let Some(waking) = session.waking {
                timers::cancel(waking.timer);
            }
            if let Some(wakeup) = session.wakeup {
                timers::cancel(wakeup.timer);
            }
            for run in session.runs {
                timers::cancel(run.timer);
            }
            if let Some(background) = session.background {
                timers::cancel(background.timer);
            }
            deltas::emit(&thread, &[Delta::SessionEnded(Some("stopped".into()))])?;
        }
        Ok(())
    }

    fn resolve_interaction(&mut self, answer: InteractionAnswer) -> Result<(), String> {
        let session = self.sessions.get_mut(&answer.thread).ok_or("the session was not started")?;
        let mut out = match session.turn.take() {
            Some(Turn::Asking { request_id }) if request_id == answer.request_id => {
                let reply = match &answer.resolution {
                    InteractionResolution::Selected(option) => format!("You chose {option}."),
                    InteractionResolution::Text(text) => format!("You said: {text}"),
                    InteractionResolution::Answers(answers) => echo_answers(answers),
                    InteractionResolution::Cancelled => "Never mind.".to_owned(),
                };
                vec![text(reply), text_close(), completed()]
            }
            Some(Turn::Approving { request_id, command }) if request_id == answer.request_id => {
                let allowed = matches!(&answer.resolution, InteractionResolution::Selected(id) if id == "allow");
                let (status, exit_code) = if allowed {
                    (ItemStatus::Completed, Some(0))
                } else {
                    (ItemStatus::Declined, None)
                };
                vec![
                    Delta::ItemClose(ItemClose {
                        parent: None,
                        key: ItemKey::Provider(request_id),
                        shape: command_item(&command, exit_code),
                        status,
                    }),
                    completed(),
                ]
            }
            other => {
                session.turn = other;
                return Err(format!("no interaction {:?} is pending", answer.request_id));
            }
        };
        session.mark_points(&mut out);
        deltas::emit(&answer.thread, &out)
    }

    fn models(&mut self) -> Result<Reply<Vec<ModelInfo>>, String> {
        let model = |id: &str, name: &str, is_default| ModelInfo {
            id: id.into(),
            name: name.into(),
            description: None,
            is_default,
            efforts: vec!["low".into(), "high".into()],
            default_effort: Some("low".into()),
        };
        Ok(Reply::Now(vec![model("echo-1", "Echo 1", true), model("echo-2", "Echo 2", false)]))
    }

    fn rate_limits(&mut self) -> Result<Reply<RateLimits>, String> {
        Ok(Reply::Now(RateLimits {
            plan: Some("echo".into()),
            windows: vec![
                limit_window("five_hour", "5-hour", 300, 10),
                limit_window("seven_day", "Weekly", 7 * 24 * 60, 20),
            ],
            complete: true,
        }))
    }

    fn commands(&mut self, cwd: Option<String>) -> Result<Reply<Vec<AgentCommand>>, String> {
        let builtin = |name: &str, description: &str, hint: Option<&str>| AgentCommand {
            name: name.into(),
            description: description.into(),
            argument_hint: hint.map(Into::into),
            source: Some("built-in".into()),
        };
        let mut commands = vec![
            builtin("slow", "Stream the text one word per tick", Some("<text>")),
            builtin("tool", "Make a tool call", Some("<name>")),
            builtin("ask", "Ask the user a question", Some("<question>")),
            builtin("fail", "Fail the turn", Some("<message>")),
            builtin("notes", "Say what qcc told it along with the message", None),
            builtin("skills", "Say what the session was told", None),
        ];
        if cwd.is_some() {
            commands.push(AgentCommand {
                name: "echo-project-command".into(),
                description: "A command of the project the thread works in".into(),
                argument_hint: None,
                source: Some("project".into()),
            });
        }
        Ok(Reply::Now(commands))
    }

    fn skills(&mut self, cwd: Option<String>) -> Result<Reply<Vec<AgentSkill>>, String> {
        let mut skills = vec![AgentSkill {
            name: "echo-own".into(),
            description: "A skill the agent finds by itself.".into(),
            source: Some("user".into()),
            path: Some("/echo/skills/echo-own/SKILL.md".into()),
            origin: SkillOrigin::Installed,
        }];
        if cwd.is_some() {
            skills.push(AgentSkill {
                name: "echo-project".into(),
                description: "A skill of the project the thread works in.".into(),
                source: Some("project".into()),
                path: Some(".agents/skills/echo-project/SKILL.md".into()),
                origin: SkillOrigin::Installed,
            });
        }
        Ok(Reply::Now(skills))
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

fn limit_window(id: &str, label: &str, minutes: u64, used: u32) -> LimitWindow {
    let now = now_ms();
    let status = match used {
        0..80 => LimitStatus::Allowed,
        80..100 => LimitStatus::Warning,
        _ => LimitStatus::Exceeded,
    };
    LimitWindow {
        id: id.into(),
        label: label.into(),
        scope: None,
        used_percent: used,
        resets_at: Some(now + minutes * 60_000),
        window_minutes: Some(minutes),
        status: Some(status),
    }
}

fn stored(key: &str) -> Result<String, String> {
    Ok(kv::get(key)?.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default())
}

impl Ui for Echo {
    fn views(&self) -> Vec<UiViewInfo> {
        vec![
            UiViewInfo {
                id: PLAYGROUND_VIEW.into(),
                title: "Echo".into(),
                placement: UiPlacement::ThreadTab,
                scope: UiScope::OwnThreads,
                web: None,
                icon: Some("flask-conical".into()),
            },
            UiViewInfo {
                id: CANVAS_VIEW.into(),
                title: "Echo canvas".into(),
                placement: UiPlacement::ThreadTab,
                scope: UiScope::OwnThreads,
                web: Some("index.html".into()),
                icon: Some("palette".into()),
            },
        ]
    }

    fn item_kinds(&self) -> Vec<String> {
        vec![CARD_KIND.into()]
    }

    fn render(&mut self, request: UiRender) -> Result<String, String> {
        if request.view != PLAYGROUND_VIEW {
            return Err(format!("unknown view {:?}", request.view));
        }
        let thread = request.thread.ok_or("this view belongs to a thread")?;
        let presses = stored(&format!("ui/presses/{thread}"))?;
        let note = stored(&format!("ui/note/{thread}"))?;
        let live = self.sessions.contains_key(&thread);
        let commands = [
            ("/slow <text>", "streams one word per tick; can be interrupted"),
            ("/tool <name>", "a tool call"),
            ("/ask <question>", "asks a question"),
            ("/survey", "asks three questions at once"),
            ("/approve <command>", "asks for approval"),
            ("/exec echo <args>", "runs a process"),
            ("/card <text>", "an item this plugin draws itself"),
            ("/fail <message>", "the turn fails"),
        ];
        let tree = ui::stack([
            ui::heading("Echo playground"),
            ui::text("This tab is drawn by the echo plugin from the app's UI nodes.")
                .tone(ui::Tone::Muted),
            ui::key_values([
                ("Session", if live { "attached" } else { "not attached" }.to_owned()),
                ("Presses", if presses.is_empty() { "0".to_owned() } else { presses }),
                ("Note", if note.is_empty() { "—".to_owned() } else { note }),
            ]),
            ui::row([
                ui::button("Press", "press").primary(),
                ui::button("Reset", "reset").danger(),
                ui::badge(if live { "live" } else { "idle" }).tone(if live {
                    ui::Tone::Success
                } else {
                    ui::Tone::Muted
                }),
            ]),
            ui::input("A note for this thread", "Save note", "note"),
            ui::divider(),
            ui::heading("Prompts it understands"),
            ui::table(
                ["Prompt", "What it does"],
                commands.map(|(prompt, effect)| vec![prompt.to_owned(), effect.to_owned()]),
            ),
        ]);
        Ok(tree.to_json())
    }

    fn action(&mut self, action: UiAction) -> Result<String, String> {
        let thread = action.thread.clone().ok_or("this view belongs to a thread")?;
        let presses = format!("ui/presses/{thread}");
        // The web page keeps its drawing in the plugin's store and reads it back.
        if action.view == CANVAS_VIEW {
            let strokes = format!("ui/strokes/{thread}");
            match action.action.as_str() {
                "load" => {}
                "save" => kv::put(&strokes, action.value.unwrap_or_default().as_bytes())?,
                "clear" => kv::remove(&strokes)?,
                other => return Err(format!("unknown action {other:?}")),
            }
            let saved = stored(&strokes)?;
            let strokes: serde_json::Value = serde_json::from_str(&saved).unwrap_or_default();
            return Ok(serde_json::json!({ "strokes": strokes }).to_string());
        }
        let note = format!("ui/note/{thread}");
        match action.action.as_str() {
            "press" => {
                let count = stored(&presses)?.parse::<u64>().unwrap_or(0) + 1;
                kv::put(&presses, count.to_string().as_bytes())?;
            }
            "reset" => {
                kv::remove(&presses)?;
                kv::remove(&note)?;
            }
            "note" => kv::put(&note, action.value.unwrap_or_default().trim().as_bytes())?,
            other => return Err(format!("unknown action {other:?}")),
        }
        self.render(UiRender { view: action.view, thread: action.thread })
    }

    fn render_item(&mut self, item: UiItem) -> Result<String, String> {
        if item.kind != CARD_KIND {
            return Err(format!("unknown item kind {:?}", item.kind));
        }
        let payload: serde_json::Value =
            serde_json::from_str(&item.payload).map_err(|error| error.to_string())?;
        let field = |name: &str| payload[name].as_str().unwrap_or_default().to_owned();
        Ok(ui::stack([
            ui::row([ui::heading(field("title")), ui::badge("card").tone(ui::Tone::Success)]),
            ui::text(field("body")),
        ])
        .to_json())
    }
}

impl Echo {
    fn transcribes(&self) -> bool {
        self.settings.iter().any(|(id, value)| id == "transcribe" && value == "true")
    }
}

impl Transcriber for Echo {
    fn recognizers(&mut self) -> Result<Reply<Vec<Recognizer>>, String> {
        if !self.transcribes() {
            return Ok(Reply::Now(Vec::new()));
        }
        let recognizer = |id: &str, live, size, state| Recognizer {
            id: id.into(),
            name: format!("Echo {id}"),
            description: "Counts the bytes".into(),
            place: RecognizerPlace::ThisComputer,
            live,
            size,
            state,
        };
        let live = if self.live_installed {
            RecognizerState::Ready
        } else {
            RecognizerState::NotInstalled(UnfinishedInstall { done: 0, error: None })
        };
        Ok(Reply::Now(vec![
            recognizer("whole", false, None, RecognizerState::Ready),
            recognizer("live", true, Some(1_000_000), live),
        ]))
    }

    fn transcribe(&mut self, request: TranscribeRequest) -> Result<Reply<String>, String> {
        Ok(Reply::Now(match request.hint {
            Some(hint) => hint,
            None => format!("heard {} bytes of {}", request.audio.len(), request.mime),
        }))
    }

    fn open(&mut self, open: OpenRecording) -> Result<(), String> {
        self.recordings.insert(open.recording, 0);
        Ok(())
    }

    fn audio(&mut self, audio: RecordingAudio) {
        let Some(heard) = self.recordings.get_mut(&audio.recording) else { return };
        let committed = if *heard > 0 { format!("heard {heard}") } else { String::new() };
        *heard += audio.pcm.len();
        let draft = format!("and {} more", audio.pcm.len());
        let stage = if *heard % 2 == 0 {
            LiveStage::Hearing
        } else {
            LiveStage::Stopped("Echo live stopped working".into())
        };
        let _ = transcription::live(audio.recording, &LiveText { committed, draft, stage });
    }

    fn finish(&mut self, recording: u64) -> Result<Reply<String>, String> {
        match self.recordings.remove(&recording) {
            Some(heard) if heard % 2 == 0 => Ok(Reply::Now(format!("heard {heard} bytes"))),
            _ => Err("Echo live stopped working".into()),
        }
    }

    fn cancel(&mut self, recording: u64) {
        self.recordings.remove(&recording);
    }

    fn install(&mut self, _recognizer: String) -> Result<Reply<()>, String> {
        self.live_installed = true;
        let _ = transcription::changed();
        Ok(Reply::Now(()))
    }

    fn uninstall(&mut self, _recognizer: String) -> Result<Reply<()>, String> {
        self.live_installed = false;
        let _ = transcription::changed();
        Ok(Reply::Now(()))
    }
}

impl Plugin for Echo {
    fn providers(&mut self) -> Vec<&mut dyn Provider> {
        vec![self]
    }

    fn transcriber(&mut self) -> Option<&mut dyn Transcriber> {
        Some(self)
    }

    /// One of each kind a client draws differently.
    fn settings(&self) -> Vec<SettingField> {
        let field = |id: &str, label: &str, kind, default: Option<&str>| SettingField {
            id: id.into(),
            label: label.into(),
            description: None,
            kind,
            default: default.map(str::to_owned),
        };
        vec![
            field("greeting", "Greeting", SettingKind::Text, Some("hello")),
            field("loud", "Loud", SettingKind::Flag, Some("false")),
            field("transcribe", "Voice input", SettingKind::Flag, Some("false")),
            field(
                "voice",
                "Voice",
                SettingKind::Choice(vec!["calm".into(), "cheery".into()]),
                None,
            ),
            field("agent", "Agent", SettingKind::Provider, None),
            field("model", "Model", SettingKind::Model("agent".into()), None),
            field("effort", "Effort", SettingKind::Effort(("agent".into(), "model".into())), None),
            field("mode", "Permissions", SettingKind::PermissionMode, None),
            field("token", "Token", SettingKind::Secret, Some("ECHO_TOKEN")),
            field(
                "servers",
                "Servers",
                SettingKind::Records(vec![
                    SettingColumn {
                        id: "url".into(),
                        label: "URL".into(),
                        kind: SettingColumnKind::Text,
                        default: None,
                    },
                    SettingColumn {
                        id: "token".into(),
                        label: "Token".into(),
                        kind: SettingColumnKind::Secret,
                        default: Some("ECHO_TOKEN".into()),
                    },
                ]),
                None,
            ),
        ]
    }

    fn on_settings(&mut self, values: Vec<(String, String)>) {
        self.settings = values;
    }

    fn skills(&self) -> Vec<SkillInfo> {
        vec![SkillInfo {
            name: "echo-demo".into(),
            description: "An example skill, offered only to threads that ask for it.".into(),
            body: "Say everything twice.".into(),
            on_request: true,
        }]
    }

    fn ui(&mut self) -> Option<&mut dyn Ui> {
        Some(self)
    }

    fn on_timer(&mut self, timer: u64) {
        let printed = self
            .sessions
            .iter_mut()
            .find_map(|(thread, session)| Some((thread, session.run_tick(timer)?)));
        if let Some((thread, out)) = printed {
            if let Err(error) = deltas::emit(thread, &out) {
                log::error(format!("emit failed: {error}"));
            }
            return;
        }
        if let Some((thread, session)) = self.sessions.iter_mut().find(|(_, session)| {
            session.background.as_ref().is_some_and(|background| background.timer == timer)
        }) {
            let background = session.background.as_mut().expect("found by its timer");
            let out = match subagent_step(&background.call, &background.task, background.steps) {
                Some(step) => {
                    background.steps += 1;
                    match timers::start(background.tick_ms) {
                        Ok(next) => background.timer = next,
                        Err(error) => log::error(format!("the sub-agent stops: {error}")),
                    }
                    step
                }
                None => {
                    session.background = None;
                    vec![session.waits()]
                }
            };
            if let Err(error) = deltas::emit(thread, &out) {
                log::error(format!("emit failed: {error}"));
            }
            return;
        }
        // A wakeup fired: the agent takes up work on its own, in a turn nobody asked for.
        if let Some((thread, session)) = self
            .sessions
            .iter_mut()
            .find(|(_, session)| session.wakeup.as_ref().is_some_and(|set| set.timer == timer))
        {
            let out = if session.wakeup.as_ref().is_some_and(|wakeup| wakeup.gap_ms.is_some()) {
                session.wait_over().unwrap_or_else(|error| {
                    log::error(format!("the wakeup is lost: {error}"));
                    vec![session.waits()]
                })
            } else {
                let said = session.wakeup.take().map(|wakeup| wakeup.says).unwrap_or_default();
                vec![session.waits(), Delta::TurnOpen, text(said), text_close(), completed()]
            };
            if let Err(error) = deltas::emit(thread, &out) {
                log::error(format!("emit failed: {error}"));
            }
            return;
        }
        if let Some((thread, session)) = self
            .sessions
            .iter_mut()
            .find(|(_, session)| session.waking.as_ref().is_some_and(|set| set.timer == timer))
        {
            let said = session.waking.take().map(|waking| waking.says).unwrap_or_default();
            let out = [Delta::TurnOpen, text(said), text_close(), completed()];
            if let Err(error) = deltas::emit(thread, &out) {
                log::error(format!("emit failed: {error}"));
            }
            return;
        }
        let Some((thread, session)) = self.sessions.iter_mut().find(|(_, session)| {
            matches!(
                &session.turn,
                Some(
                    Turn::Slow { timer: waiting, .. }
                        | Turn::Spin { timer: waiting }
                        | Turn::Commands { timer: waiting, .. }
                ) if *waiting == timer
            )
        }) else {
            return;
        };
        if matches!(session.turn, Some(Turn::Commands { .. })) {
            let Some(Turn::Commands { mut steps, key, .. }) = session.turn.take() else {
                return;
            };
            let mut out = Vec::new();
            if let Some(done) = steps.pop_front() {
                let mut shape = command_item(&done.command, Some(0));
                if let ItemShape::Command(item) = &mut shape {
                    item.output = Some(done.output);
                }
                out.push(Delta::ItemClose(ItemClose {
                    parent: None,
                    key,
                    shape,
                    status: ItemStatus::Completed,
                }));
            }
            let next = steps.front().map(|step| (step.ms, step.command.clone()));
            match next {
                Some((ms, command)) => {
                    let key = ItemKey::Provider(session.request_id());
                    out.push(Delta::ItemOpen(ItemOpen {
                        parent: None,
                        key: key.clone(),
                        shape: command_item(&command, None),
                    }));
                    match timers::start(ms) {
                        Ok(timer) => session.turn = Some(Turn::Commands { steps, key, timer }),
                        Err(error) => out.push(boundary(TurnStatus::Failed, Some(error))),
                    }
                }
                None => out.push(completed()),
            }
            session.mark_points(&mut out);
            if let Err(error) = deltas::emit(thread, &out) {
                log::error(format!("emit failed: {error}"));
            }
            return;
        }
        if let Some(Turn::Spin { timer }) = &mut session.turn {
            match timers::start(0) {
                Ok(next) => *timer = next,
                Err(error) => log::error(format!("cannot restart the spin: {error}")),
            }
            return;
        }
        let Some(Turn::Slow { words, timer }) = &mut session.turn else {
            return;
        };
        let mut out = Vec::new();
        match words.pop_front() {
            Some(word) => {
                out.push(text(format!("{word} ")));
                match timers::start(SLOW_TICK_MS) {
                    Ok(next) => *timer = next,
                    Err(error) => {
                        session.turn = None;
                        out.push(boundary(TurnStatus::Failed, Some(error)));
                    }
                }
            }
            None => {
                session.turn = None;
                out.push(text_close());
                out.push(completed());
            }
        }
        session.mark_points(&mut out);
        if let Err(error) = deltas::emit(thread, &out) {
            log::error(format!("emit failed: {error}"));
        }
    }

    fn on_process(&mut self, event: ProcessEvent) {
        let (process, out) = match event {
            ProcessEvent::Stdout { process, data } => {
                (process, vec![text(String::from_utf8_lossy(&data))])
            }
            ProcessEvent::Stderr { process, data } => {
                log::warn(format!("process {process}: {}", String::from_utf8_lossy(&data)));
                return;
            }
            ProcessEvent::Exit { process, code, out_of_memory } => {
                let end = match code {
                    _ if out_of_memory => boundary(
                        TurnStatus::Failed,
                        Some(format!("killed: {}", qcc_plugin_sdk::stdio::OUT_OF_MEMORY)),
                    ),
                    Some(0) => completed(),
                    Some(code) => boundary(TurnStatus::Failed, Some(format!("exit code {code}"))),
                    None => boundary(TurnStatus::Failed, Some("killed by a signal".into())),
                };
                (process, vec![text_close(), end])
            }
        };
        // Output of a process whose turn was interrupted belongs to nobody.
        let Some(thread) = self.thread_of_process(process) else {
            return;
        };
        let mut out = out;
        if matches!(out.last(), Some(Delta::TurnBoundary(_)))
            && let Some(session) = self.sessions.get_mut(&thread)
        {
            session.turn = None;
            session.mark_points(&mut out);
        }
        if let Err(error) = deltas::emit(&thread, &out) {
            log::error(format!("emit failed: {error}"));
        }
    }
}

qcc_plugin_sdk::export_plugin!(Echo);

fn choice(id: &str, label: &str, description: Option<&str>) -> QuestionOption {
    QuestionOption {
        id: id.to_owned(),
        label: label.to_owned(),
        description: description.map(str::to_owned),
        preview: None,
    }
}

fn survey() -> Vec<Question> {
    let layout = |id: &str, label: &str, description: &str, preview: &str| QuestionOption {
        preview: Some(preview.to_owned()),
        ..choice(id, label, Some(description))
    };
    vec![
        Question {
            header: Some("Language".into()),
            question: "Which language should the docs be in?".into(),
            options: vec![
                choice("en", "English", Some("The default for the project")),
                choice("ru", "Russian", Some("For the team's own notes")),
            ],
            multi_select: false,
            allow_text: true,
        },
        Question {
            header: Some("Checks".into()),
            question: "Which checks should run before a commit?".into(),
            options: vec![
                choice("fmt", "Format", Some("rustfmt and prettier")),
                choice("lint", "Lint", Some("clippy with warnings as errors")),
                choice("test", "Tests", Some("The whole workspace")),
            ],
            multi_select: true,
            allow_text: true,
        },
        Question {
            header: Some("Layout".into()),
            question: "How should the settings page be laid out?".into(),
            options: vec![
                layout(
                    "tabs",
                    "Tabs",
                    "One tab per section",
                    "[ General | Agents | Keys ]\n\n  Theme      ( ) Light (x) Dark\n  Font size  [ 13 ]",
                ),
                layout(
                    "list",
                    "One list",
                    "Every setting on one page",
                    "General\n  Theme      ( ) Light (x) Dark\nAgents\n  Default    [ claude-code ]",
                ),
            ],
            multi_select: false,
            allow_text: true,
        },
    ]
}

/// One line per question: the ids of the chosen options and the text, if any.
fn echo_answers(answers: &[QuestionAnswer]) -> String {
    let said = |answer: &QuestionAnswer| {
        let mut parts = answer.selected.clone();
        parts.extend(answer.text.clone());
        parts.join(", ")
    };
    match answers {
        [QuestionAnswer { selected, text: None }] if selected.len() == 1 => {
            format!("You chose {}.", selected[0])
        }
        [QuestionAnswer { selected, text: Some(text) }] if selected.is_empty() => {
            format!("You said: {text}")
        }
        answers => {
            let lines: Vec<String> = answers
                .iter()
                .enumerate()
                .map(|(at, answer)| format!("{}. {}", at + 1, said(answer)))
                .collect();
            format!("You answered:\n{}", lines.join("\n"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake_commands;

    #[test]
    fn fake_commands_are_read_one_a_line() {
        let steps = fake_commands(
            "1500 qcc thread spawn --prompt a ::: thr_1\nnot a step\n20 ls :::  a\\nb\n30 true",
        );
        let read: Vec<_> = steps
            .iter()
            .map(|step| (step.ms, step.command.as_str(), step.output.as_str()))
            .collect();
        assert_eq!(
            read,
            [(1500, "qcc thread spawn --prompt a", "thr_1"), (20, "ls", "a\nb"), (30, "true", "")]
        );
    }
}
