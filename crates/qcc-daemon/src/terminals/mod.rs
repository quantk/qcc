//! The threads' terminals: which there are, who watches them and who may type.
//!
//! The shells live here and not in a window, so they outlive it. Requests come here past the
//! core, and output goes from the thread of a terminal straight to the connections: a flood
//! of it is nobody else's business. The core is only asked for what it alone knows, the
//! state and the directory of a thread.

mod agent;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use qcc_domain::ThreadId;
use qcc_protocol::Method;
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, TERMINAL_CLOSED, TERMINAL_LIST, TERMINAL_OUTPUT, TERMINAL_RESIZED, TERMINAL_SNAPSHOT,
    TERMINAL_UPDATED, Terminal, TerminalAck, TerminalAgent, TerminalAnswer, TerminalAnswerParams,
    TerminalAttach, TerminalClose, TerminalClosedNotification, TerminalColors, TerminalDetach,
    TerminalExit, TerminalInput, TerminalListNotification, TerminalOpen, TerminalOpener,
    TerminalOutputNotification, TerminalPermission, TerminalResize, TerminalResizedNotification,
    TerminalSetColors, TerminalSetShared, TerminalSnapshotNotification,
    TerminalUpdatedNotification, TerminalWatch,
};
use qcc_terminal::{
    Claim, Integration, Library, Look, Refusal, Rgb, Scheme, Session, Shell, Size, Start, Status,
    ViewEvent, ViewId, environment,
};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{OnceCell, oneshot};
use tokio::task::{AbortHandle, JoinSet};

use crate::Config;
use crate::core::{Command, Core, Responder, notify, params};

/// Of one thread. Each is a shell and about 11 MB of screen once its scrollback is full.
const MOST: usize = 16;
/// Of a terminal no window shows yet.
const FIRST_SIZE: Size = Size { cols: 120, rows: 30 };

#[derive(Clone)]
pub(crate) struct Terminals(Arc<Inner>);

struct Inner {
    commands: UnboundedSender<Command>,
    cache_dir: PathBuf,
    integration_dir: PathBuf,
    shell: Option<PathBuf>,
    /// Puts a shell in a systemd scope, where there are any.
    launcher: Option<PathBuf>,
    library: OnceCell<Library>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Oldest first.
    terminals: Vec<Entry>,
    /// The last number given in each thread.
    numbers: HashMap<ThreadId, u32>,
    windows: Vec<Window>,
    views: HashMap<(u64, u32), View>,
    last_view: ViewId,
    look: Look,
    /// Agents' commands under way, by the connection that waits for them.
    calls: HashMap<u64, Vec<AbortHandle>>,
    last_question: u32,
    /// Counts what agents do, to tell which terminal they used last.
    clock: u64,
}

struct Entry {
    info: Terminal,
    session: Session,
    status: Status,
    /// Commands of the agent's that are waiting for something in it.
    waiting: u32,
    used_by_agent: u64,
    answer: Option<oneshot::Sender<TerminalPermission>>,
}

struct Window {
    connection: u64,
    out: UnboundedSender<String>,
}

struct View {
    id: ViewId,
    session: Session,
}

impl State {
    fn entry(&mut self, id: &str) -> Option<&mut Entry> {
        self.terminals.iter_mut().find(|entry| entry.info.id == id)
    }

    fn tell(&mut self, method: &str, params: impl serde::Serialize + Clone) {
        self.windows.retain(|window| notify(&window.out, method, params.clone()));
    }

    /// Change a terminal and tell the windows, if anything they show is different.
    fn change<T>(&mut self, id: &str, change: impl FnOnce(&mut Entry) -> T) -> Option<T> {
        let entry = self.entry(id)?;
        let before = entry.info.clone();
        let result = change(entry);
        entry.info.title.clone_from(&entry.status.title);
        entry.info.running.clone_from(&entry.status.running);
        entry.info.agent_active = entry.status.by_agent || entry.waiting > 0;
        entry.info.exited =
            entry.status.exited.map(|exit| TerminalExit { code: exit.code, signal: exit.signal });
        let after = entry.info.clone();
        if after != before {
            self.tell(TERMINAL_UPDATED, TerminalUpdatedNotification { terminal: after });
        }
        Some(result)
    }

    fn remove(&mut self, id: &str) -> Option<Session> {
        let at = self.terminals.iter().position(|entry| entry.info.id == id)?;
        let Entry { info, session, .. } = self.terminals.remove(at);
        self.tell(
            TERMINAL_CLOSED,
            TerminalClosedNotification { thread_id: info.thread_id, terminal: info.id },
        );
        Some(session)
    }
}

fn failed(message: impl Into<String>) -> RpcError {
    RpcError::new(codes::TERMINAL_FAILED, message)
}

fn no_such_terminal() -> RpcError {
    failed("the terminal is closed")
}

impl Terminals {
    pub(crate) fn new(config: &Config, commands: UnboundedSender<Command>) -> Self {
        Self(Arc::new(Inner {
            commands,
            cache_dir: config.cache_dir.join("terminal"),
            integration_dir: config.shell_integration(),
            shell: config.terminal_shell.clone(),
            launcher: config.isolation.as_ref().map(|isolation| isolation.gate.clone()),
            library: OnceCell::new(),
            state: Mutex::default(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Answer a request. What is typed, resized and confirmed takes effect in the order of
    /// the requests; what takes time goes on in a task of its own.
    pub(crate) fn request(&self, connection: u64, method: &str, raw: Value, responder: Responder) {
        let done = |result: Result<(), RpcError>| result.map(|()| Empty {});
        match method {
            TerminalWatch::NAME => {
                if let Some(out) = responder.out() {
                    self.watch(connection, out);
                }
                responder.reply(Ok(Empty {}));
            }
            TerminalOpen::NAME => match params::<TerminalOpen>(raw) {
                Ok(p) => {
                    let size = Size { cols: p.cols, rows: p.rows };
                    let terminals = self.clone();
                    tokio::spawn(async move {
                        let opened =
                            terminals.open(p.thread_id, size, TerminalOpener::User, None).await;
                        responder.reply(opened);
                    });
                }
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            TerminalAttach::NAME => {
                let out = responder.out();
                let result = params::<TerminalAttach>(raw)
                    .and_then(|p| self.attach(connection, &p.terminal, p.view, out));
                responder.reply(done(result));
            }
            TerminalDetach::NAME => {
                let result = params::<TerminalDetach>(raw).map(|p| {
                    if let Some(view) = self.state().views.remove(&(connection, p.view)) {
                        view.session.detach(view.id);
                    }
                });
                responder.reply(done(result));
            }
            TerminalAck::NAME => {
                let result = params::<TerminalAck>(raw).map(|p| {
                    if let Some(view) = self.state().views.get(&(connection, p.view)) {
                        view.session.ack(view.id, p.offset);
                    }
                });
                responder.reply(done(result));
            }
            TerminalResize::NAME => {
                let result = params::<TerminalResize>(raw).map(|p| {
                    if let Some(view) = self.state().views.get(&(connection, p.view)) {
                        let claim = if p.claim { Claim::Take } else { Claim::IfFree };
                        let size = Size { cols: p.cols, rows: p.rows };
                        view.session.resize(view.id, size, claim);
                    }
                });
                responder.reply(done(result));
            }
            TerminalInput::NAME => {
                let sent = params::<TerminalInput>(raw).and_then(|p| {
                    let bytes = BASE64
                        .decode(&p.data)
                        .map_err(|error| RpcError::new(codes::INVALID_PARAMS, error.to_string()))?;
                    let session = self.session(&p.terminal)?;
                    Ok(session.input(bytes))
                });
                match sent {
                    Ok(sent) => {
                        tokio::spawn(async move {
                            responder.reply(done(sent.await.map_err(|refusal| refused(&refusal))));
                        });
                    }
                    Err(error) => responder.reply::<Empty>(Err(error)),
                }
            }
            TerminalSetColors::NAME => {
                let result = params::<TerminalSetColors>(raw).and_then(|p| self.set_colors(&p));
                responder.reply(done(result));
            }
            TerminalAnswer::NAME => {
                let result = params::<TerminalAnswer>(raw).and_then(|p| self.answer(&p));
                responder.reply(done(result));
            }
            TerminalSetShared::NAME => {
                let result = params::<TerminalSetShared>(raw).and_then(|p| {
                    let changed = self.state().change(&p.terminal, |entry| {
                        entry.info.shared =
                            p.shared || entry.info.opened_by == TerminalOpener::Agent;
                    });
                    changed.ok_or_else(no_such_terminal)
                });
                responder.reply(done(result));
            }
            TerminalClose::NAME => match params::<TerminalClose>(raw) {
                Ok(p) => {
                    let terminals = self.clone();
                    tokio::spawn(async move {
                        terminals.close(&p.terminal).await;
                        responder.reply(Ok(Empty {}));
                    });
                }
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            TerminalAgent::NAME => match params::<TerminalAgent>(raw) {
                Ok(p) => {
                    let terminals = self.clone();
                    let call = tokio::spawn(async move {
                        responder.reply(terminals.agent(p).await);
                    });
                    let mut state = self.state();
                    let calls = state.calls.entry(connection).or_default();
                    calls.retain(|call| !call.is_finished());
                    calls.push(call.abort_handle());
                }
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            _ => responder.reply::<Empty>(Err(RpcError::new(
                codes::METHOD_NOT_FOUND,
                format!("no method {method}"),
            ))),
        }
    }

    pub(crate) fn disconnected(&self, connection: u64) {
        let mut state = self.state();
        state.windows.retain(|window| window.connection != connection);
        let views = std::mem::take(&mut state.views);
        for (key, view) in views {
            if key.0 == connection {
                view.session.detach(view.id);
            } else {
                state.views.insert(key, view);
            }
        }
        let calls = state.calls.remove(&connection).unwrap_or_default();
        // An aborted call gives back what it holds here.
        drop(state);
        for call in calls {
            call.abort();
        }
    }

    fn watch(&self, connection: u64, out: UnboundedSender<String>) {
        let mut state = self.state();
        state.windows.retain(|window| window.connection != connection);
        let terminals = state.terminals.iter().map(|entry| entry.info.clone()).collect();
        notify(&out, TERMINAL_LIST, TerminalListNotification { terminals });
        state.windows.push(Window { connection, out });
    }

    fn session(&self, id: &str) -> Result<Session, RpcError> {
        self.state().entry(id).map(|entry| entry.session.clone()).ok_or_else(no_such_terminal)
    }

    fn attach(
        &self,
        connection: u64,
        terminal: &str,
        view: u32,
        out: Option<UnboundedSender<String>>,
    ) -> Result<(), RpcError> {
        let session = self.session(terminal)?;
        let out = out.ok_or_else(|| {
            RpcError::new(codes::INVALID_PARAMS, "terminal.attach needs a connection to show on")
        })?;
        let mut state = self.state();
        state.last_view += 1;
        let id = state.last_view;
        let replaced =
            state.views.insert((connection, view), View { id, session: session.clone() });
        drop(state);
        if let Some(replaced) = replaced {
            replaced.session.detach(replaced.id);
        }
        session.attach(id, move |event| show(&out, view, event));
        Ok(())
    }

    fn set_colors(&self, colors: &TerminalColors) -> Result<(), RpcError> {
        let look = look(colors).ok_or_else(|| {
            RpcError::new(codes::INVALID_PARAMS, "colors are written #rrggbb, and `ansi` has 16")
        })?;
        let mut state = self.state();
        if state.look != look {
            for entry in &state.terminals {
                entry.session.set_look(look.clone());
            }
            state.look = look;
        }
        Ok(())
    }

    fn answer(&self, p: &TerminalAnswerParams) -> Result<(), RpcError> {
        let answered = self.state().change(&p.terminal, |entry| {
            if entry.info.question.as_ref().is_none_or(|question| question.id != p.question) {
                return false;
            }
            entry.info.question = None;
            if p.answer == TerminalPermission::Always {
                entry.info.shared = true;
            }
            entry.answer.take().is_some_and(|waiting| waiting.send(p.answer).is_ok())
        });
        if answered != Some(true) {
            return Err(failed("the agent no longer waits for this answer"));
        }
        Ok(())
    }

    async fn library(&self) -> Result<Library, RpcError> {
        let load = || async {
            let cache_dir = self.0.cache_dir.clone();
            tokio::task::spawn_blocking(move || Library::load(Some(&cache_dir)))
                .await
                .map_err(|error| failed(error.to_string()))?
                .map_err(|error| failed(format!("the terminal cannot be loaded: {error:#}")))
        };
        self.0.library.get_or_try_init(load).await.cloned()
    }

    /// The directory of a thread that may have terminals.
    async fn directory(&self, thread: &ThreadId) -> Result<PathBuf, RpcError> {
        let (reply, answer) = oneshot::channel();
        let thread = thread.clone();
        let ask = Box::new(move |core: &mut Core| {
            let _ = reply.send(core.terminal_directory(&thread));
        });
        let _ = self.0.commands.send(Command::Continue(ask));
        answer.await.unwrap_or_else(|_| Err(failed("the daemon is shutting down")))
    }

    async fn open(
        &self,
        thread: ThreadId,
        size: Size,
        opened_by: TerminalOpener,
        name: Option<String>,
    ) -> Result<Terminal, RpcError> {
        let cwd = self.directory(&thread).await?;
        let library = self.library().await?;
        let shell = match &self.0.shell {
            Some(program) => Shell { program: program.clone() },
            None => Shell::of_user(),
        };
        let integration = Integration::install(self.0.integration_dir.clone())
            .inspect_err(|error| tracing::warn!(%error, "no shell integration"))
            .ok();
        let id = format!("trm_{}", uuid::Uuid::now_v7().simple());
        let launcher = self.0.launcher.iter().flat_map(|launcher| {
            [launcher.clone().into(), qcc_scope::launch::ARG.into(), "terminal".into()]
        });
        let start = Start {
            integration,
            launcher: launcher.collect(),
            cwd: cwd.clone(),
            env: environment(std::env::vars_os()),
            size: Size { cols: size.cols.clamp(2, 1000), rows: size.rows.clamp(1, 500) },
            look: self.state().look.clone(),
            shell: shell.clone(),
        };
        // The shell may have something to tell before it is on the list.
        let early = Arc::new(Mutex::new(Some(Status::default())));
        let changed = {
            let (inner, id, early) = (Arc::downgrade(&self.0), id.clone(), early.clone());
            move |status: &Status| {
                if let Some(early) = &mut *early.lock().unwrap_or_else(PoisonError::into_inner) {
                    *early = status.clone();
                    return;
                }
                let Some(inner) = inner.upgrade() else { return };
                Self(inner).state().change(&id, |entry| entry.status = status.clone());
            }
        };
        let session = Session::start(library, start, changed)
            .await
            .map_err(|error| failed(format!("cannot open a terminal: {error:#}")))?;

        let full = {
            let mut state = self.state();
            let count = state.terminals.iter().filter(|e| e.info.thread_id == thread).count();
            if count < MOST {
                let number = state.numbers.entry(thread.clone()).or_default();
                *number += 1;
                let info = Terminal {
                    id: id.clone(),
                    thread_id: thread.clone(),
                    number: *number,
                    name,
                    opened_by,
                    shell: shell.program.file_name().unwrap_or_default().display().to_string(),
                    cwd: cwd.display().to_string(),
                    title: String::new(),
                    running: None,
                    agent_active: false,
                    shared: opened_by == TerminalOpener::Agent,
                    question: None,
                    exited: None,
                };
                state
                    .tell(TERMINAL_UPDATED, TerminalUpdatedNotification { terminal: info.clone() });
                state.terminals.push(Entry {
                    info,
                    session: session.clone(),
                    status: Status::default(),
                    waiting: 0,
                    used_by_agent: 0,
                    answer: None,
                });
            }
            count >= MOST
        };
        if full {
            session.close().await;
            return Err(failed(format!("the thread has {MOST} terminals already; close one")));
        }
        let status = early.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(status) = status {
            self.state().change(&id, |entry| entry.status = status);
        }
        // The thread may have gone to the archive in the meantime, with the terminals it
        // had then.
        if let Err(error) = self.directory(&thread).await {
            self.close(&id).await;
            return Err(error);
        }
        let opened = self.state().entry(&id).map(|entry| entry.info.clone());
        opened.ok_or_else(no_such_terminal)
    }

    async fn close(&self, id: &str) {
        let session = self.state().remove(id);
        if let Some(session) = session {
            session.close().await;
        }
    }

    /// The programs that run in the terminals of a thread, each with the terminal's number.
    pub(crate) fn running(&self, thread: &ThreadId) -> Vec<(u32, String)> {
        let state = self.state();
        let entries = state.terminals.iter().filter(|entry| entry.info.thread_id == *thread);
        entries.filter_map(|entry| Some((entry.info.number, entry.info.running.clone()?))).collect()
    }

    /// Close all terminals of a thread. None when it has none.
    pub(crate) fn close_thread(&self, thread: &ThreadId) -> Option<JoinSet<()>> {
        self.close_where(|info| info.thread_id == *thread)
    }

    pub(crate) async fn close_all(&self) {
        if let Some(closed) = self.close_where(|_| true) {
            closed.join_all().await;
        }
    }

    fn close_where(&self, which: impl Fn(&Terminal) -> bool) -> Option<JoinSet<()>> {
        let mut state = self.state();
        let ids: Vec<String> = state
            .terminals
            .iter()
            .filter(|entry| which(&entry.info))
            .map(|entry| entry.info.id.clone())
            .collect();
        let sessions = ids.iter().filter_map(|id| state.remove(id));
        let closing: JoinSet<()> =
            sessions.map(|session| async move { session.close().await }).collect();
        (!closing.is_empty()).then_some(closing)
    }
}

fn show(out: &UnboundedSender<String>, view: u32, event: ViewEvent) {
    match event {
        ViewEvent::Snapshot { offset, size: Size { cols, rows }, data } => {
            let data = BASE64.encode(data);
            let snapshot = TerminalSnapshotNotification { view, offset, cols, rows, data };
            notify(out, TERMINAL_SNAPSHOT, snapshot);
        }
        ViewEvent::Output { offset, data } => {
            let data = BASE64.encode(data);
            notify(out, TERMINAL_OUTPUT, TerminalOutputNotification { view, offset, data });
        }
        ViewEvent::Resized { offset, size: Size { cols, rows }, cursor } => {
            let cursor = cursor.map(|cell| (cell.col, cell.row));
            let resized = TerminalResizedNotification { view, offset, cols, rows, cursor };
            notify(out, TERMINAL_RESIZED, resized);
        }
    }
}

fn look(colors: &TerminalColors) -> Option<Look> {
    let color = |text: &String| {
        let hex = text.strip_prefix('#').filter(|hex| hex.len() == 6)?;
        u32::from_str_radix(hex, 16).ok().map(Rgb::from_hex)
    };
    let ansi: Option<Vec<Rgb>> = colors.ansi.iter().map(color).collect();
    Some(Look {
        scheme: if colors.dark { Scheme::Dark } else { Scheme::Light },
        foreground: color(&colors.foreground)?,
        background: color(&colors.background)?,
        cursor: color(&colors.cursor)?,
        ansi: ansi?.try_into().ok()?,
    })
}

fn refused(refusal: &Refusal) -> RpcError {
    failed(match refusal {
        Refusal::Busy(program) => format!(
            "the terminal is busy: {program} is running in it. Use `send`, `wait` and `output` \
             for that, or run the command in another terminal"
        ),
        Refusal::HalfTyped => "a line is typed in the terminal and not entered yet; use another \
                               terminal"
            .to_owned(),
        Refusal::Gone => "the shell of the terminal has ended".to_owned(),
        Refusal::UnknownShell(shell) => {
            format!("qcc cannot tell when a command ends in {shell}; use `send` and `wait --text`")
        }
        Refusal::InputFull => {
            "the program does not read what is typed, and too much waits for it already".to_owned()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_read_or_refused() {
        let colors = TerminalColors {
            dark: false,
            foreground: "#102030".into(),
            background: "#ffffff".into(),
            cursor: "#000000".into(),
            ansi: vec!["#0000ff".into(); 16],
        };
        let read = look(&colors).unwrap();
        assert_eq!((read.scheme, read.foreground), (Scheme::Light, Rgb([0x10, 0x20, 0x30])));
        assert_eq!(look(&TerminalColors { cursor: "red".into(), ..colors.clone() }), None);
        assert_eq!(look(&TerminalColors { cursor: "#12345é".into(), ..colors.clone() }), None);
        assert_eq!(look(&TerminalColors { ansi: Vec::new(), ..colors }), None);
    }
}
