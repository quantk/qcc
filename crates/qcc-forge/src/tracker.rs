//! A panel beside a thread that shows what a forge says about the thread's branch.
//!
//! For a thread whose folder is a git checkout, the tracker reads its branch and
//! the `origin` remote with `git`, matches the remote's host with an instance the
//! user named in the `instances` setting, takes the token from the user's secrets
//! and lets its [`Source`] ask the forge's API. It uses only the `threads`,
//! `process`, `secrets`, `http`, `timers` and `views` imports any plugin may be
//! granted.
//!
//! The answer is kept per thread and asked again when the panel is drawn and a
//! minute has passed, every minute while the panel was looked at in the last few
//! minutes, and after an agent's turn. A server that asks to slow down is left
//! alone for as long as it asks, and one that refused the token until there is
//! another one, the settings change or the user asks.
//!
//! A thread whose pull request is watched (see [`crate::watch`]) is looked at
//! every two minutes whether or not its panel is on screen, and soon after each
//! of its agent's turns; each look goes to its [`Watch`]. Watches are kept in the
//! plugin's `kv` (permission `kv`), so they outlive the daemon, and end with the
//! thread: an archived or deleted thread is not watched. Waking the agent is
//! `threads.send`.
//!
//! A plugin passes its hooks on to each of its trackers; the `on_*` methods give
//! back what was not theirs, so several trackers can share one plugin.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use qcc_plugin_sdk::http::{self, Request};
use qcc_plugin_sdk::prelude::*;
use qcc_plugin_sdk::ui::Node;

use crate::instances::{self, Instance};
use crate::panel::{self, Context, Notice, Panel, WatchLine};
use crate::refusals::Refusals;
use crate::watch::{Snapshot, Status, Verdict, Watch};
use crate::{Forge, remote};

/// The setting with the forge's servers.
pub const SETTING: &str = "instances";
/// How old an answer may be before the panel asks again.
const INTERVAL: Duration = Duration::from_secs(60);
/// A panel drawn this recently is taken to be on screen.
const WATCH_WINDOW: Duration = Duration::from_secs(180);
/// The least time between two fetches for one thread, whatever asks for it.
const MIN_GAP: Duration = Duration::from_secs(5);
/// A fetch that has not finished in this long is given up.
const STUCK: Duration = Duration::from_secs(300);
const TICK_MS: u64 = 15_000;
/// How long to leave a server alone after a 429 that does not say.
pub const DEFAULT_RETRY_AFTER: Duration = Duration::from_secs(60);
const REQUEST_TIMEOUT_MS: u64 = 20_000;
/// How often a watched pull request is looked at.
const WATCH_INTERVAL: Duration = Duration::from_secs(120);
/// The `kv` keys of the watches: this, then the thread's id.
const WATCH_KEY: &str = "watch/";

/// One feature's side of a panel: what it asks the forge and how it reads the
/// answers. The tracker does the rest.
pub trait Source {
    /// One thing the panel lists: a merge request, a pull request.
    type Item: Clone;
    /// What a request asks for, handed back with its answer.
    type Step: Copy;

    fn forge(&self) -> &'static Forge;
    /// The id of the view the panel is.
    fn view(&self) -> &'static str;
    /// What the items are called: `merge requests`.
    fn plural(&self) -> &'static str;
    /// One of them: `merge request`.
    fn singular(&self) -> &'static str;
    /// The headers that carry the token.
    fn auth(&self, token: &str) -> Vec<(String, String)>;
    /// The first request of a look at a branch. Its failure is the look's failure;
    /// the requests [`answer`](Self::answer) adds only fill in details.
    fn first(&self, target: &Target) -> Result<Ask<Self::Step>, Notice>;
    /// A successful (2xx) answer: what it says goes into `items`, and what else to
    /// ask. An error from the first request is shown in the panel; one from the
    /// others is only logged.
    fn answer(
        &self,
        target: &Target,
        step: Self::Step,
        reply: &HttpReply,
        items: &mut Vec<Self::Item>,
    ) -> Result<Vec<Ask<Self::Step>>, Notice>;
    /// What a failed answer to the first request says, for the panel.
    fn error_message(&self, reply: &HttpReply) -> String;
    /// How long to leave the server alone after `reply`, if it asks to.
    fn slow_down(&self, reply: &HttpReply) -> Option<Duration> {
        (reply.status == 429).then(|| retry_after(&reply.headers).unwrap_or(DEFAULT_RETRY_AFTER))
    }
    fn render_item(&self, item: &Self::Item) -> Node;
    /// What the watch compares for `item`. A source that leaves this `None` for
    /// every item cannot be watched. Items fetched for a [`Target`] with `watch`
    /// set should have what a snapshot needs.
    fn snapshot(&self, _item: &Self::Item) -> Option<Snapshot> {
        None
    }
}

/// A request a [`Source`] wants sent.
pub struct Ask<S> {
    pub step: S,
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

impl<S> Ask<S> {
    pub fn get(step: S, url: String) -> Self {
        Self { step, method: "GET", url, headers: Vec::new(), body: None }
    }

    /// A POST of a JSON body.
    pub fn post_json(step: S, url: String, body: &serde_json::Value) -> Self {
        Self {
            step,
            method: "POST",
            url,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: Some(body.to_string().into_bytes()),
        }
    }
}

/// The branch, where it lives and the token to ask with.
pub struct Target {
    pub instance: Instance,
    /// The remote's path: `group/sub/project`, `owner/repository`.
    pub project: String,
    pub branch: String,
    /// Kept only while the fetch runs, never shown or logged.
    pub token: String,
    /// The thread's pull request is watched: ask for what a [`Snapshot`] needs
    /// (failed checks, the text of reviews and comments, the token's user).
    pub watch: bool,
}

impl Target {
    fn context(&self) -> Context {
        Context {
            branch: self.branch.clone(),
            project: self.project.clone(),
            instance: self.instance.url.clone(),
        }
    }
}

pub struct Tracker<S: Source> {
    source: S,
    /// From the settings; `None` until they arrive, which means the default.
    instances: Option<Result<Vec<Instance>, String>>,
    threads: HashMap<String, Watched<S::Item>>,
    processes: HashMap<u64, GitRun>,
    requests: HashMap<u64, HttpRun<S::Step>>,
    /// Instances that asked to slow down, by URL, and until when to leave them alone.
    cooldown: HashMap<String, Instant>,
    /// Shared with the plugin's other features, which may learn of a token first.
    pub refusals: Refusals,
    timer: Option<u64>,
    /// By thread, as they are in `kv`.
    watches: HashMap<String, Watch>,
    /// The watches were read from `kv`.
    loaded: bool,
}

/// What the tracker knows about one thread's branch.
struct Watched<T> {
    /// When the panel was last drawn.
    seen: Option<Instant>,
    /// Answers to an older fetch are dropped.
    generation: u64,
    fetch: Option<Fetch<T>>,
    /// When the last fetch began.
    started: Option<Instant>,
    /// When the last fetch ended.
    fetched: Option<Instant>,
    /// When the last fetch for the watch ended; `None` asks for one soon.
    looked: Option<Instant>,
    context: Option<Context>,
    items: Option<Vec<T>>,
    notice: Option<Notice>,
}

impl<T> Default for Watched<T> {
    fn default() -> Self {
        Self {
            seen: None,
            generation: 0,
            fetch: None,
            started: None,
            fetched: None,
            looked: None,
            context: None,
            items: None,
            notice: None,
        }
    }
}

impl<T: Clone> Watched<T> {
    fn on_screen(&self, now: Instant) -> bool {
        self.seen.is_some_and(|seen| now.duration_since(seen) < WATCH_WINDOW)
    }

    fn due(&self, now: Instant) -> bool {
        self.fetch.is_none()
            && self.fetched.is_none_or(|fetched| now.duration_since(fetched) >= INTERVAL)
    }

    fn due_for_watch(&self, now: Instant) -> bool {
        self.fetch.is_none()
            && self.looked.is_none_or(|looked| now.duration_since(looked) >= WATCH_INTERVAL)
    }

    fn may_start(&self, now: Instant) -> bool {
        self.fetch.is_none()
            && self.started.is_none_or(|started| now.duration_since(started) >= MIN_GAP)
    }

    fn panel(&self, now: Instant) -> Panel<T> {
        Panel {
            context: self.context.clone(),
            items: self.items.clone(),
            notice: self.notice.clone(),
            updating: self.fetch.is_some(),
            age: self.fetched.map(|fetched| now.duration_since(fetched)),
            watch: None,
        }
    }
}

/// One look at a thread's branch, from `git` to the last API answer.
struct Fetch<T> {
    started: Instant,
    branch: Option<Result<String, String>>,
    remote: Option<Result<String, String>>,
    target: Option<Target>,
    items: Vec<T>,
    /// API answers still to come.
    pending: usize,
    /// Begun while the thread was watched.
    watch: bool,
    /// The user asked for it: the server is asked even if it refused the token.
    by_user: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GitQuery {
    Branch,
    Remote,
}

struct GitRun {
    thread: String,
    generation: u64,
    query: GitQuery,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

struct HttpRun<S> {
    thread: String,
    generation: u64,
    step: S,
    /// The look's first request: without its answer there is nothing to show.
    first: bool,
}

/// How a fetch ended.
enum Ended<T> {
    /// Nothing to ask the forge about: the panel explains why.
    Explained { context: Option<Context>, notice: Notice },
    /// The forge did not answer as it should; what was shown before stays.
    Failed { context: Option<Context>, notice: Notice },
    Found {
        context: Context,
        items: Vec<T>,
        /// Asked for what the watch needs.
        watch: bool,
    },
}

impl<S: Source> Tracker<S> {
    pub fn new(source: S) -> Self {
        Self {
            source,
            instances: None,
            threads: HashMap::new(),
            processes: HashMap::new(),
            requests: HashMap::new(),
            cooldown: HashMap::new(),
            refusals: Refusals::default(),
            timer: None,
            watches: HashMap::new(),
            loaded: false,
        }
    }

    fn forge(&self) -> &'static Forge {
        self.source.forge()
    }

    /// The servers the user named, or the default until the settings arrive.
    pub fn instances(&self) -> Result<Vec<Instance>, String> {
        match &self.instances {
            Some(instances) => instances.clone(),
            None => instances::parse(self.forge(), self.forge().default_instances),
        }
    }

    fn watched(&mut self, thread: &str) -> &mut Watched<S::Item> {
        self.threads.entry(thread.to_owned()).or_default()
    }

    fn fetch_mut(&mut self, thread: &str) -> Option<&mut Fetch<S::Item>> {
        self.threads.get_mut(thread).and_then(|w| w.fetch.as_mut())
    }

    /// Keep one timer running while some panel is on screen.
    fn keep_ticking(&mut self) {
        let now = Instant::now();
        let watching = self.watches.values().any(Watch::is_active);
        if self.timer.is_none() && (watching || self.threads.values().any(|w| w.on_screen(now))) {
            self.timer = timers::start(TICK_MS).ok();
        }
    }

    fn start(&mut self, thread: &str, by_user: bool) {
        let now = Instant::now();
        let watch = self.watching(thread);
        let watched = self.watched(thread);
        watched.generation += 1;
        watched.started = Some(now);
        watched.fetch = Some(Fetch {
            started: now,
            branch: None,
            remote: None,
            target: None,
            items: Vec::new(),
            pending: 0,
            watch,
            by_user,
        });
        let generation = watched.generation;
        let cwd = match threads::get(thread) {
            Ok(info) => info.cwd,
            Err(error) => {
                let notice = Notice::problem(format!("Cannot read the thread: {error}"));
                return self.finish(thread, Ended::Failed { context: None, notice });
            }
        };
        for (query, args) in [
            (GitQuery::Branch, &["symbolic-ref", "--quiet", "--short", "HEAD"][..]),
            (GitQuery::Remote, &["remote", "get-url", "origin"][..]),
        ] {
            let mut full = vec!["-C".to_owned(), cwd.clone()];
            full.extend(args.iter().map(|arg| (*arg).to_owned()));
            let options = process::SpawnOptions {
                program: "git".into(),
                args: full,
                // No prompt for credentials or a pager: nothing here talks to a remote.
                env: vec![("GIT_TERMINAL_PROMPT".into(), "0".into())],
                cwd: None,
                workload: None,
            };
            match process::spawn(&options) {
                Ok(id) => {
                    let _ = process::close_stdin(id);
                    let run = GitRun {
                        thread: thread.to_owned(),
                        generation,
                        query,
                        stdout: Vec::new(),
                        stderr: Vec::new(),
                    };
                    self.processes.insert(id, run);
                }
                Err(error) => {
                    let notice = Notice::problem(format!("Cannot run git: {error}"));
                    return self.finish(thread, Ended::Failed { context: None, notice });
                }
            }
        }
    }

    fn git_done(&mut self, run: GitRun, code: Option<i32>) {
        let Some(fetch) = self.fetch_of(&run.thread, run.generation) else {
            return;
        };
        let output = String::from_utf8_lossy(&run.stdout).trim().to_owned();
        let result = if code == Some(0) && !output.is_empty() {
            Ok(output)
        } else {
            Err(String::from_utf8_lossy(&run.stderr).trim().to_owned())
        };
        match run.query {
            GitQuery::Branch => fetch.branch = Some(result),
            GitQuery::Remote => fetch.remote = Some(result),
        }
        if fetch.branch.is_some() && fetch.remote.is_some() {
            self.ask_forge(&run.thread);
        }
    }

    fn fetch_of(&mut self, thread: &str, generation: u64) -> Option<&mut Fetch<S::Item>> {
        let watched = self.threads.get_mut(thread)?;
        if watched.generation != generation {
            return None;
        }
        watched.fetch.as_mut()
    }

    /// The branch and remote are known: find the instance and ask it.
    fn ask_forge(&mut self, thread: &str) {
        let Some(fetch) = self.fetch_mut(thread) else {
            return;
        };
        let (Some(branch), Some(remote)) = (fetch.branch.clone(), fetch.remote.clone()) else {
            return;
        };
        let (watch, by_user) = (fetch.watch, fetch.by_user);
        let target = match self.target(thread, branch, remote, watch) {
            Ok(target) => target,
            Err(outcome) => return self.finish(thread, *outcome),
        };
        let context = target.context();
        if by_user {
            self.refusals.forget(&target.instance.url, &target.token);
        } else if let Some(said) = self.refusals.of(&target.instance.url, &target.token) {
            let notice = Notice::problem(format!("{}: {said}", self.forge().name)).in_settings();
            self.finish(thread, Ended::Failed { context: Some(context), notice });
            // The server was not asked, so a press of Refresh need not wait.
            self.watched(thread).started = None;
            return;
        }
        let ask = match self.source.first(&target) {
            Ok(ask) => ask,
            Err(notice) => {
                return self.finish(thread, Ended::Explained { context: Some(context), notice });
            }
        };
        if let Err(error) = self.send(thread, &target.token, ask, true) {
            let notice = Notice::problem(format!("Cannot ask {}: {error}", self.forge().name));
            return self.finish(thread, Ended::Failed { context: Some(context), notice });
        }
        if let Some(fetch) = self.fetch_mut(thread) {
            fetch.target = Some(target);
        }
    }

    fn target(
        &self,
        thread: &str,
        branch: Result<String, String>,
        remote: Result<String, String>,
        watch: bool,
    ) -> Result<Target, Box<Ended<S::Item>>> {
        let forge = self.forge();
        let name = forge.name;
        let explained = |notice| Err(Box::new(Ended::Explained { context: None, notice }));
        let branch = match branch {
            Ok(branch) => branch,
            Err(error) if error.contains("not a git repository") => {
                return explained(Notice::info("The thread's folder is not a git repository."));
            }
            Err(_) => {
                return explained(Notice::info("The thread is not on a branch (detached HEAD)."));
            }
        };
        let Ok(remote_url) = remote else {
            return explained(Notice::info(format!(
                "Branch {branch} has no origin remote, so no {name} to ask."
            )));
        };
        let Some(remote) = remote::parse(&remote_url) else {
            return explained(Notice::info(format!(
                "The origin remote ({remote_url}) is not on a server."
            )));
        };
        let instances = match self.instances() {
            Ok(instances) => instances,
            Err(error) => {
                return explained(
                    Notice::problem(format!("The instances setting is wrong: {error}"))
                        .in_settings()
                        .hint(format!(
                            "qcc plugin set {} {SETTING} \"{}\"",
                            forge.plugin, forge.setting_example
                        )),
                );
            }
        };
        let Some(project) = instances::find(&instances, &remote) else {
            return explained(
                Notice::info(format!(
                    "The origin remote is on {}, which is not a {name} named in the plugin's settings.",
                    remote.host
                ))
                .in_settings()
                .hint(format!(
                    "qcc plugin set {} {SETTING} \"{}\"",
                    forge.plugin,
                    instances::with_added(forge, &instances, &format!("https://{}", remote.host))
                )),
            );
        };
        let instance = project.instance.clone();
        let context = Context {
            branch: branch.clone(),
            project: project.path.clone(),
            instance: instance.url.clone(),
        };
        if let Some(wait) = self.asked_to_wait(&instance.url) {
            let wait = wait.as_secs().max(1);
            return Err(Box::new(Ended::Failed {
                context: Some(context),
                notice: Notice::problem(format!(
                    "{name} asked to slow down; asking again in {wait} s."
                )),
            }));
        }
        let token = match secrets::get(&instance.secret, Some(thread)) {
            Ok(Some(token)) => token,
            Ok(None) => {
                let notice = Notice::problem(format!(
                    "No token for {}: store one {} as the secret {}.",
                    instance.host, forge.token_kind, instance.secret
                ))
                .in_settings()
                .hint(format!("qcc secret set {} --global", instance.secret));
                return Err(Box::new(Ended::Explained { context: Some(context), notice }));
            }
            Err(error) => {
                let notice =
                    Notice::problem(format!("Cannot read the secret {}: {error}", instance.secret));
                return Err(Box::new(Ended::Failed { context: Some(context), notice }));
            }
        };
        Ok(Target { instance, project: project.path, branch, token, watch })
    }

    fn send(
        &mut self,
        thread: &str,
        token: &str,
        ask: Ask<S::Step>,
        first: bool,
    ) -> Result<(), String> {
        let mut headers = self.source.auth(token);
        headers.push(("Accept".into(), "application/json".into()));
        headers.extend(ask.headers);
        let request = Request {
            method: ask.method.into(),
            url: ask.url,
            headers,
            body: ask.body,
            timeout_ms: Some(REQUEST_TIMEOUT_MS),
        };
        let id = http::send(&request)?;
        let generation = self.threads.get(thread).map_or(0, |w| w.generation);
        let run = HttpRun { thread: thread.to_owned(), generation, step: ask.step, first };
        self.requests.insert(id, run);
        if let Some(fetch) = self.fetch_mut(thread) {
            fetch.pending += 1;
        }
        Ok(())
    }

    fn answered(&mut self, run: HttpRun<S::Step>, answer: Result<HttpReply, String>) {
        let name = self.forge().name;
        let thread = run.thread;
        let Some(fetch) = self.fetch_of(&thread, run.generation) else {
            return;
        };
        fetch.pending = fetch.pending.saturating_sub(1);
        let Some(target) = fetch.target.as_ref() else {
            return;
        };
        let (context, instance) = (target.context(), target.instance.url.clone());
        let token = target.token.clone();
        let reply = match answer {
            Ok(reply) => reply,
            Err(error) => {
                if run.first {
                    let notice = Notice::problem(format!("{name} did not answer: {error}"));
                    return self.finish(&thread, Ended::Failed { context: Some(context), notice });
                }
                log::debug(format!("a detail did not come: {error}"));
                return self.maybe_done(&thread);
            }
        };
        if let Some(wait) = self.source.slow_down(&reply) {
            self.cooldown.insert(instance.clone(), Instant::now() + wait);
        }
        let ok = (200..300).contains(&reply.status);
        if !ok {
            if !run.first {
                // Without a detail the item is still worth showing.
                return self.maybe_done(&thread);
            }
            let said = self.source.error_message(&reply);
            let mut notice = Notice::problem(format!("{name}: {said}"));
            if reply.status == 401 {
                self.refusals.remember(&instance, &token, said);
            }
            // A wrong or expired token, or one that may not read the project.
            if matches!(reply.status, 401 | 403) {
                notice = notice.in_settings();
            }
            return self.finish(&thread, Ended::Failed { context: Some(context), notice });
        }
        if run.first {
            self.refusals.forget(&instance, &token);
        }
        let Self { source, threads, .. } = self;
        let Some(fetch) = threads.get_mut(&thread).and_then(|w| w.fetch.as_mut()) else {
            return;
        };
        let Some(target) = fetch.target.as_ref() else {
            return;
        };
        let more = match source.answer(target, run.step, &reply, &mut fetch.items) {
            Ok(more) => more,
            Err(notice) if run.first => {
                return self.finish(&thread, Ended::Failed { context: Some(context), notice });
            }
            Err(notice) => {
                log::debug(format!("cannot read a detail: {}", notice.text));
                Vec::new()
            }
        };
        for ask in more {
            if let Err(error) = self.send(&thread, &token, ask, false) {
                log::debug(format!("cannot ask for a detail: {error}"));
            }
        }
        self.maybe_done(&thread);
    }

    fn maybe_done(&mut self, thread: &str) {
        let Some(fetch) = self.fetch_mut(thread) else {
            return;
        };
        if fetch.pending > 0 {
            return;
        }
        let Some(target) = fetch.target.as_ref() else {
            return;
        };
        let outcome = Ended::Found {
            context: target.context(),
            items: std::mem::take(&mut fetch.items),
            watch: target.watch,
        };
        self.finish(thread, outcome);
    }

    fn finish(&mut self, thread: &str, outcome: Ended<S::Item>) {
        let view = self.source.view();
        let watched = self.watched(thread);
        let now = Instant::now();
        if watched.fetch.as_ref().is_some_and(|fetch| fetch.watch) {
            watched.looked = Some(now);
        }
        watched.fetch = None;
        watched.fetched = Some(now);
        let mut found = None;
        match outcome {
            Ended::Explained { context, notice } => {
                watched.context = context;
                watched.items = None;
                watched.notice = Some(notice);
            }
            Ended::Failed { context, notice } => {
                // Items of another branch or project are not this one's.
                if watched.context != context {
                    watched.items = None;
                }
                watched.context = context;
                watched.notice = Some(notice);
            }
            Ended::Found { context, items, watch } => {
                if watch {
                    found = Some(items.clone());
                }
                watched.context = Some(context);
                watched.items = Some(items);
                watched.notice = None;
            }
        }
        if let Some(items) = found {
            self.observe(thread, &items);
        }
        let _ = views::refresh(view, Some(thread));
    }

    // ----- the watch --------------------------------------------------------------

    fn watching(&self, thread: &str) -> bool {
        self.watches.get(thread).is_some_and(Watch::is_active)
    }

    /// Read the watches the plugin kept, once.
    fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let keys = match kv::keys(WATCH_KEY) {
            Ok(keys) => keys,
            Err(error) => return log::warn(format!("cannot read the watches: {error}")),
        };
        for key in keys {
            let Some(thread) = key.strip_prefix(WATCH_KEY) else { continue };
            let parsed = kv::get(&key)
                .ok()
                .flatten()
                .and_then(|bytes| serde_json::from_slice::<Watch>(&bytes).ok());
            match parsed {
                Some(watch) => {
                    self.watches.insert(thread.to_owned(), watch);
                }
                None => {
                    log::warn(format!("dropping the unreadable watch of {thread}"));
                    let _ = kv::remove(&key);
                }
            }
        }
        self.keep_ticking();
    }

    fn save(&self, thread: &str) {
        let key = format!("{WATCH_KEY}{thread}");
        let saved = match self.watches.get(thread) {
            Some(watch) => match serde_json::to_vec(watch) {
                Ok(bytes) => kv::put(&key, &bytes),
                Err(error) => Err(error.to_string()),
            },
            None => kv::remove(&key),
        };
        if let Err(error) = saved {
            log::warn(format!("cannot keep the watch of {thread}: {error}"));
        }
    }

    fn forget_watch(&mut self, thread: &str, why: &str) {
        if self.watches.remove(thread).is_some() {
            log::info(format!("stopped watching for thread {thread}: {why}"));
            self.save(thread);
        }
    }

    /// A look for the watch found `items`.
    fn observe(&mut self, thread: &str, items: &[S::Item]) {
        if !self.watching(thread) {
            return;
        }
        let busy = match threads::get(thread) {
            Ok(info) if info.state == ThreadState::Archived => {
                return self.forget_watch(thread, "the thread is archived");
            }
            Ok(info) => matches!(info.state, ThreadState::Working | ThreadState::Waiting),
            Err(error) => return log::debug(format!("cannot read thread {thread}: {error}")),
        };
        let snapshots: Vec<Snapshot> =
            items.iter().filter_map(|item| self.source.snapshot(item)).collect();
        let noun = self.source.singular();
        let Some(watch) = self.watches.get_mut(thread) else { return };
        let before = watch.clone();
        match watch.observe(noun, &snapshots, busy, unix_now()) {
            Verdict::Wake(message) => match threads::send(thread, &message) {
                Ok(()) => log::info(format!("woke thread {thread}: news on its {noun}")),
                Err(error) => log::warn(format!("cannot wake thread {thread}: {error}")),
            },
            Verdict::Stopped(reason) => {
                log::info(format!("stopped watching for thread {thread}: {reason}"));
            }
            Verdict::Quiet | Verdict::Held => {}
        }
        if self.watches.get(thread) != Some(&before) {
            self.save(thread);
        }
    }

    /// Start watching the pull request of `thread`'s branch, or resume a paused
    /// watch. What it says, for whoever asked.
    pub fn watch(&mut self, thread: &str) -> Result<String, String> {
        self.load();
        let info = threads::get(thread)?;
        if info.state == ThreadState::Archived {
            return Err(format!("thread {thread} is archived"));
        }
        let noun = self.source.singular();
        let message = match self.watches.get_mut(thread) {
            Some(watch) if watch.status == Status::Paused => {
                watch.resume();
                format!("Resumed the watch on the {noun} of thread {thread}.")
            }
            Some(watch) if watch.is_active() => {
                return Ok(format!("The {noun} of thread {thread} is already watched."));
            }
            _ => {
                self.watches.insert(thread.to_owned(), Watch::new());
                format!(
                    "Watching the open {noun} of thread {thread}'s branch: its agent is told when \
                     checks fail, a review or comment comes, or a conflict appears."
                )
            }
        };
        self.save(thread);
        let now = Instant::now();
        let watched = self.watched(thread);
        watched.looked = None;
        if watched.may_start(now) {
            self.start(thread, true);
        }
        self.keep_ticking();
        Ok(message)
    }

    /// Stop watching `thread`'s pull request.
    pub fn unwatch(&mut self, thread: &str) -> String {
        self.load();
        let noun = self.source.singular();
        if self.watches.remove(thread).is_some() {
            self.save(thread);
            let _ = views::refresh(self.source.view(), Some(thread));
            format!("Stopped watching the {noun} of thread {thread}.")
        } else {
            format!("The {noun} of thread {thread} was not watched.")
        }
    }

    fn watch_line(&self, thread: &str) -> Option<WatchLine> {
        let open = || {
            self.threads.get(thread).and_then(|w| w.items.as_ref()).is_some_and(|items| {
                items.iter().filter_map(|item| self.source.snapshot(item)).any(|s| s.open)
            })
        };
        Some(match self.watches.get(thread) {
            None if open() => WatchLine::Offer,
            None => return None,
            Some(watch) => match &watch.status {
                Status::Active => {
                    WatchLine::Active { label: watch.label.clone(), wakes: watch.wakes }
                }
                Status::Paused => WatchLine::Paused { label: watch.label.clone() },
                Status::Stopped { reason } => {
                    WatchLine::Stopped { reason: reason.clone(), offer: open() }
                }
            },
        })
    }

    fn tick(&mut self) {
        let now = Instant::now();
        self.check_watched_threads();
        let mut due = Vec::new();
        for (thread, watched) in &mut self.threads {
            if watched
                .fetch
                .as_ref()
                .is_some_and(|fetch| now.duration_since(fetch.started) >= STUCK)
            {
                watched.fetch = None;
            }
            if watched.on_screen(now) && watched.due(now) {
                due.push(thread.clone());
            }
        }
        for thread in self.watches.iter().filter(|(_, w)| w.is_active()).map(|(t, _)| t) {
            let watched = self.threads.get(thread);
            if watched.is_none_or(|w| w.due_for_watch(now) && w.may_start(now))
                && !due.contains(thread)
            {
                due.push(thread.clone());
            }
        }
        for thread in due {
            self.start(&thread, false);
        }
        // Threads nobody looked at for long are forgotten; their panel starts over.
        let watches = &self.watches;
        self.threads.retain(|thread, watched| {
            watched.fetch.is_some()
                || watches.contains_key(thread)
                || watched.seen.is_some_and(|seen| now.duration_since(seen) < WATCH_WINDOW * 10)
        });
        self.keep_ticking();
    }

    /// Watches of threads that are gone or archived end.
    fn check_watched_threads(&mut self) {
        let active: Vec<String> =
            self.watches.iter().filter(|(_, w)| w.is_active()).map(|(t, _)| t.clone()).collect();
        for thread in active {
            match threads::get(&thread) {
                Ok(info) if info.state == ThreadState::Archived => {
                    self.forget_watch(&thread, "the thread is archived");
                }
                Ok(_) => {}
                Err(error) => self.forget_watch(&thread, &error),
            }
        }
    }

    fn draw(&mut self, thread: &str, now: Instant) -> Node {
        let mut panel = self.watched(thread).panel(now);
        panel.watch = self.watch_line(thread);
        let source = &self.source;
        panel::render(&panel, source.forge(), source.plural(), |item| source.render_item(item))
    }

    /// The plugin's settings changed.
    pub fn on_settings(&mut self, values: &[(String, String)]) {
        self.load();
        self.refusals.clear();
        let setting =
            values.iter().find(|(id, _)| id == SETTING).map_or("", |(_, value)| value.as_str());
        let parsed = instances::parse(self.forge(), setting);
        if self.instances.as_ref() == Some(&parsed) {
            return;
        }
        self.instances = Some(parsed);
        // Every answer was looked for with the old instances.
        for watched in self.threads.values_mut() {
            watched.fetched = None;
            watched.started = None;
        }
        self.cooldown.clear();
        let _ = views::refresh(self.source.view(), None);
    }

    /// An agent's turn ended in `thread`: it may have pushed or opened something.
    pub fn on_turn_ended(&mut self, thread: &str) {
        let now = Instant::now();
        if self.watching(thread) {
            // News held while the agent worked can go to it now.
            self.watched(thread).looked = None;
        }
        if self.threads.get(thread).is_some_and(|w| w.on_screen(now) && w.may_start(now)) {
            self.start(thread, false);
        } else if let Some(watched) = self.threads.get_mut(thread) {
            // Not now, but the next time the panel is drawn or the timer ticks.
            watched.fetched = None;
        }
    }

    /// An event of a process; given back when it is not one of this tracker's.
    pub fn on_process(&mut self, event: ProcessEvent) -> Option<ProcessEvent> {
        match event {
            ProcessEvent::Stdout { process, data } => match self.processes.get_mut(&process) {
                Some(run) => run.stdout.extend_from_slice(&data),
                None => return Some(ProcessEvent::Stdout { process, data }),
            },
            ProcessEvent::Stderr { process, data } => match self.processes.get_mut(&process) {
                Some(run) => run.stderr.extend_from_slice(&data),
                None => return Some(ProcessEvent::Stderr { process, data }),
            },
            ProcessEvent::Exit { process, code, out_of_memory } => {
                match self.processes.remove(&process) {
                    Some(run) => self.git_done(run, code),
                    None => return Some(ProcessEvent::Exit { process, code, out_of_memory }),
                }
            }
        }
        None
    }

    /// An answer to a request; given back when it is not one of this tracker's.
    pub fn on_http_response(&mut self, response: HttpResponse) -> Option<HttpResponse> {
        match self.requests.remove(&response.request) {
            Some(run) => {
                self.answered(run, response.answer);
                None
            }
            None => Some(response),
        }
    }

    /// A timer fired; `false` when it is not this tracker's.
    pub fn on_timer(&mut self, timer: u64) -> bool {
        if self.timer != Some(timer) {
            return false;
        }
        self.timer = None;
        self.tick();
        true
    }

    /// How much longer the server at `instance` asked to be left alone, if it did.
    pub fn asked_to_wait(&self, instance: &str) -> Option<Duration> {
        self.cooldown.get(instance)?.checked_duration_since(Instant::now())
    }

    /// Another feature of the plugin was asked to slow down.
    pub fn leave_alone(&mut self, instance: &str, wait: Duration) {
        self.cooldown.insert(instance.to_owned(), Instant::now() + wait);
    }

    /// Where the last look at `thread`'s branch went: its branch, project and
    /// server. `None` before one found a project.
    pub fn context(&self, thread: &str) -> Option<Context> {
        self.threads.get(thread).and_then(|watched| watched.context.clone())
    }

    /// The panel of `thread`, drawn now; a look starts when the last one is old.
    pub fn render(&mut self, thread: &str) -> String {
        self.render_node(thread).to_json()
    }

    /// [`render`](Self::render) as a node, for a plugin that adds to the panel.
    pub fn render_node(&mut self, thread: &str) -> Node {
        self.load();
        let now = Instant::now();
        let watched = self.watched(thread);
        watched.seen = Some(now);
        if watched.due(now) && watched.may_start(now) {
            self.start(thread, false);
        }
        self.keep_ticking();
        self.draw(thread, now)
    }

    /// A button of the panel of `thread` was pressed.
    pub fn action(&mut self, thread: &str, action: &str) -> String {
        self.action_node(thread, action).to_json()
    }

    /// [`action`](Self::action) as a node.
    pub fn action_node(&mut self, thread: &str, action: &str) -> Node {
        self.load();
        let now = Instant::now();
        match action {
            panel::WATCH => {
                if let Err(error) = self.watch(thread) {
                    log::warn(format!("cannot watch thread {thread}: {error}"));
                }
            }
            panel::UNWATCH => {
                self.unwatch(thread);
            }
            _ => {}
        }
        if action == panel::REFRESH {
            let watched = self.watched(thread);
            watched.seen = Some(now);
            if let Some(fetch) = &mut watched.fetch {
                fetch.by_user = true;
            } else if watched.may_start(now) {
                self.start(thread, true);
            }
            self.keep_ticking();
        }
        self.draw(thread, now)
    }
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

pub fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

/// `Retry-After` in seconds; the forges do not send the date form. Capped, so a
/// wrong header does not silence the panel for good.
pub fn retry_after(headers: &[(String, String)]) -> Option<Duration> {
    let seconds: u64 = header(headers, "retry-after")?.trim().parse().ok()?;
    Some(Duration::from_secs(seconds.clamp(1, 3600)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_is_read_in_seconds_and_capped() {
        let headers = |value: &str| vec![("Retry-After".to_owned(), value.to_owned())];
        assert_eq!(retry_after(&headers("120")), Some(Duration::from_secs(120)));
        assert_eq!(retry_after(&headers("0")), Some(Duration::from_secs(1)));
        assert_eq!(retry_after(&headers("99999")), Some(Duration::from_secs(3600)));
        assert_eq!(retry_after(&headers("Wed, 21 Oct 2015 07:28:00 GMT")), None);
        assert_eq!(retry_after(&[]), None);
    }
}
