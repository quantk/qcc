//! What commands and monitors print while they run.
//!
//! Claude Code does not say it on its stream. It has each command write to a file and says
//! which task the command is, as recorded with 2.1.355:
//!
//! * `system`/`task_started {task_id, tool_use_id, is_backgrounded}` comes at once for a
//!   command or a monitor in the background and some 3 seconds in for any other command.
//! * The file is `<temp>/claude-<uid>/<cwd>/<session>/tasks/<task>.output`, `<cwd>` being the
//!   working directory with `-` for everything but letters and digits. It has the output from
//!   the start. A background command's result also names it (`backgroundOutputPath`). A
//!   sub-agent's is a link to its transcript, which is not followed here.
//! * At the end a line is added to the file, `[exited with code 0]` or `[killed]`, up to some
//!   100 ms after `task_notification {task_id, status, summary}` told the end: `completed`,
//!   `failed` or `stopped`.
//! * The result of a command in the background says `backgroundTaskId`, a monitor's `taskId`:
//!   the call is over for the agent, while what it started goes on.

use std::collections::BTreeMap;

use qcc_plugin_sdk::json::str_field;
use qcc_plugin_sdk::types::{
    Delta, ItemClose, ItemKey, ItemShape, ItemStatus, ItemTask, OutputDelta,
};
use serde_json::Value;

const POLL_MS: u64 = 300;
/// While nothing has been printed for a while, as by a server left running.
const QUIET_POLL_MS: u64 = 1000;
const QUIET_AFTER_POLLS: u32 = 60;
const CHUNK_BYTES: u32 = 128 * 1024;
/// Further behind than this, only the end is read.
const FAR_BEHIND_BYTES: u64 = 512 * 1024;
const CATCH_UP_BYTES: u64 = 64 * 1024;
/// How many polls the last line of a file is waited for once its command ended.
const LAST_LINE_POLLS: u32 = 4;

pub struct Chunk {
    pub text: String,
    pub next: u64,
    pub size: u64,
}

/// Where the output files are read from.
pub trait OutputSource {
    /// `None` when the file is not there or may not be read.
    fn read(&mut self, path: &str, offset: u64, max_bytes: u32) -> Option<Chunk>;
}

/// A call as it was made, for closing its item with the same shape.
#[derive(Debug, Clone)]
pub struct Call {
    pub id: String,
    pub parent: Option<String>,
    pub name: String,
    pub input: Value,
}

struct Ending {
    status: ItemStatus,
    exit_code: Option<i32>,
    polls: u32,
}

struct Running {
    call: Call,
    /// Where its output may be, likeliest first; one that was there is kept alone.
    paths: Vec<String>,
    found: bool,
    offset: u64,
    /// The last line, held back while it may be the one Claude Code adds at the end.
    held: String,
    /// The call returned and the command goes on: what its result said.
    background: Option<String>,
    ending: Option<Ending>,
}

/// The commands and monitors with a task, by its id.
#[derive(Default)]
pub struct Outputs {
    cwd: String,
    session: String,
    running: BTreeMap<String, Running>,
    quiet_polls: u32,
}

/// How a finished item is shown: its call, exit code and, if its output could not be
/// followed, what there is to say instead.
pub type Closing<'a> = &'a dyn Fn(&Call, Option<i32>, Option<String>) -> ItemShape;

impl Outputs {
    pub fn on_init(&mut self, message: &Value) {
        // The files stay where the session began, wherever the agent went since.
        if self.cwd.is_empty() {
            str_field(message, "cwd").clone_into(&mut self.cwd);
        }
        str_field(message, "session_id").clone_into(&mut self.session);
    }

    fn usual_path(&self, task: &str) -> String {
        let cwd: String =
            self.cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        format!("claude-{{uid}}/{cwd}/{}/tasks/{task}.output", self.session)
    }

    fn follow(&mut self, task: &str, call: Call) -> &mut Running {
        let path = self.usual_path(task);
        self.quiet_polls = 0;
        self.running.entry(task.to_owned()).or_insert_with(|| Running {
            call,
            paths: vec![path],
            found: false,
            offset: 0,
            held: String::new(),
            background: None,
            ending: None,
        })
    }

    pub fn started(&mut self, task: &str, call: Call) {
        self.follow(task, call);
    }

    /// The call of a background task returned: its item stays open for as long as the task.
    pub fn left_running(&mut self, task: &str, call: Call, path: &str, said: String) -> Delta {
        let key = ItemKey::Provider(call.id.clone());
        let can_stop = call.parent.is_none();
        let running = self.follow(task, call);
        running.background = Some(said);
        if !path.is_empty() {
            running.paths.insert(0, path.to_owned());
        }
        Delta::ItemTask(ItemTask { key, id: task.to_owned(), background: true, can_stop })
    }

    /// The call returned with all it has to say.
    pub fn returned(&mut self, call: &str) {
        self.running.retain(|_, running| running.call.id != call);
    }

    /// The turn is over: only what is in the background goes on, and what `keep` says of the
    /// calls of sub-agents.
    pub fn turn_ended(&mut self, keep: impl Fn(&str) -> bool) {
        self.running.retain(|_, running| {
            running.background.is_some() || running.call.parent.as_deref().is_some_and(&keep)
        });
    }

    pub fn on_notification(&mut self, message: &Value) {
        let Some(running) = self.running.get_mut(str_field(message, "task_id")) else { return };
        let status = match str_field(message, "status") {
            "completed" => ItemStatus::Completed,
            "failed" => ItemStatus::Failed,
            _ => ItemStatus::Interrupted,
        };
        let exit_code = (status != ItemStatus::Interrupted)
            .then(|| exit_code(str_field(message, "summary"), "exit code "))
            .flatten();
        running.ending = Some(Ending { status, exit_code, polls: 0 });
        self.quiet_polls = 0;
    }

    /// The background tasks there are now: one that is gone without a word ended too.
    pub fn on_tasks(&mut self, tasks: &Value) {
        let Some(tasks) = tasks.as_array() else { return };
        for (id, running) in &mut self.running {
            if running.background.is_some()
                && running.ending.is_none()
                && !tasks.iter().any(|task| str_field(task, "task_id") == id)
            {
                let status = ItemStatus::Completed;
                running.ending = Some(Ending { status, exit_code: None, polls: 0 });
            }
        }
    }

    /// How long until the files are worth another look; `None` with nothing to follow.
    pub fn poll_after(&self) -> Option<u64> {
        if self.running.is_empty() {
            return None;
        }
        Some(if self.quiet_polls > QUIET_AFTER_POLLS { QUIET_POLL_MS } else { POLL_MS })
    }

    /// A command has just ended, and its file may be whole already.
    pub fn ended(&self) -> bool {
        let new = |ending: &Ending| ending.polls == 0;
        self.running
            .values()
            .any(|running| running.background.is_some() && running.ending.as_ref().is_some_and(new))
    }

    /// Look at the files: what was added since, and the items whose commands ended.
    pub fn poll(&mut self, source: &mut dyn OutputSource, closing: Closing) -> Vec<Delta> {
        let mut deltas = Vec::new();
        self.quiet_polls = self.quiet_polls.saturating_add(1);
        for running in self.running.values_mut() {
            let text = running.read(source);
            if !text.is_empty() {
                self.quiet_polls = 0;
                deltas.push(running.printed(text));
            }
        }
        self.running.retain(|_, running| match running.close(closing) {
            Some(close) => {
                deltas.extend(close);
                false
            }
            None => true,
        });
        deltas
    }
}

impl Running {
    fn read(&mut self, source: &mut dyn OutputSource) -> String {
        let mut text = std::mem::take(&mut self.held);
        while let Some((path, chunk)) = self
            .paths
            .iter()
            .find_map(|path| Some((path.clone(), source.read(path, self.offset, CHUNK_BYTES)?)))
        {
            if !self.found {
                self.found = true;
                self.paths = vec![path];
            }
            if chunk.size.saturating_sub(self.offset) > FAR_BEHIND_BYTES {
                let from = chunk.size - CATCH_UP_BYTES;
                text.push_str(&format!(
                    "\n[{} KB of output not shown]\n",
                    (from - self.offset) / 1024
                ));
                self.offset = from;
                continue;
            }
            let end = chunk.next == self.offset || chunk.next >= chunk.size;
            self.offset = chunk.next;
            text.push_str(&chunk.text);
            if end {
                break;
            }
        }
        if let Some(at) = last_line_at(&text) {
            self.held = text.split_off(at);
        }
        text
    }

    fn printed(&self, text: String) -> Delta {
        Delta::ItemOutputDelta(OutputDelta { key: ItemKey::Provider(self.call.id.clone()), text })
    }

    /// The last of it, once a command in the background ended and its file is whole.
    fn close(&mut self, closing: Closing) -> Option<Vec<Delta>> {
        let said = self.background.as_ref()?;
        let ending = self.ending.as_mut()?;
        ending.polls += 1;
        let last = Added::of(&self.held);
        if last.is_none() && self.found && ending.polls < LAST_LINE_POLLS {
            return None;
        }
        let mut deltas = Vec::new();
        let exit_code = match last {
            Some(Added::Exited(code)) => Some(code),
            Some(Added::Killed) => None,
            None => ending.exit_code,
        };
        let status = ending.status;
        if last.is_none() && !self.held.is_empty() {
            let held = std::mem::take(&mut self.held);
            deltas.push(self.printed(held));
        }
        let instead = (!self.found).then(|| said.clone());
        deltas.push(Delta::ItemClose(ItemClose {
            parent: self.call.parent.clone().map(ItemKey::Provider),
            key: ItemKey::Provider(self.call.id.clone()),
            shape: closing(&self.call, exit_code, instead),
            status,
        }));
        Some(deltas)
    }
}

/// The line Claude Code adds to a file when its command ends.
enum Added {
    Exited(i32),
    Killed,
}

const EXITED: &str = "[exited with code ";
const KILLED: &str = "[killed]";

impl Added {
    fn of(held: &str) -> Option<Self> {
        let line = held.trim();
        if line == KILLED {
            return Some(Self::Killed);
        }
        line.ends_with(']').then(|| exit_code(line, EXITED)).flatten().map(Self::Exited)
    }
}

fn exit_code(text: &str, after: &str) -> Option<i32> {
    let (_, rest) = text.split_once(after)?;
    let end = rest.find(|c: char| !c.is_ascii_digit() && c != '-').unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// Where the last line begins, with the line break before it, when it is or may yet become
/// the one added at the end.
fn last_line_at(text: &str) -> Option<usize> {
    let body = text.strip_suffix('\n').unwrap_or(text);
    let start = body.rfind('\n').map_or(0, |at| at + 1);
    let line = &body[start..];
    let begins = |whole: &str| whole.starts_with(line) || line.starts_with(whole);
    let added = if line.is_empty() {
        // A line break alone: the added line has one before it.
        text.ends_with('\n')
    } else {
        begins(KILLED) || (begins(EXITED) && line.len() < EXITED.len() + 12)
    };
    added.then(|| if line.is_empty() { body.len() } else { start.saturating_sub(1) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use qcc_plugin_sdk::types::CommandItem;
    use serde_json::json;

    /// One file that grows.
    #[derive(Default)]
    struct File {
        path: String,
        text: String,
    }

    impl OutputSource for File {
        fn read(&mut self, path: &str, offset: u64, max_bytes: u32) -> Option<Chunk> {
            if path != self.path {
                return None;
            }
            let from = offset as usize;
            let to = (from + max_bytes as usize).min(self.text.len());
            Some(Chunk {
                text: self.text[from..to].to_owned(),
                next: to as u64,
                size: self.text.len() as u64,
            })
        }
    }

    const PATH: &str = "claude-{uid}/-w-a-b/s1/tasks/b1.output";

    fn call() -> Call {
        Call {
            id: "toolu_1".into(),
            parent: None,
            name: "Bash".into(),
            input: json!({"command": "make"}),
        }
    }

    fn outputs() -> Outputs {
        let mut outputs = Outputs::default();
        outputs.on_init(&json!({"cwd": "/w/a_b", "session_id": "s1"}));
        outputs
    }

    fn shape(call: &Call, exit_code: Option<i32>, output: Option<String>) -> ItemShape {
        ItemShape::Command(CommandItem {
            command: str_field(&call.input, "command").to_owned(),
            cwd: None,
            output,
            exit_code,
        })
    }

    fn printed(deltas: &[Delta]) -> String {
        deltas
            .iter()
            .filter_map(|delta| match delta {
                Delta::ItemOutputDelta(output) => Some(output.text.as_str()),
                _ => None,
            })
            .collect()
    }

    fn closed(deltas: &[Delta]) -> Option<(ItemStatus, Option<i32>, Option<String>)> {
        deltas.iter().find_map(|delta| match delta {
            Delta::ItemClose(close) => match &close.shape {
                ItemShape::Command(command) => {
                    Some((close.status, command.exit_code, command.output.clone()))
                }
                _ => None,
            },
            _ => None,
        })
    }

    fn told(status: &str, summary: &str) -> Value {
        json!({"task_id": "b1", "status": status, "summary": summary})
    }

    #[test]
    fn a_background_command_closes_once_its_file_is_whole() {
        let mut outputs = outputs();
        let mut file = File { path: PATH.into(), text: "one\n".into() };
        outputs.started("b1", call());
        let left = outputs.left_running("b1", call(), "", "Running in background".into());
        assert!(matches!(left, Delta::ItemTask(ItemTask { background: true, .. })));
        assert_eq!(printed(&outputs.poll(&mut file, &shape)), "one\n");
        file.text.push_str("two\nthree");
        assert_eq!(printed(&outputs.poll(&mut file, &shape)), "two\nthree");

        outputs.on_notification(&told("failed", "\"make\" failed with exit code 3"));
        file.text.push_str("\n[exited wi");
        let waiting = outputs.poll(&mut file, &shape);
        assert_eq!((printed(&waiting).as_str(), closed(&waiting)), ("", None));
        file.text.push_str("th code 3]\n");
        let end = outputs.poll(&mut file, &shape);
        assert_eq!(printed(&end), "", "the added line is no output");
        assert_eq!(closed(&end), Some((ItemStatus::Failed, Some(3), None)));
        assert_eq!(outputs.poll_after(), None);
    }

    #[test]
    fn a_missing_last_line_is_not_waited_for_long() {
        let mut outputs = outputs();
        let mut file = File { path: PATH.into(), text: "[k\n".into() };
        outputs.left_running("b1", call(), "", String::new());
        outputs.on_notification(&told("completed", "done (exit code 0)"));
        let polls: Vec<_> = (0..4).map(|_| outputs.poll(&mut file, &shape)).collect();
        assert!(polls[..3].iter().all(|deltas| deltas.is_empty()));
        assert_eq!(printed(&polls[3]), "[k\n", "it was output after all");
        assert_eq!(closed(&polls[3]), Some((ItemStatus::Completed, Some(0), None)));
    }

    #[test]
    fn without_its_file_a_command_closes_at_once_with_what_its_call_said() {
        let mut outputs = outputs();
        outputs.left_running("b1", call(), "/elsewhere/b1.output", "Running".into());
        outputs.on_notification(&told("stopped", "make"));
        let end = outputs.poll(&mut File::default(), &shape);
        assert_eq!(closed(&end), Some((ItemStatus::Interrupted, None, Some("Running".into()))));
    }

    #[test]
    fn the_path_the_agent_names_goes_first() {
        let mut outputs = outputs();
        let mut file = File { path: "/t/b1.output".into(), text: "x\ny".into() };
        outputs.left_running("b1", call(), "/t/b1.output", String::new());
        assert_eq!(printed(&outputs.poll(&mut file, &shape)), "x\ny");
    }

    #[test]
    fn a_command_is_followed_until_its_call_returns_or_its_turn_ends() {
        let mut outputs = outputs();
        outputs.started("b1", call());
        outputs.returned("toolu_1");
        assert_eq!(outputs.poll_after(), None);
        outputs.started("b1", call());
        outputs
            .started("b2", Call { id: "toolu_2".into(), parent: Some("agent".into()), ..call() });
        outputs.left_running("b3", Call { id: "toolu_3".into(), ..call() }, "", String::new());
        outputs.turn_ended(|parent| parent == "agent");
        assert_eq!(outputs.running.keys().collect::<Vec<_>>(), ["b2", "b3"]);
    }

    #[test]
    fn a_task_that_is_gone_from_the_list_has_ended() {
        let mut outputs = outputs();
        outputs.left_running("b1", call(), "", String::new());
        outputs.on_tasks(&json!([{"task_id": "b1"}]));
        assert!(outputs.poll(&mut File::default(), &shape).is_empty());
        outputs.on_tasks(&json!([]));
        let end = outputs.poll(&mut File::default(), &shape);
        assert!(closed(&end).is_some());
    }

    #[test]
    fn far_behind_only_the_end_is_read() {
        let mut outputs = outputs();
        let mut file = File { path: PATH.into(), text: "0123456\n".repeat(100_000) };
        outputs.started("b1", call());
        let text = printed(&outputs.poll(&mut file, &shape));
        assert!(text.starts_with("\n[717 KB of output not shown]\n"), "{}", &text[..60]);
        assert_eq!(text.len(), 64 * 1024 + 31 - 1);
    }

    #[test]
    fn it_looks_less_often_while_nothing_is_printed() {
        let mut outputs = outputs();
        let mut file = File { path: PATH.into(), text: "x".into() };
        outputs.started("b1", call());
        for _ in 0..=QUIET_AFTER_POLLS + 1 {
            outputs.poll(&mut file, &shape);
        }
        assert_eq!(outputs.poll_after(), Some(QUIET_POLL_MS));
        file.text.push('y');
        outputs.poll(&mut file, &shape);
        assert_eq!(outputs.poll_after(), Some(POLL_MS));
    }
}
