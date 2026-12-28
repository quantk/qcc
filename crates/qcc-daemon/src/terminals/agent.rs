//! What agents do with terminals: `qcc terminal`.

use std::time::Duration;

use qcc_domain::ThreadId;
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    TERMINAL_LINES, TERMINAL_TIMEOUT_MAX_MS, TERMINAL_TIMEOUT_MS, Terminal, TerminalAgentParams,
    TerminalCommand, TerminalKeys, TerminalOpener, TerminalOutcome, TerminalPermission,
    TerminalQuestion, TerminalReport, TerminalText, TerminalWish,
};
use qcc_terminal::{End, Report, Session, Text, Typed};
use tokio::sync::oneshot;
use tokio::time::Instant;

use super::{FIRST_SIZE, Terminals, failed, no_such_terminal, refused};

const MAX_NAME: usize = 40;

/// A terminal as an agent addresses it.
struct Target {
    id: String,
    number: u32,
    session: Session,
}

impl Terminals {
    pub(super) async fn agent(&self, p: TerminalAgentParams) -> Result<TerminalReport, RpcError> {
        let TerminalAgentParams { thread_id: thread, caller, command, timeout_ms } = p;
        if caller.is_some_and(|caller| caller != thread) {
            return Err(failed("an agent can use the terminals of its own thread only"));
        }
        self.directory(&thread).await?;
        self.refresh(&thread).await;
        let timeout_ms = timeout_ms.unwrap_or(TERMINAL_TIMEOUT_MS).min(TERMINAL_TIMEOUT_MAX_MS);
        let until = Instant::now() + Duration::from_millis(timeout_ms);
        let lines = |lines: Option<u32>| lines.unwrap_or(TERMINAL_LINES) as usize;

        match command {
            TerminalCommand::List => Ok(self.agent_list(&thread)),
            TerminalCommand::Open { name, command } => {
                let opened = self.agent_open(&thread, name).await?;
                let number = opened.number;
                let message = match command {
                    Some(command) => {
                        opened.session.start_command(command).await.map_err(|refusal| {
                            let why = refused(&refusal).message;
                            failed(format!(
                                "opened terminal {number}, but the command was not started: {why}"
                            ))
                        })?;
                        format!("Opened terminal {number} and started the command in it.")
                    }
                    None => format!("Opened terminal {number}."),
                };
                Ok(report(message, TerminalOutcome::Done, Some(number)))
            }
            TerminalCommand::Run { terminal, command, lines: wanted } => {
                if command.trim().is_empty() {
                    return Err(RpcError::new(codes::INVALID_PARAMS, "there is no command"));
                }
                let target = match terminal {
                    Some(terminal) => self.target(&thread, Some(&terminal))?,
                    None => match self.free(&thread) {
                        Some(free) => free,
                        None => self.agent_open(&thread, None).await?,
                    },
                };
                let wish = TerminalWish::Run { command: command.clone() };
                self.allowed(&target, wish, until).await?;
                let _waiting = Waiting::new(self, &target.id);
                let left = until.saturating_duration_since(Instant::now());
                let ran = target.session.run(command, lines(wanted), left).await;
                Ok(told(ran.map_err(|refusal| refused(&refusal))?, target.number, None))
            }
            TerminalCommand::Send { terminal, input } => {
                let typed = input.iter().map(typed).collect::<Result<Vec<_>, _>>()?;
                let target = self.target(&thread, terminal.as_deref())?;
                self.allowed(&target, TerminalWish::Send { input }, until).await?;
                target.session.type_in(typed).await.map_err(|refusal| refused(&refusal))?;
                let message = format!("Typed in terminal {}.", target.number);
                Ok(report(message, TerminalOutcome::Done, Some(target.number)))
            }
            TerminalCommand::Output { terminal, lines: wanted } => {
                let target = self.target(&thread, terminal.as_deref())?;
                let text = target.session.text(lines(wanted)).await;
                let text = text.map_err(|refusal| refused(&refusal))?;
                let message = self.describe(&target)?;
                let report = report(message, TerminalOutcome::Done, Some(target.number));
                Ok(TerminalReport { output: Some(output(text)), ..report })
            }
            TerminalCommand::Wait { terminal, text, lines: wanted } => {
                let target = self.target(&thread, terminal.as_deref())?;
                let _waiting = Waiting::new(self, &target.id);
                let left = until.saturating_duration_since(Instant::now());
                let waited = target.session.wait(text.clone(), lines(wanted), left).await;
                Ok(told(waited.map_err(|refusal| refused(&refusal))?, target.number, text))
            }
            TerminalCommand::Close { terminal } => {
                let target = self.target(&thread, terminal.as_deref())?;
                self.allowed(&target, TerminalWish::Close, until).await?;
                self.close(&target.id).await;
                let message = format!("Closed terminal {}.", target.number);
                Ok(report(message, TerminalOutcome::Done, Some(target.number)))
            }
        }
    }

    /// See what runs in the thread's terminals now: an agent asks right after it has started
    /// something.
    async fn refresh(&self, thread: &ThreadId) {
        let sessions: Vec<(String, Session)> = {
            let state = self.state();
            let entries = state.terminals.iter().filter(|e| e.info.thread_id == *thread);
            entries.map(|entry| (entry.info.id.clone(), entry.session.clone())).collect()
        };
        for (id, session) in sessions {
            if let Ok(status) = session.status().await {
                self.state().change(&id, |entry| entry.status = status);
            }
        }
    }

    fn agent_list(&self, thread: &ThreadId) -> TerminalReport {
        let state = self.state();
        let entries = state.terminals.iter().filter(|entry| entry.info.thread_id == *thread);
        let terminals: Vec<Terminal> = entries.map(|entry| entry.info.clone()).collect();
        let message = match terminals.len() {
            0 => "The thread has no terminals.".to_owned(),
            1 => "1 terminal.".to_owned(),
            count => format!("{count} terminals."),
        };
        TerminalReport { terminals, ..report(message, TerminalOutcome::Done, None) }
    }

    async fn agent_open(
        &self,
        thread: &ThreadId,
        name: Option<String>,
    ) -> Result<Target, RpcError> {
        let name = name.map(|name| checked_name(&name)).transpose()?;
        if let Some(name) = &name
            && self.state().terminals.iter().any(|entry| {
                entry.info.thread_id == *thread && entry.info.name.as_ref() == Some(name)
            })
        {
            return Err(failed(format!("there is a terminal {name} already")));
        }
        let opened = self.open(thread.clone(), FIRST_SIZE, TerminalOpener::Agent, name).await?;
        self.used(&opened.id)
    }

    /// Note that the agent has turned to this one.
    fn used(&self, id: &str) -> Result<Target, RpcError> {
        let mut state = self.state();
        state.clock += 1;
        let clock = state.clock;
        let entry = state.entry(id).ok_or_else(no_such_terminal)?;
        entry.used_by_agent = clock;
        let (number, session) = (entry.info.number, entry.session.clone());
        Ok(Target { id: id.to_owned(), number, session })
    }

    /// The terminal an agent means.
    fn target(&self, thread: &ThreadId, which: Option<&str>) -> Result<Target, RpcError> {
        let id = {
            let state = self.state();
            let mut entries = state.terminals.iter().filter(|e| e.info.thread_id == *thread);
            let found = match which {
                Some(which) => {
                    let number = which.trim_start_matches('#').parse().ok();
                    entries.find(|entry| {
                        Some(entry.info.number) == number
                            || entry.info.name.as_deref() == Some(which)
                    })
                }
                None => {
                    let entries: Vec<_> = entries.collect();
                    let last = entries.iter().max_by_key(|entry| entry.used_by_agent);
                    last.filter(|last| entries.len() == 1 || last.used_by_agent > 0).copied()
                }
            };
            let missing = || {
                failed(match which {
                    Some(which) => {
                        format!(
                            "the thread has no terminal {which}; `qcc terminal list` shows them"
                        )
                    }
                    None => "which terminal? `qcc terminal list` shows them".to_owned(),
                })
            };
            found.ok_or_else(missing)?.info.id.clone()
        };
        self.used(&id)
    }

    /// One of the agent's own whose shell waits for a command, the one used last first.
    fn free(&self, thread: &ThreadId) -> Option<Target> {
        let id = {
            let state = self.state();
            let free = state.terminals.iter().filter(|entry| {
                let info = &entry.info;
                info.thread_id == *thread
                    && info.opened_by == TerminalOpener::Agent
                    // One with a name was opened for something.
                    && info.name.is_none()
                    && info.running.is_none()
                    && info.exited.is_none()
                    && entry.waiting == 0
            });
            free.max_by_key(|entry| entry.used_by_agent)?.info.id.clone()
        };
        self.used(&id).ok()
    }

    fn describe(&self, target: &Target) -> Result<String, RpcError> {
        let mut state = self.state();
        let info = &state.entry(&target.id).ok_or_else(no_such_terminal)?.info;
        let number = info.number;
        Ok(match (&info.running, &info.exited) {
            (_, Some(_)) => format!("Terminal {number}: the shell has ended."),
            (Some(program), None) => format!("Terminal {number}: {program} is running."),
            (None, None) => format!("Terminal {number}: the shell waits for a command."),
        })
    }

    /// Wait for the user's leave, where the agent needs it.
    async fn allowed(
        &self,
        target: &Target,
        wish: TerminalWish,
        until: Instant,
    ) -> Result<(), RpcError> {
        let number = target.number;
        let (question, answer) = {
            let mut state = self.state();
            let entry = state.entry(&target.id).ok_or_else(no_such_terminal)?;
            if entry.info.shared {
                return Ok(());
            }
            if entry.info.question.is_some() {
                return Err(failed(format!(
                    "the user has not answered your last request for terminal {number} yet"
                )));
            }
            if let (TerminalWish::Run { .. }, Some(program)) = (&wish, &entry.info.running) {
                return Err(refused(&qcc_terminal::Refusal::Busy(program.clone())));
            }
            if state.windows.is_empty() {
                return Err(failed(format!(
                    "terminal {number} is the user's, and the qcc app, where they could allow \
                     this, is not open. You can open a terminal of your own"
                )));
            }
            state.last_question += 1;
            let question = state.last_question;
            let (sender, answer) = oneshot::channel();
            state.change(&target.id, |entry| {
                entry.info.question = Some(TerminalQuestion { id: question, wants: wish });
                entry.answer = Some(sender);
            });
            (Question { terminals: self, terminal: &target.id, question }, answer)
        };
        let answer = tokio::time::timeout_at(until, answer).await;
        drop(question);
        match answer {
            Ok(Ok(TerminalPermission::Once | TerminalPermission::Always)) => Ok(()),
            Ok(Ok(TerminalPermission::No)) => Err(failed(format!(
                "the user does not want you to do this in terminal {number}. It is theirs; do \
                 not try again, and use one of your own"
            ))),
            Ok(Err(_)) => Err(no_such_terminal()),
            Err(_) => Err(failed(format!(
                "terminal {number} is the user's, and they have not answered whether you may do \
                 this in it. Nothing was typed"
            ))),
        }
    }
}

/// The user's answer is waited for as long as this lives.
struct Question<'a> {
    terminals: &'a Terminals,
    terminal: &'a str,
    question: u32,
}

impl Drop for Question<'_> {
    fn drop(&mut self) {
        self.terminals.state().change(self.terminal, |entry| {
            if entry.info.question.as_ref().is_some_and(|q| q.id == self.question) {
                entry.info.question = None;
                entry.answer = None;
            }
        });
    }
}

/// The agent waits for something in a terminal as long as this lives.
struct Waiting<'a> {
    terminals: &'a Terminals,
    terminal: &'a str,
}

impl<'a> Waiting<'a> {
    fn new(terminals: &'a Terminals, terminal: &'a str) -> Self {
        terminals.state().change(terminal, |entry| entry.waiting += 1);
        Self { terminals, terminal }
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.terminals.state().change(self.terminal, |entry| entry.waiting -= 1);
    }
}

fn report(message: String, outcome: TerminalOutcome, terminal: Option<u32>) -> TerminalReport {
    TerminalReport {
        message,
        outcome,
        terminal,
        exit_code: None,
        output: None,
        terminals: Vec::new(),
    }
}

fn output(text: Text) -> TerminalText {
    let omitted = u32::try_from(text.omitted).unwrap_or(u32::MAX);
    TerminalText { text: text.text, omitted, lost: text.lost }
}

/// What a wait for `text`, or for the end of a command, came to.
fn told(waited: Report, number: u32, text: Option<String>) -> TerminalReport {
    let Report { end, output: written } = waited;
    let mut exit_code = None;
    let (message, outcome) = match end {
        End::Finished { code } => {
            exit_code = code;
            let mut message = match code {
                Some(code) => {
                    format!("The command in terminal {number} ended with exit code {code}.")
                }
                None => format!("Nothing runs in terminal {number} any more."),
            };
            if text.is_some() {
                message.push_str(" The text did not appear.");
            }
            (message, TerminalOutcome::Finished)
        }
        End::Found => (format!("The text appeared in terminal {number}."), TerminalOutcome::Found),
        End::TimedOut => (
            format!(
                "The time is up, and what runs in terminal {number} goes on. `qcc terminal wait \
                 -t {number}` waits longer, `qcc terminal send -t {number} --key Ctrl+C` stops it."
            ),
            TerminalOutcome::TimedOut,
        ),
        End::Exited(exit) => {
            exit_code = exit.code;
            (format!("The shell of terminal {number} has ended."), TerminalOutcome::Exited)
        }
    };
    TerminalReport {
        exit_code,
        output: Some(output(written)),
        ..report(message, outcome, Some(number))
    }
}

fn typed(keys: &TerminalKeys) -> Result<Typed, RpcError> {
    Ok(match keys {
        TerminalKeys::Text(text) => Typed::Text(text.clone()),
        TerminalKeys::Key(name) => {
            let key = name.parse().map_err(|error: qcc_terminal::ParseKeyError| {
                RpcError::new(codes::INVALID_PARAMS, error.to_string())
            })?;
            Typed::Key(key)
        }
    })
}

fn checked_name(name: &str) -> Result<String, RpcError> {
    let name = name.trim();
    let plain = |c: char| !c.is_control() && !c.is_whitespace();
    let fits = (1..=MAX_NAME).contains(&name.chars().count());
    if !fits || !name.chars().all(plain) || name.parse::<u32>().is_ok() {
        return Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!("a name is one word of up to {MAX_NAME} characters and not a number"),
        ));
    }
    Ok(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_pass_for_a_number_or_a_sentence() {
        assert_eq!(checked_name(" dev-server ").unwrap(), "dev-server");
        for name in ["", "3", "two words", "a\nb", &"x".repeat(MAX_NAME + 1)] {
            assert!(checked_name(name).is_err(), "{name:?}");
        }
    }
}
