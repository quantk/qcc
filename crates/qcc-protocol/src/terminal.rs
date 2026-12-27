//! Terminals of a thread, shared by the user and the agent.
//!
//! The shells and their screens live in the daemon. A window watches a terminal through a
//! *view*, a number it chooses: it gets a [`TERMINAL_SNAPSHOT`] and then everything that
//! follows, and says with [`TerminalAck`] how far it has read. None of this is open to
//! remote devices.

use qcc_domain::ThreadId;
use serde::{Deserialize, Serialize};

use crate::Method;
use crate::methods::Empty;

/// How long an agent's command may take unless it says otherwise. Agents give a shell
/// command two minutes, so theirs ends first with words of ours.
pub const TERMINAL_TIMEOUT_MS: u64 = 100_000;
/// The longest it may ask for.
pub const TERMINAL_TIMEOUT_MAX_MS: u64 = 600_000;
/// The lines of output an agent is given unless it says otherwise.
pub const TERMINAL_LINES: u32 = 200;

method!(
    /// Hear of all terminals: of those there are at once, in a [`TERMINAL_LIST`], and then
    /// of every change. The connection is a window from now on, where the user can answer
    /// what an agent asks for.
    TerminalWatch, "terminal.watch", Empty => Empty
);

method!(
    /// Start the user's shell in the thread's directory.
    TerminalOpen, "terminal.open", TerminalOpenParams => Terminal
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalOpenParams {
    pub thread_id: ThreadId,
    pub cols: u16,
    pub rows: u16,
}

method!(
    /// Watch a terminal.
    TerminalAttach, "terminal.attach", TerminalAttachParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalAttachParams {
    pub terminal: String,
    /// Not used on this connection before.
    pub view: u32,
}

method!(
    /// Stop watching.
    TerminalDetach, "terminal.detach", TerminalDetachParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalDetachParams {
    pub view: u32,
}

method!(
    /// The view has shown everything up to `offset`. A program that writes faster than its
    /// watchers read waits for them a little; a view that stays behind is sent nothing
    /// more until it has caught up, and then a new snapshot.
    TerminalAck, "terminal.ack", TerminalAckParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalAckParams {
    pub view: u32,
    pub offset: u64,
}

method!(
    /// What the user typed or pasted, encoded by the window's terminal.
    TerminalInput, "terminal.input", TerminalInputParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalInputParams {
    pub terminal: String,
    /// Bytes in base64.
    pub data: String,
}

method!(
    /// The view has room for this many cells. A terminal has one size, that of the view
    /// the user works in; what becomes of the request is told by a [`TERMINAL_RESIZED`].
    TerminalResize, "terminal.resize", TerminalResizeParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalResizeParams {
    pub view: u32,
    pub cols: u16,
    pub rows: u16,
    /// The user works in this one now. Without it the size is taken only when no other
    /// view has set it.
    #[serde(default)]
    pub claim: bool,
}

method!(
    /// The colors the window draws terminals with, as `#rrggbb`: what programs that ask
    /// are told.
    TerminalSetColors, "terminal.set_colors", TerminalColors => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalColors {
    pub dark: bool,
    pub foreground: String,
    pub background: String,
    pub cursor: String,
    /// Black to white, then the same bright.
    pub ansi: Vec<String>,
}

method!(
    /// Close a terminal and end what runs in it.
    TerminalClose, "terminal.close", TerminalCloseParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalCloseParams {
    pub terminal: String,
}

method!(
    /// The user's answer to [`Terminal::question`].
    TerminalAnswer, "terminal.answer", TerminalAnswerParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalAnswerParams {
    pub terminal: String,
    pub question: u32,
    pub answer: TerminalPermission,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TerminalPermission {
    /// This one time.
    Once,
    /// Until the terminal is closed.
    Always,
    No,
}

method!(
    /// Let the agent type in a terminal of the user's, or no longer.
    TerminalSetShared, "terminal.set_shared", TerminalSetSharedParams => Empty
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalSetSharedParams {
    pub terminal: String,
    pub shared: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Terminal {
    pub id: String,
    pub thread_id: ThreadId,
    /// Short, and never given to another terminal of the thread.
    pub number: u32,
    /// Given by the agent that opened it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub opened_by: TerminalOpener,
    /// The program's name: `zsh`.
    pub shell: String,
    /// The directory it was started in.
    pub cwd: String,
    /// What the program in it calls itself. Untrusted text, cleared of control characters.
    pub title: String,
    /// The program that runs in it. Absent while the shell waits for a command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<String>,
    /// The agent works in it: it has started what runs, or waits for something in it.
    pub agent_active: bool,
    /// The agent may type in it without asking. Always so in its own.
    pub shared: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<TerminalQuestion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exited: Option<TerminalExit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TerminalOpener {
    User,
    Agent,
}

/// How the shell ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalExit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<i32>,
}

/// The agent waits for the user's leave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalQuestion {
    pub id: u32,
    pub wants: TerminalWish,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum TerminalWish {
    Run {
        command: String,
    },
    /// Text and names of keys, in their order.
    Send {
        input: Vec<TerminalKeys>,
    },
    Close,
}

method!(
    /// What an agent does with the terminals of its thread, and `qcc terminal` in its
    /// name. It sees them all; it types freely in those it has opened, and in the user's
    /// with the user's leave.
    TerminalAgent, "terminal.agent", TerminalAgentParams => TerminalReport
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalAgentParams {
    pub thread_id: ThreadId,
    /// The thread of the agent that asks. Refused when it is another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller: Option<ThreadId>,
    pub command: TerminalCommand,
    /// Absent: [`TERMINAL_TIMEOUT_MS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

/// `terminal` is a number or a name. Absent: the one the agent used last, or the only one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum TerminalCommand {
    List,
    /// Open one of the agent's own.
    Open {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// To run in it, without waiting for the end.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
    /// Run a command and wait for its end. Without `terminal` in one of the agent's own
    /// that is free, or in a new one.
    Run {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terminal: Option<String>,
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<u32>,
    },
    Send {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terminal: Option<String>,
        input: Vec<TerminalKeys>,
    },
    /// The end of the scrollback and the screen as text.
    Output {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terminal: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<u32>,
    },
    /// Wait until a text appears in what was written since the agent last typed or, without
    /// a text, until what runs ends.
    Wait {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terminal: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<u32>,
    },
    Close {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terminal: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TerminalKeys {
    Text(String),
    /// `Enter`, `Ctrl+C`, `Up`.
    Key(String),
}

/// The outcome of a command. What programs wrote is only ever in `output` and the titles of
/// `terminals`, and never words of qcc.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalReport {
    /// What happened, in qcc's words.
    pub message: String,
    pub outcome: TerminalOutcome,
    /// The terminal it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<u32>,
    /// How the command that ended did, when the shell told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<TerminalText>,
    /// The answer to [`TerminalCommand::List`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terminals: Vec<Terminal>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TerminalOutcome {
    /// Done, with nothing to wait for.
    Done,
    /// The command ended.
    Finished,
    /// The text appeared.
    Found,
    /// The time was up first. What runs goes on.
    TimedOut,
    /// The shell itself ended.
    Exited,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalText {
    pub text: String,
    /// Lines before these that were left out.
    pub omitted: u32,
    /// There was more output than is kept, and its beginning is gone.
    pub lost: bool,
}

/// Notification to a window that asked with [`TerminalWatch`]: these are all the terminals.
pub const TERMINAL_LIST: &str = "terminal.list";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalListNotification {
    pub terminals: Vec<Terminal>,
}

/// Notification to windows: a terminal is new or has changed.
pub const TERMINAL_UPDATED: &str = "terminal.updated";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalUpdatedNotification {
    pub terminal: Terminal,
}

/// Notification to windows: a terminal is no more.
pub const TERMINAL_CLOSED: &str = "terminal.closed";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalClosedNotification {
    pub thread_id: ThreadId,
    pub terminal: String,
}

/// Notification to a view: start over with an empty terminal of this size and these bytes.
/// It is then as the daemon's is after `offset` bytes of output.
pub const TERMINAL_SNAPSHOT: &str = "terminal.snapshot";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalSnapshotNotification {
    pub view: u32,
    pub offset: u64,
    pub cols: u16,
    pub rows: u16,
    /// In base64.
    pub data: String,
}

/// Notification to a view: more output, up to `offset`.
pub const TERMINAL_OUTPUT: &str = "terminal.output";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalOutputNotification {
    pub view: u32,
    pub offset: u64,
    /// In base64.
    pub data: String,
}

/// Notification to a view: the terminal has this size from `offset` on.
pub const TERMINAL_RESIZED: &str = "terminal.resized";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TerminalResizedNotification {
    pub view: u32,
    pub offset: u64,
    pub cols: u16,
    pub rows: u16,
    /// Column and row of the cursor from 0, after the lines were wrapped anew. Absent when
    /// it is not to be moved now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<(u16, u16)>,
}
