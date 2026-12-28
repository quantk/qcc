//! A running shell: its PTY, its screen and those who watch and type.
//!
//! Every session has a thread of its own, so that a flood of output in one holds up nothing
//! else in the daemon.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::time::Duration;

use anyhow::Context as _;
use pty_process::{Command, Pty};
use rustix::process::{Pid, Signal};
use rustix::termios::{LocalModes, tcgetattr, tcgetpgrp};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::Child;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::ghostty::Library;
use crate::keys::{self, Key};
use crate::marks::{Found, LineEditor, Mark, Recording, Scanner, without_prompt_sp};
use crate::shell::{Integration, Kind, Shell, existing_dir};
use crate::viewers::{Claim, ViewEvent, ViewId, Viewers};
use crate::{Emulator, Look, Mode, Size, process};

const SCROLLBACK_LINES: u32 = 10_000;
const READ_AT_ONCE: usize = 64 << 10;
/// Output that follows other output waits this long for more; the first does not wait.
const GATHER: Duration = Duration::from_millis(4);
const GATHER_BYTES: usize = 64 << 10;
/// What a program that reads nothing may be left with.
const INPUT_LIMIT: usize = 1 << 20;
const REPLIES_LIMIT: usize = 64 << 10;
/// After the shell is gone, for its last output to arrive.
const LAST_WORDS: Duration = Duration::from_millis(100);
/// Between SIGHUP and SIGKILL.
const TO_LEAVE: Duration = Duration::from_secs(2);
/// For the shell's startup files, before we take it that they never get to our marks.
const FIRST_PROMPT: Duration = Duration::from_secs(10);
/// For a shell without our marks to turn the terminal's own line editing off, so that what we
/// type is not echoed twice.
const LINE_EDITOR: Duration = Duration::from_millis(300);
/// The same for one that has told of its prompt: what the user's configuration does before
/// the shell reads a line comes after our mark, and may take long.
const LINE_EDITOR_AFTER_PROMPT: Duration = Duration::from_secs(3);
const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// Between two reports of a status, which a program can change with every byte (its title).
const REPORT: Duration = Duration::from_millis(50);
const TICK: Duration = Duration::from_millis(15);
const MAX_TITLE: usize = 200;

/// What to start and how.
#[derive(Debug, Clone)]
pub struct Start {
    pub shell: Shell,
    pub integration: Option<Integration>,
    /// A program with arguments that starts what follows them, or nothing.
    pub launcher: Vec<OsString>,
    pub cwd: PathBuf,
    /// All of it: see [`crate::environment`].
    pub env: Vec<(OsString, OsString)>,
    pub size: Size,
    pub look: Look,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// As the program set it, without what cannot be shown.
    pub title: String,
    /// The program that has the terminal, when it is not the shell waiting for a command.
    pub running: Option<String>,
    /// The agent started what is running.
    pub by_agent: bool,
    pub exited: Option<Exit>,
}

/// How the shell ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exit {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

/// What an agent types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    Text(String),
    Key(Key),
}

/// Text off the terminal: the last lines of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    /// Lines before these.
    pub omitted: usize,
    /// There was so much output that its beginning is gone.
    pub lost: bool,
}

/// Why a wait is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The command ended; the code is unknown when the shell does not tell.
    Finished {
        code: Option<i32>,
    },
    /// The text appeared.
    Found,
    TimedOut,
    /// The shell itself is gone.
    Exited(Exit),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub end: End,
    /// What was written since the command, or since the agent last typed.
    pub output: Text,
}

/// Why a command was not started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The shell is running something.
    Busy(String),
    /// Someone has begun to type a command and has not entered it.
    HalfTyped,
    /// The shell has ended, or the terminal is closed.
    Gone,
    /// A shell that can say neither when a command ends nor how.
    UnknownShell(String),
    /// The program reads nothing and there is too much for it already.
    InputFull,
}

type Reply<T> = oneshot::Sender<T>;

enum Op {
    Attach { view: ViewId, sink: Box<dyn Fn(ViewEvent) + Send> },
    Detach { view: ViewId },
    Ack { view: ViewId, offset: u64 },
    Resize { view: ViewId, size: Size, claim: Claim },
    Look(Look),
    Input { bytes: Vec<u8>, reply: Reply<Result<(), Refusal>> },
    Send { typed: Vec<Typed>, reply: Reply<Result<(), Refusal>> },
    Run { command: String, lines: usize, asker: Asker },
    Wait { text: Option<String>, lines: usize, until: Instant, reply: Reply<Report> },
    Text { lines: usize, reply: Reply<Text> },
    Status { reply: Reply<Status> },
    Close { reply: Reply<()> },
}

/// Who is told what became of a command for the shell.
enum Asker {
    /// Told once it is typed, or why it was not.
    Start(Reply<Result<(), Refusal>>),
    /// Told how it ended, or why it was not typed.
    End { until: Instant, reply: Reply<Result<Report, Refusal>> },
}

impl Asker {
    fn refuse(self, refusal: Refusal) {
        match self {
            Self::Start(reply) => drop(reply.send(Err(refusal))),
            Self::End { reply, .. } => drop(reply.send(Err(refusal))),
        }
    }
}

/// A handle to a running session. The session closes with the last of them.
#[derive(Debug, Clone)]
pub struct Session {
    ops: mpsc::UnboundedSender<Op>,
}

impl std::fmt::Debug for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Op")
    }
}

impl Session {
    /// Start a shell. `changed` hears of every new [`Status`].
    ///
    /// # Errors
    ///
    /// When there is no PTY to be had or the shell does not start.
    pub async fn start(
        library: Library,
        start: Start,
        changed: impl Fn(&Status) + Send + 'static,
    ) -> anyhow::Result<Self> {
        let (ops, queue) = mpsc::unbounded_channel();
        let (started, result) = oneshot::channel();
        std::thread::Builder::new().name("terminal".to_owned()).spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = started.send(Err(error.into()));
                    return;
                }
            };
            runtime.block_on(async {
                match Actor::start(library, start, Box::new(changed)) {
                    Ok(actor) => {
                        let _ = started.send(Ok(()));
                        actor.run(queue).await;
                    }
                    Err(error) => {
                        let _ = started.send(Err(error));
                    }
                }
            });
        })?;
        result.await.context("the terminal's thread ended")??;
        Ok(Self { ops })
    }

    /// Watch. The first event is a snapshot.
    pub fn attach(&self, view: ViewId, sink: impl Fn(ViewEvent) + Send + 'static) {
        self.send(Op::Attach { view, sink: Box::new(sink) });
    }

    pub fn detach(&self, view: ViewId) {
        self.send(Op::Detach { view });
    }

    /// The viewer has shown everything up to this offset. One that never says so is not
    /// sent much.
    pub fn ack(&self, view: ViewId, offset: u64) {
        self.send(Op::Ack { view, offset });
    }

    pub fn resize(&self, view: ViewId, size: Size, claim: Claim) {
        self.send(Op::Resize { view, size, claim });
    }

    pub fn set_look(&self, look: Look) {
        self.send(Op::Look(look));
    }

    /// The user's keys, as the window's terminal encoded them. They are on their way when
    /// this returns, before the outcome is waited for.
    pub fn input(&self, bytes: Vec<u8>) -> impl Future<Output = Result<(), Refusal>> + use<> {
        let (reply, answer) = oneshot::channel();
        self.send(Op::Input { bytes, reply });
        async { answer.await.unwrap_or(Err(Refusal::Gone)) }
    }

    /// What the agent types.
    ///
    /// # Errors
    ///
    /// When there is no one to read it.
    pub async fn type_in(&self, typed: Vec<Typed>) -> Result<(), Refusal> {
        self.ask(|reply| Op::Send { typed, reply }).await.unwrap_or(Err(Refusal::Gone))
    }

    /// Have the shell run a command, as soon as it is ready for one. It is asked for
    /// when this returns; what is returned is over once it is typed.
    ///
    /// # Errors
    ///
    /// When the shell is not free, or not one we can run it in.
    pub fn start_command(
        &self,
        command: String,
    ) -> impl Future<Output = Result<(), Refusal>> + use<> {
        let (reply, answer) = oneshot::channel();
        self.send(Op::Run { command, lines: 0, asker: Asker::Start(reply) });
        async { answer.await.unwrap_or(Err(Refusal::Gone)) }
    }

    /// Have the shell run a command and wait for its end.
    ///
    /// # Errors
    ///
    /// When the shell is not free, or not one we can follow.
    pub async fn run(
        &self,
        command: String,
        lines: usize,
        timeout: Duration,
    ) -> Result<Report, Refusal> {
        let until = Instant::now() + timeout;
        let run = |reply| Op::Run { command, lines, asker: Asker::End { until, reply } };
        self.ask(run).await.unwrap_or(Err(Refusal::Gone))
    }

    /// Wait until `text` appears or, without one, until the command that is running ends.
    /// The end of the command is the end of a wait for a text, too.
    pub async fn wait(
        &self,
        text: Option<String>,
        lines: usize,
        timeout: Duration,
    ) -> Result<Report, Refusal> {
        let until = Instant::now() + timeout;
        self.ask(|reply| Op::Wait { text, lines, until, reply }).await.ok_or(Refusal::Gone)
    }

    /// The end of the scrollback and the screen, or the screen of a full-screen program.
    pub async fn text(&self, lines: usize) -> Result<Text, Refusal> {
        self.ask(|reply| Op::Text { lines, reply }).await.ok_or(Refusal::Gone)
    }

    /// The status as it is now, which `changed` may be a moment behind of.
    pub async fn status(&self) -> Result<Status, Refusal> {
        self.ask(|reply| Op::Status { reply }).await.ok_or(Refusal::Gone)
    }

    /// Hang up on everything that runs in the terminal and wait until it is gone.
    pub async fn close(&self) {
        self.ask(|reply| Op::Close { reply }).await;
    }

    fn send(&self, op: Op) {
        // Closed already.
        let _ = self.ops.send(op);
    }

    async fn ask<T>(&self, op: impl FnOnce(Reply<T>) -> Op) -> Option<T> {
        let (reply, answer) = oneshot::channel();
        self.send(op(reply));
        answer.await.ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Typist {
    User,
    Agent,
}

/// A command the shell told of.
#[derive(Debug, Clone, Copy)]
struct Ran {
    /// Its output begins here.
    start: u64,
    end: Option<Ended>,
}

#[derive(Debug, Clone, Copy)]
struct Ended {
    at: u64,
    code: Option<i32>,
}

/// A command that waits for the shell to be ready for it.
struct Queued {
    command: String,
    lines: usize,
    asker: Asker,
}

struct Waiter {
    /// What was written before does not count.
    from: u64,
    lines: usize,
    until: Instant,
    want: Want,
}

enum Want {
    /// The end of the command typed at `from`.
    Command(Reply<Result<Report, Refusal>>),
    /// The end of whatever runs.
    Idle(Reply<Report>),
    Text {
        text: String,
        screen: Box<Emulator>,
        unread: bool,
        reply: Reply<Report>,
    },
}

struct Actor {
    library: Library,
    emulator: Emulator,
    /// None once the shell is gone.
    pty: Option<Pty>,
    child: Child,
    shell: Pid,
    kind: Kind,
    integrated: bool,
    secret: String,
    started: Instant,

    outbox: Vec<u8>,
    scanner: Scanner,
    recording: Recording,

    viewers: Viewers,
    size_owner: Option<ViewId>,
    unsent: Vec<u8>,
    sent_at: Option<Instant>,

    /// When the shell last told of a prompt.
    prompted: Option<Instant>,
    line_editor: LineEditor,
    at_prompt: bool,
    half_typed: bool,
    last_typist: Typist,
    /// Where the output stood when the agent last typed.
    agent_typed_at: u64,
    /// Until when a line that was entered counts as about to run, unless the shell says so.
    entered: Option<Instant>,
    ran: Option<Ran>,
    queued: Option<Queued>,
    waiters: Vec<Waiter>,
    /// When to see what the waiters wait for.
    check_at: Instant,
    /// Not before then for the sake of new output alone.
    rested_at: Instant,

    status: Status,
    reported: Status,
    report_after: Instant,
    changed: Box<dyn Fn(&Status) + Send>,
    look_at: Option<Instant>,
    /// The shell has ended; until then its last output is read.
    leaving: Option<(Instant, ExitStatus)>,
}

enum Step {
    Op(Option<Op>),
    Exited(std::io::Result<ExitStatus>),
    Wrote(std::io::Result<usize>),
    Read(std::io::Result<usize>),
    Time,
}

impl Actor {
    fn start(
        library: Library,
        start: Start,
        changed: Box<dyn Fn(&Status) + Send>,
    ) -> anyhow::Result<Self> {
        let emulator = Emulator::new(&library, start.size, SCROLLBACK_LINES, start.look)?;
        let mut secret = [0; 16];
        getrandom::fill(&mut secret).map_err(|error| anyhow::anyhow!("no randomness: {error}"))?;
        let secret: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();

        let kind = start.shell.kind();
        let integrated = start.integration.is_some() && kind.has_integration();
        let (args, added) = start.shell.start(start.integration.as_ref(), &secret, &start.env);
        let mut words = start.launcher;
        words.push(start.shell.program.clone().into());
        words.extend(args);

        let (pty, pts) = pty_process::open()?;
        pty.resize(pty_size(start.size))?;
        let child = Command::new(&words[0])
            .args(&words[1..])
            .env_clear()
            .envs(start.env)
            .env("SHELL", &start.shell.program)
            .envs(added)
            .current_dir(existing_dir(&start.cwd))
            .spawn(pts)
            .with_context(|| format!("cannot start {}", start.shell.program.display()))?;
        let shell = child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
        Ok(Self {
            library,
            emulator,
            pty: Some(pty),
            child,
            shell: shell.context("the shell ended at once")?,
            kind,
            integrated,
            scanner: Scanner::new(&secret),
            secret,
            started: Instant::now(),
            outbox: Vec::new(),
            recording: Recording::default(),
            viewers: Viewers::default(),
            size_owner: None,
            unsent: Vec::new(),
            sent_at: None,
            prompted: None,
            line_editor: LineEditor::Off,
            at_prompt: false,
            half_typed: false,
            last_typist: Typist::User,
            agent_typed_at: 0,
            entered: None,
            ran: None,
            queued: None,
            waiters: Vec::new(),
            check_at: Instant::now(),
            rested_at: Instant::now(),
            status: Status::default(),
            reported: Status::default(),
            report_after: Instant::now(),
            changed,
            look_at: None,
            leaving: None,
        })
    }

    async fn run(mut self, mut ops: mpsc::UnboundedReceiver<Op>) {
        let mut buffer = vec![0; READ_AT_ONCE];
        loop {
            self.on_time(Instant::now());
            self.report();
            let deadline = self.deadline();
            let paused = self.viewers.paused_until().is_some();
            let step = {
                let running = self.pty.is_some() && self.leaving.is_none();
                let (read, write) = self.pty.as_mut().map(Pty::split).unzip();
                let (child, outbox) = (&mut self.child, &self.outbox);
                // In this order: a program that never stops writing must not keep the rest
                // from its turn.
                tokio::select! {
                    biased;
                    op = ops.recv() => Step::Op(op),
                    status = child.wait(), if running => Step::Exited(status),
                    wrote = async { write.expect("checked").write(outbox).await },
                        if write.is_some() && !outbox.is_empty() => Step::Wrote(wrote),
                    read = async { read.expect("checked").read(&mut buffer).await },
                        if read.is_some() && !paused => Step::Read(read),
                    () = async { tokio::time::sleep_until(deadline.expect("checked")).await },
                        if deadline.is_some() => Step::Time,
                }
            };
            match step {
                Step::Op(Some(Op::Close { reply })) => {
                    self.hang_up().await;
                    let _ = reply.send(());
                    return;
                }
                Step::Op(None) => {
                    self.hang_up().await;
                    return;
                }
                Step::Op(Some(op)) => self.on_op(op),
                Step::Exited(status) => {
                    let status = status.unwrap_or_default();
                    self.leaving = Some((Instant::now() + LAST_WORDS, status));
                }
                Step::Wrote(Ok(count)) => {
                    self.outbox.drain(..count);
                }
                Step::Wrote(Err(_)) => self.outbox.clear(),
                Step::Read(Ok(count)) if count > 0 => self.on_output(&buffer[..count]),
                // No program has the terminal open. Linux says so with an error.
                Step::Read(_) => match self.leaving {
                    Some((_, status)) => self.on_end(status),
                    None => {
                        let status = self.child.wait().await.unwrap_or_default();
                        self.on_end(status);
                    }
                },
                Step::Time => {}
            }
        }
    }

    fn report(&mut self) {
        let now = Instant::now();
        if self.status == self.reported || self.report_after > now {
            return;
        }
        (self.changed)(&self.status);
        self.reported = self.status.clone();
        self.report_after = now + REPORT;
    }

    fn deadline(&self) -> Option<Instant> {
        let gathered = (!self.unsent.is_empty()).then(|| self.sent_at.map(|at| at + GATHER));
        [
            self.viewers.paused_until(),
            gathered.flatten(),
            self.look_at,
            self.queued.as_ref().map(|_| Instant::now() + TICK),
            self.leaving.map(|(until, _)| until),
            (self.status != self.reported).then_some(self.report_after),
            (!self.waiters.is_empty()).then_some(self.check_at),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn on_time(&mut self, now: Instant) {
        self.viewers.give_up_on_slow(now);
        if self.sent_at.is_none_or(|at| at + GATHER <= now) {
            self.flush();
        }
        if self.look_at.is_some_and(|at| at <= now) {
            self.look_at = None;
            self.look_at_programs();
        }
        if let Some((until, status)) = self.leaving
            && until <= now
            && self.pty.is_some()
            && self.viewers.paused_until().is_none()
        {
            self.on_end(status);
        }
        self.type_queued(now);
        if self.check_at <= now {
            self.check_waiters(now);
        }
    }

    fn on_op(&mut self, op: Op) {
        match op {
            Op::Attach { view, sink } => {
                self.viewers.add(view, sink);
                self.show(view);
            }
            Op::Detach { view } => {
                self.viewers.remove(view);
                if self.size_owner == Some(view) {
                    self.size_owner = None;
                }
            }
            Op::Ack { view, offset } => {
                if self.viewers.acked(view, offset) {
                    self.show(view);
                }
            }
            Op::Resize { view, size, claim } => self.on_resize(view, size, claim),
            Op::Look(look) => {
                let report = self.emulator.set_look(look);
                self.answer(&report);
            }
            Op::Input { bytes, reply } => {
                let typed = !is_focus_report(&bytes);
                let result = self.put(&bytes);
                if typed && result.is_ok() {
                    self.last_typist = Typist::User;
                    self.half_typed = self.at_prompt && !ends_line(&bytes);
                    self.on_enter(bytes.ends_with(b"\r"));
                }
                let _ = reply.send(result);
            }
            Op::Send { typed, reply } => {
                let _ = reply.send(self.on_typed(typed));
            }
            Op::Run { command, lines, asker } => self.on_run(command, lines, asker),
            Op::Wait { text, lines, until, reply } => self.on_wait(text, lines, until, reply),
            Op::Text { lines, reply } => {
                let _ = reply.send(last_lines(&self.emulator.text(), lines));
            }
            Op::Status { reply } => {
                if self.pty.is_some() {
                    self.look_at_programs();
                }
                let _ = reply.send(self.status.clone());
            }
            Op::Close { .. } => unreachable!("handled by the loop"),
        }
    }

    // Output

    fn on_output(&mut self, bytes: &[u8]) {
        let found = self.scanner.read(bytes);
        self.recording.push(bytes);
        let written = self.emulator.write(bytes);
        self.answer(&written.replies);
        if written.title_changed {
            self.status.title = shown_title(&self.emulator.title());
        }
        if self.viewers.listening() {
            self.unsent.extend_from_slice(bytes);
        }
        if written.lost {
            for view in self.viewers.live() {
                self.show(view);
            }
        }
        if self.unsent.len() >= GATHER_BYTES {
            self.flush();
        }
        for waiter in &mut self.waiters {
            if let Want::Text { screen, unread, .. } = &mut waiter.want {
                screen.write(bytes);
                *unread = true;
                self.check_at = self.check_at.min(self.rested_at.max(Instant::now()));
            }
        }
        for found in found {
            self.on_mark(found);
        }
        if self.look_at.is_none() && self.pty.is_some() {
            self.look_at = Some(Instant::now() + LOOK_AGAIN);
        }
    }

    fn flush(&mut self) {
        if self.unsent.is_empty() {
            return;
        }
        let data = std::mem::take(&mut self.unsent);
        self.viewers.output(self.recording.end(), &data);
        self.sent_at = Some(Instant::now());
    }

    fn show(&mut self, view: ViewId) {
        self.flush();
        let snapshot = self.emulator.snapshot();
        self.viewers.snapshot(view, self.recording.end(), self.emulator.size(), snapshot);
    }

    fn on_resize(&mut self, view: ViewId, size: Size, claim: Claim) {
        if claim == Claim::IfFree && self.size_owner.is_some_and(|owner| owner != view) {
            return;
        }
        self.size_owner = Some(view);
        let size = Size { cols: size.cols.clamp(2, 1000), rows: size.rows.clamp(1, 500) };
        if size == self.emulator.size() {
            return;
        }
        self.flush();
        let report = self.emulator.resize(size);
        if let Some(pty) = &self.pty
            && let Err(error) = pty.resize(pty_size(size))
        {
            tracing::warn!(%error, "cannot resize a terminal");
        }
        self.answer(&report);
        let cursor = self.emulator.cursor();
        self.viewers.resized(self.recording.end(), size, cursor);
    }

    fn on_end(&mut self, status: ExitStatus) {
        use std::os::unix::process::ExitStatusExt as _;

        self.flush();
        self.pty = None;
        self.leaving = None;
        self.look_at = None;
        self.outbox.clear();
        self.check_at = Instant::now();
        self.status.exited = Some(Exit { code: status.code(), signal: status.signal() });
        self.status.running = None;
        self.status.by_agent = false;
        if let Some(queued) = self.queued.take() {
            queued.asker.refuse(Refusal::Gone);
        }
    }

    async fn hang_up(&mut self) {
        if self.pty.is_none() {
            return;
        }
        let foreground = self.foreground();
        self.pty = None;
        let kill_at = Instant::now() + TO_LEAVE;
        let mut signal = Signal::HUP;
        let mut left = process::signal_session(self.shell, foreground, signal);
        while left || matches!(self.child.try_wait(), Ok(None)) {
            tokio::time::sleep(TICK).await;
            if signal == Signal::HUP && Instant::now() >= kill_at {
                signal = Signal::KILL;
            } else if Instant::now() >= kill_at + TO_LEAVE {
                tracing::warn!("processes of a closed terminal are still there");
                break;
            }
            // Again to the same: a program may have been started in between.
            left = process::signal_session(self.shell, foreground, signal);
        }
    }

    // Input

    fn put(&mut self, bytes: &[u8]) -> Result<(), Refusal> {
        if self.pty.is_none() {
            return Err(Refusal::Gone);
        }
        if self.outbox.len() + bytes.len() > INPUT_LIMIT {
            return Err(Refusal::InputFull);
        }
        self.outbox.extend_from_slice(bytes);
        Ok(())
    }

    /// Of the terminal itself, to a question of the program's.
    fn answer(&mut self, reply: &[u8]) {
        if self.pty.is_some() && self.outbox.len() + reply.len() <= REPLIES_LIMIT {
            self.outbox.extend_from_slice(reply);
        }
    }

    fn on_typed(&mut self, typed: Vec<Typed>) -> Result<(), Refusal> {
        let application_cursor = self.emulator.mode(Mode::CursorKeys);
        let bracketed = self.emulator.mode(Mode::BracketedPaste);
        let mut bytes = Vec::new();
        let mut entered = false;
        for part in &typed {
            entered = matches!(part, Typed::Key(key) if key.is_enter());
            match part {
                Typed::Text(text) => {
                    let text = keys::typed(text);
                    bytes.extend(keys::pasted(&text, bracketed && text.contains(['\n', '\t'])));
                }
                Typed::Key(key) => bytes.extend(key.bytes(application_cursor)),
            }
        }
        self.put(&bytes)?;
        self.half_typed = self.at_prompt && !ends_line(&bytes);
        self.by_agent(entered);
        Ok(())
    }

    fn by_agent(&mut self, entered: bool) {
        self.last_typist = Typist::Agent;
        self.agent_typed_at = self.recording.end();
        self.on_enter(entered);
    }

    // Commands

    /// A shell that reports its commands says soon what it made of a line; one that does
    /// not gets a moment.
    fn on_enter(&mut self, entered: bool) {
        let grace = if self.integrated { 10 * LINE_EDITOR } else { LINE_EDITOR };
        self.entered = entered.then(|| Instant::now() + grace);
    }

    fn on_mark(&mut self, found: Found) {
        self.check_at = Instant::now();
        match found.mark {
            Mark::Started => {
                self.entered = None;
                self.at_prompt = false;
                self.half_typed = false;
                // bash marks every line of a command pasted as several.
                if self.ran.as_ref().is_none_or(|ran| ran.end.is_some()) {
                    self.ran = Some(Ran { start: found.end, end: None });
                }
            }
            Mark::Ended(code) => {
                let ended = Some(Ended { at: found.start, code: Some(code) });
                match &mut self.ran {
                    Some(ran) if ran.end.is_none() => ran.end = ended,
                    // The shell could not make sense of the line and started nothing.
                    _ if self.last_typist == Typist::Agent && self.at_prompt => {
                        self.ran = Some(Ran { start: self.agent_typed_at, end: ended });
                    }
                    _ => {}
                }
            }
            Mark::Prompt(line_editor) => {
                self.line_editor = line_editor;
                if let Some(ran) = &mut self.ran {
                    ran.end.get_or_insert(Ended { at: found.start, code: None });
                }
                // The line may have been typed ahead: the shell reads it only now, unless the
                // program before took it.
                if self.prompted.is_some() && self.entered.is_some() {
                    self.entered = Some(Instant::now() + LINE_EDITOR);
                }
                self.prompted = Some(Instant::now());
                self.at_prompt = true;
                self.half_typed = false;
                self.status.running = None;
                self.status.by_agent = false;
            }
        }
    }

    fn foreground(&self) -> Option<Pid> {
        tcgetpgrp(self.pty.as_ref()?).ok()
    }

    /// What has the terminal, when it is not the shell waiting for a command.
    fn running(&self) -> Option<String> {
        let foreground = self.foreground()?;
        let in_command = self.prompted.is_some() && !self.at_prompt;
        if foreground == self.shell && !in_command {
            return None;
        }
        Some(process::name(foreground).unwrap_or_else(|| "a program".to_owned()))
    }

    fn look_at_programs(&mut self) {
        // The startup files of the shell run programs, too.
        if self.starting() && self.started.elapsed() < FIRST_PROMPT {
            return;
        }
        self.status.running = self.running();
        self.status.by_agent = self.status.running.is_some() && self.last_typist == Typist::Agent;
    }

    fn on_run(&mut self, command: String, lines: usize, asker: Asker) {
        let refusal = if self.pty.is_none() {
            Some(Refusal::Gone)
        } else if let Some(queued) = &self.queued {
            Some(Refusal::Busy(queued.command.clone()))
        } else if let Some(program) = self.running().filter(|_| !self.starting()) {
            Some(Refusal::Busy(program))
        } else {
            self.half_typed.then_some(Refusal::HalfTyped)
        };
        match refusal {
            None => {
                let command = keys::typed(command.trim());
                self.queued = Some(Queued { command, lines, asker });
            }
            Some(refusal) => asker.refuse(refusal),
        }
    }

    fn starting(&self) -> bool {
        self.integrated && self.prompted.is_none()
    }

    fn type_queued(&mut self, now: Instant) {
        let Some(queued) = &self.queued else { return };
        if matches!(&queued.asker, Asker::End { until, .. } if *until <= now) {
            if let Some(Queued { asker: Asker::End { reply, .. }, .. }) = self.queued.take() {
                let _ =
                    reply.send(Ok(Report { end: End::TimedOut, output: self.output_since(0, 0) }));
            }
            return;
        }
        if self.starting() {
            if now < self.started + FIRST_PROMPT {
                return;
            }
            // The startup files went another way, say to another shell.
            self.integrated = false;
        }
        let editor_by = match (self.prompted, self.line_editor) {
            (Some(prompted), LineEditor::On) if self.integrated => {
                prompted + LINE_EDITOR_AFTER_PROMPT
            }
            (Some(prompted), LineEditor::Off) if self.integrated => prompted,
            _ => self.started + LINE_EDITOR,
        };
        if !self.line_editor_is_on() && now < editor_by {
            return;
        }
        let Some(Queued { command, lines, asker }) = self.queued.take() else { return };
        // The mode alone may be of a prompt drawn before there was an editor.
        let bracketed = self.emulator.mode(Mode::BracketedPaste)
            && (!self.integrated || self.line_editor == LineEditor::On);
        let plain = !command.contains(['\n', '\t']);
        let bytes = if self.integrated && (bracketed || plain) {
            Ok(keys::pasted(&command, bracketed))
        } else {
            let name = process::name(self.shell).unwrap_or_default();
            let kind = if self.integrated { self.kind } else { Kind::of(&name) };
            let line = kind.marked(&command, &self.secret);
            line.map(|line| keys::pasted(&line, bracketed)).ok_or(Refusal::UnknownShell(name))
        };
        let put = bytes.and_then(|mut bytes| {
            bytes.push(b'\r');
            self.put(&bytes)
        });
        match put {
            Ok(()) => {
                self.by_agent(true);
                match asker {
                    Asker::Start(reply) => drop(reply.send(Ok(()))),
                    Asker::End { until, reply } => {
                        let want = Want::Command(reply);
                        self.waiters.push(Waiter { from: self.agent_typed_at, lines, until, want });
                        self.check_at = Instant::now();
                    }
                }
            }
            Err(refusal) => asker.refuse(refusal),
        }
    }

    fn line_editor_is_on(&self) -> bool {
        self.pty.as_ref().and_then(|pty| tcgetattr(pty).ok()).is_some_and(|modes| {
            !modes.local_modes.intersects(LocalModes::ICANON | LocalModes::ECHO)
        })
    }

    fn on_wait(
        &mut self,
        text: Option<String>,
        lines: usize,
        until: Instant,
        reply: Reply<Report>,
    ) {
        // The echo of a command is not what one waits for.
        let from = match self.ran {
            Some(ran) if ran.start >= self.agent_typed_at || ran.end.is_none() => ran.start,
            _ => self.agent_typed_at,
        }
        .max(if self.last_typist == Typist::Agent { self.agent_typed_at } else { 0 });
        let want = match text {
            None => Want::Idle(reply),
            Some(text) => match self.screen_since(from) {
                Ok(screen) => Want::Text { text, screen: Box::new(screen), unread: true, reply },
                Err(error) => {
                    tracing::error!(%error, "cannot wait for a text");
                    return;
                }
            },
        };
        self.waiters.push(Waiter { from, lines, until, want });
        self.check_at = Instant::now();
    }

    /// Whether nothing runs, nor is about to.
    fn idle(&self, now: Instant) -> bool {
        self.queued.is_none()
            && self.entered.is_none_or(|until| until <= now)
            && !self.starting()
            && self.running().is_none()
    }

    fn check_waiters(&mut self, now: Instant) {
        if self.waiters.is_empty() {
            self.check_at = now + LOOK_AGAIN;
            return;
        }
        let exited = self.status.exited;
        let idle = exited.is_none() && self.idle(now);
        let ran = self.ran;
        for mut waiter in std::mem::take(&mut self.waiters) {
            let ended = ran.filter(|ran| ran.start >= waiter.from).and_then(|ran| ran.end);
            let finished = End::Finished { code: ended.and_then(|ended| ended.code) };
            let found = match &mut waiter.want {
                Want::Text { text, screen, unread, .. } if *unread => {
                    *unread = false;
                    screen.text().contains(&*text)
                }
                _ => false,
            };
            let end = match &waiter.want {
                _ if found => Some(End::Found),
                Want::Command(_) if ended.is_some() => Some(finished),
                Want::Idle(_) | Want::Text { .. } if idle => Some(finished),
                _ => exited.map(End::Exited),
            };
            let Some(end) = end.or((waiter.until <= now).then_some(End::TimedOut)) else {
                self.waiters.push(waiter);
                continue;
            };
            let from = ran.map(|ran| ran.start).filter(|start| *start >= waiter.from);
            let to = ended.map_or(u64::MAX, |ended| ended.at);
            let output = self.output(from.unwrap_or(waiter.from), to, waiter.lines);
            let report = Report { end, output };
            match waiter.want {
                Want::Command(reply) => {
                    let _ = reply.send(Ok(report));
                }
                Want::Idle(reply) | Want::Text { reply, .. } => {
                    let _ = reply.send(report);
                }
            }
        }
        // Reading a long screen takes milliseconds, and a flood of output must not make
        // that all we do.
        self.rested_at = Instant::now() + TICK.max(4 * now.elapsed());
        let until = self.waiters.iter().map(|waiter| waiter.until);
        self.check_at = until.chain([now + LOOK_AGAIN]).min().expect("there is one");
    }

    // Text

    fn output_since(&self, from: u64, lines: usize) -> Text {
        self.output(from, u64::MAX, lines)
    }

    fn output(&self, from: u64, to: u64, lines: usize) -> Text {
        let (bytes, lost) = self.recording.between(from, to);
        let bytes = if self.kind == Kind::Zsh { without_prompt_sp(&bytes) } else { &bytes };
        match self.screen_of(bytes) {
            Ok(mut screen) => Text { lost, ..last_lines(&screen.text(), lines) },
            Err(error) => {
                tracing::error!(%error, "cannot read a terminal's output");
                Text { lost: true, ..Text::default() }
            }
        }
    }

    fn screen_since(&self, from: u64) -> anyhow::Result<Emulator> {
        self.screen_of(&self.recording.between(from, u64::MAX).0)
    }

    fn screen_of(&self, bytes: &[u8]) -> anyhow::Result<Emulator> {
        let size = self.emulator.size();
        let mut screen = Emulator::new(&self.library, size, SCROLLBACK_LINES, Look::default())?;
        screen.write(bytes);
        Ok(screen)
    }
}

fn pty_size(size: Size) -> pty_process::Size {
    pty_process::Size::new(size.rows, size.cols)
}

fn last_lines(text: &str, count: usize) -> Text {
    let text = text.trim_end();
    let lines: Vec<&str> = text.lines().collect();
    let omitted = lines.len().saturating_sub(count);
    Text { text: lines[omitted..].join("\n"), omitted, lost: false }
}

/// The window tells a program that asked when it gains and loses the focus. No one typed
/// that.
fn is_focus_report(bytes: &[u8]) -> bool {
    matches!(bytes, b"\x1b[I" | b"\x1b[O")
}

/// Enter, Ctrl+C, Ctrl+D or Ctrl+U: the shell's line is empty after it.
fn ends_line(bytes: &[u8]) -> bool {
    matches!(bytes.last(), Some(b'\r' | b'\n' | 0x03 | 0x04 | 0x15))
}

/// A program writes there what it likes, and people read it as the name of a tab.
fn shown_title(title: &str) -> String {
    let unseen = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    title.chars().filter(|c| !unseen(*c)).take(MAX_TITLE).collect::<String>().trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_shown_without_tricks() {
        assert_eq!(shown_title(" ~/work\u{202e}gpj.\u{7}exe "), "~/workgpj.exe");
        assert_eq!(shown_title(&"x".repeat(5000)).len(), MAX_TITLE);
    }

    #[test]
    fn the_last_lines_say_how_many_were_before() {
        let text = last_lines("a\nb\nc\n\n", 2);
        assert_eq!((text.text.as_str(), text.omitted), ("b\nc", 1));
        assert_eq!(last_lines("", 5), Text::default());
    }
}
