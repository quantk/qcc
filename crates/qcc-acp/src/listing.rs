//! Models of an agent that tells them only in a session: one is started, asked for its `model`
//! option and for the effort levels of each model, and closed. The process is left to exit by
//! itself once its input closes, so that it can remove what the session left behind.

use std::collections::HashMap;

use qcc_plugin_sdk::json::str_field;
use qcc_plugin_sdk::jsonrpc::{Incoming, Peer, RpcError};
use qcc_plugin_sdk::lines::{LineBuffer, Tail};
use qcc_plugin_sdk::prelude::*;
use qcc_plugin_sdk::stdio::exit_reason;
use serde_json::{Value, json};

/// How long a listing may take; an agent's cold start can be tens of seconds.
const TIMEOUT_MS: u64 = 60_000;
const STDERR_TAIL_BYTES: usize = 4096;
/// Models whose effort levels are asked for, one request each.
const MAX_MODELS: usize = 200;

enum Step {
    Initialize,
    NewSession,
    /// The model of this index was selected.
    Select(usize),
}

struct Offered {
    value: String,
    info: ModelInfo,
}

/// The conversation of one listing.
pub(crate) struct Listing {
    agent: &'static str,
    cwd: String,
    model_id: fn(&str) -> String,
    peer: Peer<Step>,
    session: String,
    option: String,
    /// What the session ran before any model was selected.
    current: String,
    offered: Vec<Offered>,
}

#[derive(Default)]
pub(crate) struct Reaction {
    pub writes: Vec<String>,
    pub answer: Option<Result<Vec<ModelInfo>, String>>,
}

impl Listing {
    pub(crate) fn new(
        agent: &'static str,
        cwd: String,
        model_id: fn(&str) -> String,
    ) -> (Self, String) {
        let mut peer = Peer::default();
        let initialize = peer.request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": {"readTextFile": false, "writeTextFile": false},
                    "terminal": false,
                },
                "clientInfo": {"name": "qcc", "version": env!("CARGO_PKG_VERSION")},
            }),
            Step::Initialize,
        );
        let listing = Self {
            agent,
            cwd,
            model_id,
            peer,
            session: String::new(),
            option: String::new(),
            current: String::new(),
            offered: Vec::new(),
        };
        (listing, initialize)
    }

    pub(crate) fn on_line(&mut self, line: &str) -> Reaction {
        let mut reaction = Reaction::default();
        match self.peer.classify(line) {
            Incoming::Response { tag, result } => self.response(tag, result, &mut reaction),
            Incoming::Request { id, method, .. } => {
                reaction.writes.push(self.peer.refuse(&id, &method));
            }
            Incoming::Notification { .. } | Incoming::Unknown(_) => {}
        }
        reaction
    }

    fn response(&mut self, step: Step, result: Result<Value, RpcError>, reaction: &mut Reaction) {
        match (step, result) {
            (Step::Initialize, Ok(_)) => reaction.writes.push(self.peer.request(
                "session/new",
                json!({"cwd": self.cwd, "mcpServers": []}),
                Step::NewSession,
            )),
            (Step::NewSession, Ok(result)) => {
                self.session = str_field(&result, "sessionId").to_owned();
                let Some(option) = option(&result, "model") else {
                    reaction.answer = Some(Ok(Vec::new()));
                    return;
                };
                self.option = str_field(option, "id").to_owned();
                self.current = str_field(option, "currentValue").to_owned();
                self.learn(&result);
                self.select(0, reaction);
            }
            (Step::Initialize | Step::NewSession, Err(error)) => {
                reaction.answer = Some(Err(format!(
                    "{} refused to start a session: {}",
                    self.agent, error.message
                )));
            }
            // A model that cannot be selected keeps no effort levels.
            (Step::Select(index), result) => {
                if let Ok(result) = result {
                    self.learn(&result);
                    self.effort(index, &result);
                }
                self.select(index + 1, reaction);
            }
        }
    }

    /// Adds the models not seen yet: an agent may load some providers after its first answer.
    fn learn(&mut self, result: &Value) {
        let Some(option) = option(result, "model") else { return };
        for (group, entry) in entries(&option["options"]) {
            let value = str_field(entry, "value");
            if value.is_empty() || self.offered.iter().any(|known| known.value == value) {
                continue;
            }
            let id = (self.model_id)(value);
            let name = match (str_field(entry, "name"), group) {
                ("", _) => id.clone(),
                (name, Some(group)) => format!("{name} ({group})"),
                (name, None) => name.to_owned(),
            };
            self.offered.push(Offered {
                value: value.to_owned(),
                info: ModelInfo {
                    id,
                    name,
                    description: None,
                    is_default: value == self.current,
                    efforts: Vec::new(),
                    default_effort: None,
                },
            });
        }
    }

    /// The effort levels the session offers once the model of `index` is selected.
    fn effort(&mut self, index: usize, result: &Value) {
        let (Some(option), Some(model)) =
            (option(result, "thought_level"), self.offered.get_mut(index))
        else {
            return;
        };
        // An empty value stands for the provider's own choice.
        let level = |value: &str| if value.is_empty() { "default" } else { value }.to_owned();
        model.info.efforts = entries(&option["options"])
            .filter_map(|(_, entry)| entry.get("value").and_then(Value::as_str))
            .map(level)
            .collect();
        model.info.default_effort = option.get("currentValue").and_then(Value::as_str).map(level);
    }

    fn select(&mut self, index: usize, reaction: &mut Reaction) {
        match self.offered.get(index).filter(|_| index < MAX_MODELS) {
            Some(model) => reaction.writes.push(self.peer.request(
                "session/set_config_option",
                json!({"sessionId": self.session, "configId": self.option, "value": model.value}),
                Step::Select(index),
            )),
            None => {
                let models = std::mem::take(&mut self.offered);
                reaction.answer = Some(Ok(models.into_iter().map(|model| model.info).collect()));
            }
        }
    }
}

fn option<'a>(result: &'a Value, category: &str) -> Option<&'a Value> {
    result["configOptions"]
        .as_array()?
        .iter()
        .find(|option| str_field(option, "category") == category)
}

/// The entries of a `select` option with the name of the group each is in.
fn entries(options: &Value) -> impl Iterator<Item = (Option<&str>, &Value)> {
    options.as_array().into_iter().flatten().flat_map(|entry| {
        match entry.get("options").and_then(Value::as_array) {
            Some(group) => {
                let name = Some(str_field(entry, "name")).filter(|name| !name.is_empty());
                group.iter().map(|entry| (name, entry)).collect::<Vec<_>>()
            }
            None => vec![(None, entry)],
        }
    })
}

struct Run {
    listing: Listing,
    stdout: LineBuffer,
    stderr: Tail,
    timer: Option<u64>,
    answered: bool,
}

/// The listings running. The request's token is the process id.
#[derive(Default)]
pub(crate) struct Listings {
    running: HashMap<u64, Run>,
}

impl Listings {
    pub(crate) fn start(
        &mut self,
        options: &process::SpawnOptions,
        listing: Listing,
        initialize: &str,
    ) -> Result<u64, String> {
        let process = process::spawn(options)?;
        if let Err(error) = write(process, initialize) {
            let _ = process::kill(process);
            return Err(error);
        }
        let run = Run {
            listing,
            stdout: LineBuffer::default(),
            stderr: Tail::new(STDERR_TAIL_BYTES),
            timer: timers::start(TIMEOUT_MS).ok(),
            answered: false,
        };
        self.running.insert(process, run);
        Ok(process)
    }

    /// Hand over a process event. Returns it back when it is not a listing's.
    pub(crate) fn on_process(&mut self, event: ProcessEvent) -> Option<ProcessEvent> {
        let process = event.process();
        let Some(run) = self.running.get_mut(&process) else { return Some(event) };
        match event {
            ProcessEvent::Stdout { data, .. } => {
                for line in run.stdout.push(&data) {
                    if run.answered {
                        break;
                    }
                    let reaction = run.listing.on_line(&line);
                    let mut answer = reaction.answer;
                    for line in reaction.writes {
                        if let Err(error) = write(process, &line) {
                            answer = Some(Err(error));
                            break;
                        }
                    }
                    if let Some(answer) = answer {
                        run.answered = true;
                        complete(process, &answer);
                        // The timer still ends a process that does not leave.
                        if process::close_stdin(process).is_err() {
                            let _ = process::kill(process);
                        }
                    }
                }
            }
            ProcessEvent::Stderr { data, .. } => run.stderr.push(&data),
            ProcessEvent::Exit { code, .. } => {
                let run = self.running.remove(&process)?;
                if let Some(timer) = run.timer {
                    timers::cancel(timer);
                }
                if !run.answered {
                    let reason = exit_reason(run.listing.agent, code, run.stderr.last_line());
                    complete(process, &Err(reason));
                }
            }
        }
        None
    }

    /// Hand over a fired timer. Returns whether it was a listing's.
    pub(crate) fn on_timer(&mut self, timer: u64) -> bool {
        let Some(process) =
            self.running.iter().find(|(_, run)| run.timer == Some(timer)).map(|(id, _)| *id)
        else {
            return false;
        };
        let Some(run) = self.running.remove(&process) else { return true };
        let _ = process::kill(process);
        if !run.answered {
            let seconds = TIMEOUT_MS / 1000;
            complete(process, &Err(format!("the agent did not answer within {seconds} s")));
        }
        true
    }
}

fn write(process: u64, line: &str) -> Result<(), String> {
    process::write_stdin(process, format!("{line}\n").as_bytes())
}

fn complete(token: u64, answer: &Result<Vec<ModelInfo>, String>) {
    let outcome = answer.clone().map(Outcome::Models);
    if let Err(error) = completions::complete(token, outcome.as_ref().map_err(String::as_str)) {
        log::warn(format!("could not answer the model listing {token}: {error}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(id: u64, result: Value) -> String {
        json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
    }

    fn options(models: &[(&str, &str)], current: &str, efforts: &[&str]) -> Value {
        let models: Vec<Value> =
            models.iter().map(|(value, name)| json!({"value": value, "name": name})).collect();
        let efforts: Vec<Value> =
            efforts.iter().map(|value| json!({"value": value, "name": value})).collect();
        json!([
            {"id": "model", "category": "model", "type": "select", "currentValue": current,
             "options": [{"group": "g", "name": "Group", "options": models}]},
            {"id": "effort", "category": "thought_level", "type": "select", "currentValue": "",
             "options": efforts},
        ])
    }

    #[test]
    fn every_model_is_selected_for_its_efforts_and_late_ones_are_kept() {
        let (mut listing, initialize) = Listing::new("dsh", "/w".into(), str::to_uppercase);
        assert!(initialize.contains("\"initialize\""));
        let new = listing.on_line(&reply(1, json!({"protocolVersion": 1})));
        assert!(new.writes[0].contains("session/new"));

        let first = options(&[("a", "Alpha")], "a", &["", "high"]);
        let select = listing.on_line(&reply(2, json!({"sessionId": "s", "configOptions": first})));
        assert!(select.writes[0].contains("\"value\":\"a\""));

        let late = options(&[("a", "Alpha"), ("b", "Beta")], "a", &["", "high"]);
        let select = listing.on_line(&reply(3, json!({"configOptions": late})));
        assert!(select.writes[0].contains("\"value\":\"b\""));

        let done = listing.on_line(&reply(4, json!({"configOptions": options(&[], "b", &[])})));
        let models = done.answer.unwrap().unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!((models[0].id.as_str(), models[0].name.as_str()), ("A", "Alpha (Group)"));
        assert_eq!(models[0].efforts, ["default", "high"]);
        assert_eq!(models[0].default_effort.as_deref(), Some("default"));
        assert!(models[0].is_default && !models[1].is_default);
    }

    #[test]
    fn a_refused_session_is_the_error_of_the_listing() {
        let (mut listing, _) = Listing::new("dsh", "/w".into(), str::to_owned);
        let _ = listing.on_line(&reply(1, json!({})));
        let refused = json!({"id": 2, "error": {"code": -1, "message": "no"}}).to_string();
        let error = listing.on_line(&refused).answer.unwrap().unwrap_err();
        assert_eq!(error, "dsh refused to start a session: no");
    }
}
