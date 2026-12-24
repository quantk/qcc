//! What Claude Code waits on in the background, followed for the thread's `waits`.
//!
//! A turn of Claude Code can end with work still pending: a command it left running,
//! a monitor, a sub-agent in the background, a wakeup or a scheduled prompt. When one
//! of them fires the agent starts a turn on its own. What 2.1.332 says, as recorded
//! (`fixtures/waits-*.ndjson`):
//!
//! * Background tasks — `Bash` with `run_in_background`, `Monitor`, `Agent` with
//!   `run_in_background` — come and go in `system` messages of subtype
//!   `background_tasks_changed`, each with the whole list
//!   `tasks: [{task_id, task_type, description, …}]`; `task_type` is `local_bash` for a
//!   command or a monitor and `local_agent` for a sub-agent. A task that ends, is
//!   stopped (`TaskStop`) or fails leaves the list.
//! * Which tool started a task only `task_started` says: `{task_id, tool_use_id}`.
//!   A monitor's tool result says how long it watches:
//!   `{taskId, timeoutMs, persistent}`; a persistent one watches for the session.
//! * `ScheduleWakeup {delaySeconds, prompt, reason}` answers with
//!   `{scheduledFor}`, in milliseconds since the epoch; a call with `stop` cancels it.
//!   There is one wakeup at a time. When it fires, a `command_lifecycle` message
//!   `{state: "started", wakeup_source: "loop_wakeup", scheduled_for}` opens the turn.
//! * `CronCreate {cron, prompt, recurring}` answers with
//!   `{id, humanSchedule, recurring, nextFireAt}`, `CronDelete {id}` with `{id}`, and
//!   `CronList` with the whole list, `{jobs: [{id, prompt, humanSchedule, recurring,
//!   nextFireAt}]}`. A job that fires opens a turn with a `command_lifecycle` of
//!   `wakeup_source: "schedule_wakeup"`, which does not say which job it was: the
//!   bridge takes the one due first. When a recurring job fires next it does not say.
//!
//! All of it belongs to the process: when the session ends, so do its waits.

use std::collections::HashMap;

use qcc_plugin_sdk::json::str_field;
use qcc_plugin_sdk::types::{AgentWait, WaitKind};
use serde_json::Value;

const WAKEUP_TOOL: &str = "ScheduleWakeup";
const WAKEUP_ID: &str = "wakeup";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Task {
    id: String,
    task_type: String,
    description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Monitor {
    /// How long it watches, once its tool result said; `None` until then or for a
    /// persistent one.
    timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Job {
    id: String,
    prompt: String,
    /// `Every minute`, for a recurring job.
    every: Option<String>,
    next_at: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct Waits {
    /// The background tasks, as the agent last listed them.
    tasks: Vec<Task>,
    monitors: HashMap<String, Monitor>,
    /// When the wakeup fires, and why the agent set it.
    wakeup: Option<(u64, String)>,
    jobs: Vec<Job>,
}

/// A number Claude Code may write with a fraction (`nextFireAt`).
fn millis(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_f64().filter(|ms| *ms >= 0.0).map(|ms| ms as u64))
}

impl Job {
    fn of(job: &Value) -> Option<Self> {
        let id = str_field(job, "id");
        if id.is_empty() {
            return None;
        }
        let recurring = job["recurring"].as_bool().unwrap_or(false);
        Some(Self {
            id: id.to_owned(),
            prompt: str_field(job, "prompt").to_owned(),
            every: recurring
                .then(|| str_field(job, "humanSchedule").to_owned())
                .filter(|every| !every.is_empty())
                .or_else(|| recurring.then(|| str_field(job, "cron").to_owned())),
            next_at: millis(&job["nextFireAt"]),
        })
    }
}

impl Waits {
    /// Returns whether the waits changed, as do the other `on_*`.
    pub fn on_system(&mut self, message: &Value, tools: &HashMap<String, (String, Value)>) -> bool {
        match str_field(message, "subtype") {
            "background_tasks_changed" => {
                let tasks: Vec<Task> = message["tasks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|task| {
                        let id = str_field(task, "task_id");
                        (!id.is_empty()).then(|| Task {
                            id: id.to_owned(),
                            task_type: str_field(task, "task_type").to_owned(),
                            description: str_field(task, "description").to_owned(),
                        })
                    })
                    .collect();
                if tasks == self.tasks {
                    return false;
                }
                self.monitors.retain(|id, _| tasks.iter().any(|task| &task.id == id));
                self.tasks = tasks;
                true
            }
            // Only here does a task say which tool call started it.
            "task_started" => {
                let id = str_field(message, "task_id");
                let tool = tools.get(str_field(message, "tool_use_id"));
                if id.is_empty() || !tool.is_some_and(|(name, _)| name == "Monitor") {
                    return false;
                }
                self.monitors.insert(id.to_owned(), Monitor { timeout_ms: None });
                self.tasks.iter().any(|task| task.id == id)
            }
            _ => false,
        }
    }

    /// The result of one of the main agent's tool calls that went through.
    pub fn on_tool(&mut self, name: &str, input: &Value, details: &Value) -> bool {
        match name {
            "Monitor" => {
                let id = str_field(details, "taskId");
                let persistent = details["persistent"].as_bool().unwrap_or(false);
                let timeout_ms = details["timeoutMs"].as_u64().filter(|_| !persistent);
                let Some(monitor) = self.monitors.get_mut(id) else {
                    if id.is_empty() {
                        return false;
                    }
                    self.monitors.insert(id.to_owned(), Monitor { timeout_ms });
                    return true;
                };
                let changed = monitor.timeout_ms != timeout_ms;
                monitor.timeout_ms = timeout_ms;
                changed
            }
            WAKEUP_TOOL => {
                let before = self.wakeup.take();
                if input["stop"].as_bool() != Some(true)
                    && let Some(at) = millis(&details["scheduledFor"])
                {
                    let why = match str_field(input, "reason") {
                        "" => str_field(input, "prompt"),
                        reason => reason,
                    };
                    self.wakeup = Some((at, why.to_owned()));
                }
                before != self.wakeup
            }
            "CronCreate" => {
                let Some(mut job) = Job::of(details) else { return false };
                // The answer does not repeat the prompt.
                if job.prompt.is_empty() {
                    str_field(input, "prompt").clone_into(&mut job.prompt);
                }
                self.jobs.retain(|known| known.id != job.id);
                self.jobs.push(job);
                true
            }
            "CronDelete" => {
                let id = match str_field(details, "id") {
                    "" => str_field(input, "id"),
                    id => id,
                };
                let before = self.jobs.len();
                self.jobs.retain(|job| job.id != id);
                self.jobs.len() != before
            }
            "CronList" => {
                let Some(jobs) = details["jobs"].as_array() else { return false };
                let jobs: Vec<Job> = jobs.iter().filter_map(Job::of).collect();
                let changed = jobs != self.jobs;
                self.jobs = jobs;
                changed
            }
            _ => false,
        }
    }

    /// A `command_lifecycle` message: a wakeup or a scheduled job fired.
    pub fn on_lifecycle(&mut self, message: &Value) -> bool {
        if str_field(message, "state") != "started" {
            return false;
        }
        match str_field(message, "wakeup_source") {
            "loop_wakeup" => self.wakeup.take().is_some(),
            "schedule_wakeup" => {
                // It does not say which job: the one due first.
                let Some(due) = self
                    .jobs
                    .iter()
                    .enumerate()
                    .filter_map(|(at, job)| Some((job.next_at?, at)))
                    .min()
                    .map(|(_, at)| at)
                else {
                    return false;
                };
                if self.jobs[due].every.is_some() {
                    // It fires again, when it does not say.
                    self.jobs[due].next_at = None;
                } else {
                    self.jobs.remove(due);
                }
                true
            }
            _ => false,
        }
    }

    pub fn report(&self) -> Vec<AgentWait> {
        let tasks = self.tasks.iter().map(|task| {
            let monitor = self.monitors.get(&task.id);
            let kind = match task.task_type.as_str() {
                _ if monitor.is_some() => WaitKind::Monitor,
                "local_bash" => WaitKind::Command,
                kind if kind.ends_with("agent") => WaitKind::Agent,
                _ => WaitKind::Other,
            };
            AgentWait {
                id: task.id.clone(),
                kind,
                label: task.description.clone(),
                at: None,
                after_ms: monitor.and_then(|monitor| monitor.timeout_ms),
                every: None,
                can_stop: true,
                passive: false,
            }
        });
        let wakeup = self.wakeup.iter().map(|(at, why)| AgentWait {
            id: WAKEUP_ID.to_owned(),
            kind: WaitKind::Timer,
            label: why.clone(),
            at: Some(*at),
            after_ms: None,
            every: None,
            // Only the agent itself can call off a wakeup or a job.
            can_stop: false,
            passive: false,
        });
        let jobs = self.jobs.iter().map(|job| AgentWait {
            id: job.id.clone(),
            kind: WaitKind::Schedule,
            label: job.prompt.clone(),
            at: job.next_at,
            after_ms: None,
            every: job.every.clone(),
            can_stop: false,
            passive: false,
        });
        tasks.chain(wakeup).chain(jobs).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn system(subtype: &str, body: Value) -> Value {
        let mut message = json!({"type": "system", "subtype": subtype});
        message.as_object_mut().unwrap().extend(body.as_object().unwrap().clone());
        message
    }

    fn listed(tasks: Value) -> Value {
        system("background_tasks_changed", json!({"tasks": tasks}))
    }

    type Summary = (String, WaitKind, String, Option<u64>, Option<u64>);

    fn summary(waits: &Waits) -> Vec<Summary> {
        waits
            .report()
            .into_iter()
            .map(|wait| (wait.id, wait.kind, wait.label, wait.at, wait.after_ms))
            .collect()
    }

    #[test]
    fn background_tasks_are_the_list_the_agent_says_and_monitors_are_told_by_their_tool() {
        let mut waits = Waits::default();
        let mut tools = HashMap::new();
        tools.insert("toolu_m".to_owned(), ("Monitor".to_owned(), json!({})));
        let both = json!([
            {"task_id": "b1", "task_type": "local_bash", "description": "Run the tests"},
            {"task_id": "m1", "task_type": "local_bash", "description": "ready.txt appears"},
            {"task_id": "a1", "task_type": "local_agent", "description": "Review it"},
        ]);
        assert!(waits.on_system(&listed(both.clone()), &tools));
        assert!(!waits.on_system(&listed(both), &tools), "the same list changes nothing");
        let started = json!({"task_id": "m1", "tool_use_id": "toolu_m"});
        assert!(waits.on_system(&system("task_started", started), &tools));
        let result = json!({"taskId": "m1", "timeoutMs": 300000, "persistent": false});
        assert!(waits.on_tool("Monitor", &json!({}), &result));
        assert_eq!(
            summary(&waits),
            [
                ("b1".into(), WaitKind::Command, "Run the tests".into(), None, None),
                ("m1".into(), WaitKind::Monitor, "ready.txt appears".into(), None, Some(300000)),
                ("a1".into(), WaitKind::Agent, "Review it".into(), None, None),
            ]
        );
        // A command that is not a monitor says nothing of the list.
        let other = json!({"task_id": "b1", "tool_use_id": "toolu_b"});
        assert!(!waits.on_system(&system("task_started", other), &tools));

        assert!(waits.on_system(&listed(json!([])), &tools));
        assert!(waits.report().is_empty());
        assert!(waits.monitors.is_empty(), "a monitor that ended is forgotten");
    }

    #[test]
    fn a_persistent_monitor_has_no_end() {
        let mut waits = Waits::default();
        let tasks = json!([{"task_id": "m1", "task_type": "local_bash", "description": "logs"}]);
        waits.on_system(&listed(tasks), &HashMap::new());
        let result = json!({"taskId": "m1", "timeoutMs": 300000, "persistent": true});
        assert!(waits.on_tool("Monitor", &json!({}), &result));
        assert_eq!(summary(&waits), [("m1".into(), WaitKind::Monitor, "logs".into(), None, None)]);
    }

    #[test]
    fn one_wakeup_at_a_time_until_it_fires_or_is_called_off() {
        let mut waits = Waits::default();
        let input = json!({"delaySeconds": 60, "prompt": "check CI", "reason": "watching CI"});
        assert!(waits.on_tool(WAKEUP_TOOL, &input, &json!({"scheduledFor": 1000})));
        assert!(waits.on_tool(WAKEUP_TOOL, &input, &json!({"scheduledFor": 2000})));
        assert_eq!(
            summary(&waits),
            [("wakeup".into(), WaitKind::Timer, "watching CI".into(), Some(2000), None)]
        );
        let fired = json!({"state": "started", "wakeup_source": "loop_wakeup"});
        assert!(waits.on_lifecycle(&fired));
        assert!(waits.report().is_empty());

        waits.on_tool(WAKEUP_TOOL, &input, &json!({"scheduledFor": 3000}));
        assert!(waits.on_tool(WAKEUP_TOOL, &json!({"stop": true}), &json!({})));
        assert!(waits.report().is_empty());
    }

    #[test]
    fn scheduled_jobs_follow_create_delete_list_and_firing() {
        let mut waits = Waits::default();
        let every = json!({"id": "c1", "humanSchedule": "Every minute", "recurring": true,
                           "nextFireAt": 1500.7});
        assert!(waits.on_tool("CronCreate", &json!({"prompt": "say tick"}), &every));
        let once = json!({"id": "c2", "humanSchedule": "Once", "recurring": false,
                          "nextFireAt": 1000});
        assert!(waits.on_tool("CronCreate", &json!({"prompt": "say once"}), &once));
        let report = waits.report();
        assert_eq!(report[0].label, "say tick");
        assert_eq!((report[0].at, report[0].every.as_deref()), (Some(1500), Some("Every minute")));
        assert_eq!((report[1].at, report[1].every.as_deref()), (Some(1000), None));

        // The one due first fired: a one-off job is done.
        let fired = json!({"state": "started", "wakeup_source": "schedule_wakeup"});
        assert!(waits.on_lifecycle(&fired));
        assert_eq!(waits.report().len(), 1);
        // A recurring one stays, its next run unknown.
        assert!(waits.on_lifecycle(&fired));
        assert_eq!(waits.report()[0].at, None);
        assert!(!waits.on_lifecycle(&json!({"state": "completed"})));

        let jobs = json!({"jobs": [{"id": "c1", "prompt": "say tick", "recurring": true,
                                    "humanSchedule": "Every minute", "nextFireAt": 9000}]});
        assert!(waits.on_tool("CronList", &json!({}), &jobs));
        assert_eq!(waits.report()[0].at, Some(9000));
        assert!(waits.on_tool("CronDelete", &json!({"id": "c1"}), &json!({"id": "c1"})));
        assert!(waits.report().is_empty());
    }
}
