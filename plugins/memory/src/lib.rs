//! Memory shared by every agent qcc runs: entries agents save with `qcc memory`,
//! an index of them at the start of each session, and the agents' own memory
//! turned off while this plugin keeps it in its place.
//!
//! Everything lives in the plugin's `kv`, written only by this plugin, so the
//! journal in it is the one truth; see `store.rs` for the layout.

mod import;
mod memory;
mod model;
mod search;
mod secrets;
mod store;
mod view;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use qcc_plugin_sdk::prelude::*;

use crate::import::{Candidate, Skipped, Target};
use crate::memory::{Answer, Caller, DEFAULT_BUDGET, Edit, Filter, Memory, NewEntry, Relation};
use crate::model::{Confidence, Kind, Scope, Status};
use crate::store::{Backend, Store};
use crate::view::{Context, ImportState, Request, Screen, VIEW};

const SKILL_NAME: &str = "qcc-memory";
const SKILL_BODY: &str = include_str!("../SKILL.md");

const NATIVE_MEMORY: &str = "native-memory";
const BUDGET: &str = "budget";
const CONSOLIDATORS: &str = "consolidators";
/// The light models a consolidator runs on, first available first: Claude Haiku,
/// then Codex's light GPT at high effort.
const DEFAULT_CONSOLIDATORS: &str = r#"[{"model":"haiku","provider":"claude-code"},{"effort":"high","model":"gpt-6-luna","provider":"codex"}]"#;
/// The threads whose agent is known, for the source of what they save; kept
/// across restarts in `kv`, the latest ones.
const THREADS_KEY: &str = "threads";
const THREADS_KEPT: usize = 2000;
/// What a search shows at most, in tokens: enough to choose, not to flood.
const SEARCH_BUDGET: usize = 1500;
const LOG_LIMIT: usize = 30;

/// The plugin's `kv`.
struct Kv;

impl Backend for Kv {
    fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, String> {
        kv::get(key)
    }

    fn put(&mut self, key: &str, value: &[u8]) -> Result<(), String> {
        kv::put(key, value)
    }

    fn keys(&mut self, prefix: &str) -> Result<Vec<String>, String> {
        kv::keys(prefix)
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Settings {
    /// The agents keep their own memory too.
    keep_native: bool,
    budget: usize,
    /// `provider / model / effort`, in order. Kept for the consolidator, which does
    /// not run yet.
    consolidators: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keep_native: false,
            budget: DEFAULT_BUDGET,
            consolidators: consolidators(DEFAULT_CONSOLIDATORS),
        }
    }
}

/// The consolidators setting as lines: `codex / gpt-6-luna / high`.
fn consolidators(value: &str) -> Vec<String> {
    let rows: Vec<BTreeMap<String, String>> = serde_json::from_str(value).unwrap_or_default();
    rows.iter()
        .filter_map(|row| {
            let provider = row.get("provider")?;
            let model = row.get("model").map_or("its default model", String::as_str);
            let effort = row.get("effort").map_or("default effort", String::as_str);
            Some(format!("{provider} / {model} / {effort}"))
        })
        .collect()
}

impl Settings {
    fn parse(values: &[(String, String)]) -> Self {
        let mut settings = Self::default();
        for (id, value) in values {
            match id.as_str() {
                NATIVE_MEMORY => settings.keep_native = value.trim() == "keep",
                BUDGET => {
                    if let Ok(budget) = value.trim().parse::<usize>() {
                        settings.budget = budget.clamp(200, 20_000);
                    }
                }
                CONSOLIDATORS => settings.consolidators = consolidators(value),
                _ => {}
            }
        }
        settings
    }
}

/// Who waits for an agent's memory to be read.
enum Pending {
    /// `qcc memory import`, answered through `completions`.
    Command { token: u64, dry_run: bool },
    /// The import tab of the screen.
    Screen,
}

#[derive(Default)]
struct MemoryPlugin {
    settings: Settings,
    /// Loaded on first use: the plugin starts with the daemon, and most sessions
    /// start long after.
    memory: Option<Memory<Kv>>,
    screen: Screen,
    /// Reads of agents' memory asked for, by the id `agent_memory::read` gave.
    pending: HashMap<u64, Pending>,
    next_token: u64,
    /// Each thread's provider, from its sessions' openings; loaded on first use.
    threads: Option<VecDeque<(String, String)>>,
}

impl MemoryPlugin {
    fn memory(&mut self) -> Result<&mut Memory<Kv>, String> {
        if self.memory.is_none() {
            self.memory = Some(Memory::new(Store::load(Kv)?));
        }
        Ok(self.memory.as_mut().expect("loaded above"))
    }

    fn threads(&mut self) -> &mut VecDeque<(String, String)> {
        self.threads.get_or_insert_with(|| {
            kv::get(THREADS_KEY)
                .ok()
                .flatten()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        })
    }

    fn provider_of(&mut self, thread: &str) -> Option<String> {
        self.threads().iter().rev().find(|(id, _)| id == thread).map(|(_, p)| p.clone())
    }

    fn remember_thread(&mut self, thread: String, provider: String) {
        let threads = self.threads();
        if threads.back().is_some_and(|(id, known)| *id == thread && *known == provider) {
            return;
        }
        threads.retain(|(id, _)| *id != thread);
        threads.push_back((thread, provider));
        while threads.len() > THREADS_KEPT {
            threads.pop_front();
        }
        if let Ok(bytes) = serde_json::to_vec(threads)
            && let Err(error) = kv::put(THREADS_KEY, &bytes)
        {
            log::warn(format!("cannot keep the threads' agents: {error}"));
        }
    }

    /// Ask a provider for its agent's memory, for `pending`.
    fn read_native(&mut self, provider: &str, pending: Pending) -> Result<(), String> {
        let request = agent_memory::read(provider)?;
        self.pending.insert(request, pending);
        Ok(())
    }

    fn context(&self) -> Context {
        let importers = agent_memory::providers()
            .map(|providers| providers.into_iter().map(|p| (p.id, p.name)).collect())
            .unwrap_or_default();
        Context {
            importers,
            keep_native: self.settings.keep_native,
            budget: self.settings.budget,
            consolidators: self.settings.consolidators.clone(),
        }
    }

    fn import_command(&mut self, call: &CommandCall) -> Result<Reply<CommandResult>, String> {
        let provider = required(call, "provider")?.to_owned();
        let dry_run = flag(call, "dry-run")?;
        self.next_token += 1;
        let token = self.next_token;
        self.read_native(&provider, Pending::Command { token, dry_run })?;
        Ok(Reply::Later(token))
    }

    /// Apply the import the screen previewed, planned again against the memory as
    /// it is now.
    fn apply_screen_import(&mut self) {
        let ImportState::Ready { candidates, skipped, plan } =
            std::mem::take(&mut self.screen.import)
        else {
            self.screen.notice = Some((true, "preview an import first".into()));
            return;
        };
        let caller = Caller { now: now(), ..Caller::default() };
        let outcome = self.memory().and_then(|memory| {
            let plan = memory.plan_import(&plan.provider, candidates, skipped);
            memory.import(&caller, &plan)
        });
        self.screen.import = match outcome {
            Ok(answer) => ImportState::Done { message: answer.message },
            Err(message) => ImportState::Failed { message },
        };
    }

    fn render_screen(&mut self) -> Result<String, String> {
        let context = self.context();
        self.memory()?;
        let memory = self.memory.as_ref().expect("loaded above");
        Ok(view::render(&self.screen, memory, &context).to_json())
    }

    fn run_command(&mut self, call: &CommandCall) -> Result<Answer, String> {
        let mut caller = caller(call)?;
        caller.provider = call.caller.as_deref().and_then(|thread| self.provider_of(thread));
        let filter = filter(call)?;
        let budget = self.settings.budget;
        let memory = self.memory()?;
        match call.command.as_str() {
            "save" => memory.save(&caller, new_entry(call)?),
            "search" => {
                let query = arg(call, "query").ok_or("say what to look for")?;
                memory.search(&caller, query, &filter, SEARCH_BUDGET)
            }
            "show" => memory.show(&caller, required(call, "id")?, flag(call, "history")?),
            "list" => Ok(memory.list(&caller, &filter)),
            "confirm" => memory.confirm(&caller, required(call, "id")?),
            "update" => memory.update(&caller, required(call, "id")?, edit(call)?),
            "retract" => {
                let reason = arg(call, "reason")
                    .ok_or("say why it is wrong with --reason: whoever reads the log asks")?;
                memory.retract(&caller, required(call, "id")?, reason)
            }
            "restore" => memory.restore(&caller, required(call, "id")?),
            "undo" => memory.undo(&caller, event_number(required(call, "event")?)?),
            "index" => {
                let text = memory.index(caller.project.as_deref(), budget);
                Ok(Answer { message: text.clone(), data: serde_json::json!({ "text": text }) })
            }
            "log" => {
                let since = arg(call, "since")
                    .map(since)
                    .transpose()?
                    .map(|days| caller.now.saturating_sub(days * model::DAY_MS));
                let limit = match arg(call, "limit") {
                    Some(limit) => limit.parse().map_err(|_| "--limit takes a number")?,
                    None => LOG_LIMIT,
                };
                Ok(memory.log(since, limit, arg(call, "id")))
            }
            "export" => Ok(memory.export(&caller, &filter)),
            other => Err(format!("unknown command {other:?}")),
        }
    }
}

/// The items a provider read, each with where it goes: the user's when it names
/// no folder, the project of its folder, or nowhere for a temporary folder or one
/// that is gone (unless the item still holds for the user without it).
fn candidates(report: NativeMemoryReport) -> (Vec<Candidate>, Vec<Skipped>) {
    let mut keys: BTreeMap<String, Result<String, String>> = BTreeMap::new();
    let mut key_of = |dir: &str| {
        keys.entry(dir.to_owned())
            .or_insert_with(|| project_keys::of_dir(dir).map(|key| key.key))
            .clone()
    };
    let candidates = report
        .items
        .into_iter()
        .map(|item| {
            let kind = match item.kind {
                MemoryKind::Preference => Kind::Preference,
                MemoryKind::Fact => Kind::Fact,
                MemoryKind::Lesson => Kind::Lesson,
                MemoryKind::Reference => Kind::Reference,
            };
            let target = match item.dir.as_deref() {
                None => Ok(Target::User),
                Some(dir) if import::is_temporary(dir) => {
                    Err("about a temporary folder: a live check, not a project".to_owned())
                }
                Some(dir) => match key_of(dir) {
                    Ok(key) => Ok(Target::Project(key)),
                    Err(_) if item.user_without_dir => Ok(Target::User),
                    Err(_) => Err(format!("the folder {dir} is gone")),
                },
            };
            Candidate {
                origin: item.origin,
                kind,
                title: item.title,
                body: item.body,
                why: item.why,
                tags: item.tags,
                created_at: item.created_at,
                session: item.session,
                target,
            }
        })
        .collect();
    let skipped = report
        .skipped
        .into_iter()
        .map(|skip| Skipped { origin: skip.origin, title: None, reason: skip.reason })
        .collect();
    (candidates, skipped)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

fn arg<'a>(call: &'a CommandCall, name: &str) -> Option<&'a str> {
    call.args
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
}

fn required<'a>(call: &'a CommandCall, name: &str) -> Result<&'a str, String> {
    arg(call, name).ok_or_else(|| format!("name the {name}"))
}

fn flag(call: &CommandCall, name: &str) -> Result<bool, String> {
    match arg(call, name) {
        None => Ok(false),
        Some("true" | "yes" | "1") => Ok(true),
        Some("false" | "no" | "0") => Ok(false),
        Some(other) => Err(format!("--{name} takes true or false, not {other:?}")),
    }
}

fn list(call: &CommandCall, name: &str) -> Option<Vec<String>> {
    call.args.iter().find(|(key, _)| key == name).map(|(_, value)| {
        value.split(',').map(str::trim).filter(|item| !item.is_empty()).map(str::to_owned).collect()
    })
}

fn parsed<T>(
    call: &CommandCall,
    name: &str,
    parse: fn(&str) -> Result<T, String>,
) -> Result<Option<T>, String> {
    arg(call, name)
        .map(|value| parse(value).map_err(|error| format!("--{name}: {error}")))
        .transpose()
}

fn since(days: &str) -> Result<u64, String> {
    days.trim_end_matches('d')
        .parse()
        .map_err(|_| format!("--since takes days, like 7d, not {days:?}"))
}

fn event_number(text: &str) -> Result<u64, String> {
    text.trim_start_matches("ev_")
        .parse()
        .map_err(|_| format!("{text:?} is not an event: `qcc memory log` shows them as ev_<n>"))
}

/// Who runs the command and which project they look at: the one `--project`
/// names, else the calling agent's thread's, else the directory's they run in.
fn caller(call: &CommandCall) -> Result<Caller, String> {
    let project = match arg(call, "project") {
        Some(named) => Some(named_project(named, call.cwd.as_deref())?),
        None => {
            let key = match (&call.caller, &call.cwd) {
                (Some(thread), _) => project_keys::of_thread(thread),
                (None, Some(cwd)) => project_keys::of_dir(cwd),
                (None, None) => Err("no directory".into()),
            };
            key.inspect_err(|error| log::debug(format!("no project for a command: {error}")))
                .ok()
                .map(|key| key.key)
        }
    };
    Ok(Caller {
        thread: call.caller.clone(),
        cwd: call.cwd.clone(),
        project,
        provider: None,
        now: now(),
    })
}

/// A project named by a directory, relative to `cwd`, or by its key as the index
/// shows it (`github.com/owner/repo`, `path:/…`).
fn named_project(named: &str, cwd: Option<&str>) -> Result<String, String> {
    if let Some(path) = named.strip_prefix("path:") {
        return Ok(format!("path:{path}"));
    }
    let dir = match cwd {
        Some(cwd) if !named.starts_with('/') => format!("{}/{named}", cwd.trim_end_matches('/')),
        _ => named.to_owned(),
    };
    match project_keys::of_dir(&dir) {
        Ok(key) => Ok(key.key),
        Err(_) if !named.starts_with(['/', '.', '~']) && named.contains('/') => {
            Ok(named.to_lowercase())
        }
        Err(error) => Err(format!("--project {named}: {error}")),
    }
}

fn filter(call: &CommandCall) -> Result<Filter, String> {
    Ok(Filter {
        scope: parsed(call, "scope", Scope::parse)?,
        kind: parsed(call, "kind", Kind::parse)?,
        status: parsed(call, "status", Status::parse)?,
        all: flag(call, "all")?,
    })
}

fn new_entry(call: &CommandCall) -> Result<NewEntry, String> {
    let supersedes = arg(call, "supersedes");
    let contradicts = arg(call, "contradicts");
    let new = flag(call, "new")?;
    let relation = match (supersedes, contradicts, new) {
        (None, None, false) => Relation::Unsaid,
        (None, None, true) => Relation::New,
        (Some(id), None, false) => Relation::Supersedes(id.to_owned()),
        (None, Some(id), false) => Relation::Contradicts(id.to_owned()),
        _ => return Err("say one of --supersedes, --contradicts and --new, not several".into()),
    };
    Ok(NewEntry {
        scope: parsed(call, "scope", Scope::parse)?.unwrap_or(Scope::Project),
        kind: parsed(call, "kind", Kind::parse)?.ok_or_else(|| {
            format!("say what it is with --kind: {}", Kind::NAMES[..4].join(", "))
        })?,
        title: required(call, "title")?.to_owned(),
        body: arg(call, "body").unwrap_or_default().to_owned(),
        why: arg(call, "why").map(str::to_owned),
        tags: list(call, "tags").unwrap_or_default(),
        refs: list(call, "refs").unwrap_or_default(),
        confidence: parsed(call, "confidence", Confidence::parse)?.unwrap_or(Confidence::Medium),
        relation,
    })
}

fn edit(call: &CommandCall) -> Result<Edit, String> {
    Ok(Edit {
        kind: parsed(call, "kind", Kind::parse)?,
        title: arg(call, "title").map(str::to_owned),
        body: call.args.iter().find(|(key, _)| key == "body").map(|(_, body)| body.clone()),
        why: call.args.iter().find(|(key, _)| key == "why").map(|(_, why)| why.clone()),
        tags: list(call, "tags"),
        refs: list(call, "refs"),
        confidence: parsed(call, "confidence", Confidence::parse)?,
    })
}

fn param(name: &str, label: &str, placeholder: &str) -> CommandParam {
    CommandParam {
        name: name.into(),
        label: label.into(),
        required: false,
        placeholder: Some(placeholder.into()),
        positional: false,
    }
}

fn positional(name: &str, label: &str, placeholder: &str) -> CommandParam {
    CommandParam { required: true, positional: true, ..param(name, label, placeholder) }
}

fn command(id: &str, title: &str, description: &str, params: Vec<CommandParam>) -> CommandInfo {
    CommandInfo {
        id: id.into(),
        title: title.into(),
        description: description.into(),
        thread: false,
        params,
    }
}

fn project_param() -> CommandParam {
    param("project", "Project", "a directory or a key; default: where it runs")
}

fn filter_params() -> Vec<CommandParam> {
    vec![
        param("kind", "Kind", "preference, fact, lesson, reference"),
        param("scope", "Scope", "user or project"),
        param("status", "Status", "active, superseded, retracted, …"),
        param("all", "Inactive too", "true to include retracted and superseded"),
        project_param(),
    ]
}

fn entry_params() -> Vec<CommandParam> {
    vec![
        param("kind", "Kind", "preference, fact, lesson, reference"),
        param("title", "Title", "one line the index shows"),
        param("body", "Body", "the details, in a few sentences"),
        param("why", "Why", "why it is so, or how it is known"),
        param("tags", "Tags", "comma-separated"),
        param("refs", "Refers to", "files and symbols, comma-separated"),
        param("confidence", "Confidence", "low, medium (default), high"),
    ]
}

impl Commands for MemoryPlugin {
    fn commands(&self) -> Vec<CommandInfo> {
        let id = || positional("id", "Entry", "mem_…");
        let mut save = entry_params();
        save[0].required = true;
        save[1].required = true;
        save.extend([
            param("scope", "Scope", "project (default) or user, for every project"),
            param("supersedes", "Replaces", "the id of an entry this one makes untrue"),
            param("contradicts", "Contradicts", "the id of an entry this one disagrees with"),
            param("new", "Something else", "true to save despite similar entries"),
            project_param(),
        ]);
        let mut search = vec![positional("query", "Query", "words to look for")];
        search.extend(filter_params());
        let mut update = vec![id()];
        update.extend(entry_params());
        update.push(project_param());
        vec![
            command(
                "save",
                "Save to memory",
                "Keep something learned for later sessions of any agent. Refused if it holds \
                 a credential, or if a similar entry exists and the call does not say how it \
                 relates.",
                save,
            ),
            command(
                "search",
                "Search memory",
                "Find entries by words, the project's and the user's.",
                search,
            ),
            command(
                "show",
                "Show an entry",
                "The whole entry, and its history on request.",
                vec![id(), param("history", "History", "true to list its events"), project_param()],
            ),
            command("list", "List memory", "Every entry this project sees.", filter_params()),
            command(
                "confirm",
                "Confirm an entry",
                "It held when checked: confirmed entries rank higher.",
                vec![id(), project_param()],
            ),
            command("update", "Update an entry", "Change what an entry says.", update),
            command(
                "retract",
                "Retract an entry",
                "It turned out wrong: it leaves the index and search, with the reason kept.",
                vec![id(), param("reason", "Reason", "why it is wrong"), project_param()],
            ),
            command(
                "restore",
                "Restore an entry",
                "Bring back a retracted or replaced entry.",
                vec![id(), project_param()],
            ),
            command(
                "index",
                "Show the index",
                "What a session in this project starts with.",
                vec![project_param()],
            ),
            command(
                "log",
                "Memory log",
                "What changed in memory, newest first.",
                vec![
                    param("since", "Since", "days, like 7d"),
                    param("limit", "Limit", "how many events; default 30"),
                    param("id", "Entry", "only this entry's events"),
                ],
            ),
            command(
                "undo",
                "Undo a change",
                "Take back one event of the log, if its entries did not change since.",
                vec![positional("event", "Event", "ev_<n> from `qcc memory log`")],
            ),
            command(
                "export",
                "Export memory",
                "Every entry this project sees, as markdown.",
                filter_params(),
            ),
            command(
                "import",
                "Import an agent's memory",
                "Bring in what an agent kept in its own memory (claude-code, codex), each item \
                 in the user's memory or its project's. What was imported or retracted before \
                 is left out. With --dry-run, only say what would happen.",
                vec![
                    positional("provider", "Agent", "claude-code or codex"),
                    param("dry-run", "Only preview", "true to change nothing"),
                ],
            ),
        ]
    }

    fn run(&mut self, call: CommandCall) -> Result<Reply<CommandResult>, String> {
        if call.command == "import" {
            return self.import_command(&call);
        }
        let answer = self.run_command(&call)?;
        Ok(Reply::Now(CommandResult {
            message: answer.message,
            thread: None,
            data: Some(answer.data.to_string()),
        }))
    }
}

impl Ui for MemoryPlugin {
    fn views(&self) -> Vec<UiViewInfo> {
        vec![UiViewInfo {
            id: VIEW.into(),
            title: "Memory".into(),
            placement: UiPlacement::App,
            scope: UiScope::AllThreads,
            web: None,
            icon: Some("book-open".into()),
        }]
    }

    fn render(&mut self, _request: UiRender) -> Result<String, String> {
        self.render_screen()
    }

    fn action(&mut self, action: UiAction) -> Result<String, String> {
        self.memory()?;
        let memory = self.memory.as_mut().expect("loaded above");
        let request =
            view::act(&mut self.screen, memory, now(), &action.action, action.value.as_deref());
        match request {
            Some(Request::ReadNativeMemory(provider)) => {
                if let Err(message) = self.read_native(&provider, Pending::Screen) {
                    self.screen.import = ImportState::Failed { message };
                }
            }
            Some(Request::ApplyImport) => self.apply_screen_import(),
            None => {}
        }
        self.render_screen()
    }
}

impl Plugin for MemoryPlugin {
    fn commands(&mut self) -> Option<&mut dyn Commands> {
        Some(self)
    }

    fn ui(&mut self) -> Option<&mut dyn Ui> {
        Some(self)
    }

    fn on_native_memory_read(&mut self, read: NativeMemoryRead) {
        let Some(pending) = self.pending.remove(&read.request) else { return };
        let outcome = read.answer.and_then(|report| {
            let (candidates, skipped) = candidates(report);
            let plan =
                self.memory()?.plan_import(&read.provider, candidates.clone(), skipped.clone());
            Ok((candidates, skipped, plan))
        });
        match pending {
            Pending::Screen => {
                self.screen.import = match outcome {
                    Ok((candidates, skipped, plan)) => {
                        ImportState::Ready { candidates, skipped, plan }
                    }
                    Err(error) => ImportState::Failed {
                        message: format!("Cannot read {}'s memory: {error}", read.provider),
                    },
                };
                if let Err(error) = views::refresh(VIEW, None) {
                    log::warn(format!("cannot redraw the memory screen: {error}"));
                }
            }
            Pending::Command { token, dry_run } => {
                let result = outcome.and_then(|(_, _, plan)| {
                    if dry_run {
                        let data = memory::plan_json(&plan, &[], &[]);
                        return Ok(Answer { message: plan.summary(false), data });
                    }
                    let caller = Caller { now: now(), ..Caller::default() };
                    let answer = self.memory()?.import(&caller, &plan)?;
                    // The screen shows what the memory holds now.
                    let _ = views::refresh(VIEW, None);
                    Ok(answer)
                });
                let answer = result.map(|answer| {
                    Outcome::CommandResult(CommandResult {
                        message: answer.message,
                        thread: None,
                        data: Some(answer.data.to_string()),
                    })
                });
                if let Err(error) =
                    completions::complete(token, answer.as_ref().map_err(String::as_str))
                {
                    log::warn(format!("cannot answer an import: {error}"));
                }
            }
        }
    }

    fn skills(&self) -> Vec<SkillInfo> {
        vec![SkillInfo {
            name: SKILL_NAME.into(),
            description: "How to use the memory qcc keeps for every agent: when to save what \
                          you learned with `qcc memory save`, what never to save, what to do \
                          when a similar entry exists, and how to confirm or retract entries. \
                          Read it before saving to memory or when an entry turns out wrong."
                .into(),
            body: SKILL_BODY.into(),
            on_request: false,
        }]
    }

    fn settings(&self) -> Vec<SettingField> {
        vec![
            SettingField {
                id: NATIVE_MEMORY.into(),
                label: "Agents' own memory".into(),
                description: Some(
                    "Off: agents that can turn their own memory off (Claude Code, Codex) use \
                     only this one, so what they learn is shared. Keep: they keep theirs too."
                        .into(),
                ),
                kind: SettingKind::Choice(vec!["off".into(), "keep".into()]),
                default: Some("off".into()),
            },
            SettingField {
                id: BUDGET.into(),
                label: "Index size, in tokens".into(),
                description: Some(
                    "How much of memory a session starts with; the rest is found with \
                     `qcc memory search`."
                        .into(),
                ),
                kind: SettingKind::Text,
                default: Some(DEFAULT_BUDGET.to_string()),
            },
            SettingField {
                id: CONSOLIDATORS.into(),
                label: "Consolidators, first available first".into(),
                description: Some(
                    "The light models that will tidy memory up once a day: merge duplicates, \
                     replace what went stale, check what is flagged. Not used yet: the \
                     consolidator comes in a later release."
                        .into(),
                ),
                kind: SettingKind::Records(vec![
                    SettingColumn {
                        id: "provider".into(),
                        label: "Agent".into(),
                        kind: SettingColumnKind::Provider,
                        default: None,
                    },
                    SettingColumn {
                        id: "model".into(),
                        label: "Model".into(),
                        kind: SettingColumnKind::Model("provider".into()),
                        default: None,
                    },
                    SettingColumn {
                        id: "effort".into(),
                        label: "Effort".into(),
                        kind: SettingColumnKind::Effort(("provider".into(), "model".into())),
                        default: None,
                    },
                ]),
                default: Some(DEFAULT_CONSOLIDATORS.into()),
            },
        ]
    }

    fn on_settings(&mut self, values: Vec<(String, String)>) {
        self.settings = Settings::parse(&values);
    }

    fn on_session_opening(&mut self, opening: SessionOpening) -> Result<SessionContext, String> {
        self.remember_thread(opening.thread.clone(), opening.provider.clone());
        let budget = self.settings.budget;
        let replaces_memory = !self.settings.keep_native;
        let project = opening.project.map(|project| project.key);
        let text = self.memory()?.index(project.as_deref(), budget);
        Ok(SessionContext { text: Some(text), replaces_memory })
    }
}

qcc_plugin_sdk::export_plugin!(MemoryPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    fn call(args: &[(&str, &str)]) -> CommandCall {
        CommandCall {
            command: "save".into(),
            thread: None,
            args: args.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
            caller: None,
            cwd: None,
        }
    }

    #[test]
    fn settings_default_to_replacing_native_memory() {
        assert_eq!(Settings::parse(&[]), Settings::default());
        let keep =
            Settings::parse(&[(NATIVE_MEMORY.into(), "keep".into()), (BUDGET.into(), "50".into())]);
        assert!(keep.keep_native);
        assert_eq!(keep.budget, 200);
    }

    #[test]
    fn a_save_says_how_it_relates_once() {
        let base = [("kind", "fact"), ("title", "x")];
        assert_eq!(new_entry(&call(&base)).unwrap().relation, Relation::Unsaid);
        let replaced = new_entry(&call(&[base[0], base[1], ("supersedes", "mem_1")])).unwrap();
        assert_eq!(replaced.relation, Relation::Supersedes("mem_1".into()));
        assert!(
            new_entry(&call(&[base[0], base[1], ("supersedes", "a"), ("new", "true")])).is_err()
        );
        let tags = new_entry(&call(&[base[0], base[1], ("tags", "a, b,,c")])).unwrap().tags;
        assert_eq!(tags, ["a", "b", "c"]);
        assert!(new_entry(&call(&[("title", "x")])).unwrap_err().contains("--kind"));
    }

    #[test]
    fn events_are_named_either_way() {
        assert_eq!(event_number("ev_12").unwrap(), 12);
        assert_eq!(event_number("12").unwrap(), 12);
        assert!(event_number("mem_1").is_err());
        assert_eq!(since("7d").unwrap(), 7);
    }
}
