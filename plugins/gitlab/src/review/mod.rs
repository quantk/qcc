//! Reviewing a merge request in the panel beside a thread.
//!
//! Opened from a merge request of the panel (or by its number or link), the review
//! shows the merge request's changed files with their diffs and its discussions,
//! links the lines to the thread's own checkout when it is on the merge request's
//! branch, and hands files and discussions to the thread's agent with a message
//! that names the merge request.
//!
//! **Nothing is written to GitLab without the user's confirmation.** A comment on
//! a line, a general comment and a reply are *drafts*, kept in the plugin's `kv`.
//! Posting them is a step of its own: the panel lists exactly what would be posted
//! and where, and only its "Post to GitLab" button sends it. Before posting, the
//! merge request is read once more; if it has new commits the review is refreshed
//! instead and the user confirms again, because a comment's line may have moved.
//!
//! Reading needs a token with `read_api`, writing needs `api`; the review asks
//! GitLab which the token has and says so in the panel when it can only read.
//!
//! The host's imports are behind [`Host`], so the whole flow runs in tests against
//! recorded answers.

pub mod api;
mod diff;
mod draft;
mod message;
mod panel;

use std::collections::HashMap;
use std::time::Instant;

use qcc_forge::{Context, Instance, instances, remote};
use qcc_plugin_sdk::http::Request;
use qcc_plugin_sdk::prelude::HttpResponse;
use qcc_plugin_sdk::ui::{Node, Tone};
use serde::{Deserialize, Serialize};

use crate::client;
use api::{Discussion, File, Mr};
use diff::Side;
use draft::{Draft, Kind, LineTarget};

pub const ACTION: &str = "review.";
const KV_KEY: &str = "review/";
/// Merge requests with drafts kept per thread.
const MAX_SAVED: usize = 20;
const REQUEST_TIMEOUT_MS: u64 = 20_000;
/// Characters of a draft; GitLab's limit is much larger, this only stops a mistake.
const MAX_DRAFT_CHARS: usize = 20_000;

/// What the review needs of the daemon.
pub trait Host {
    /// The token in the secret `name`, as `qcc secret exec` in that thread would see it.
    fn token(&self, name: &str, thread: &str) -> Result<Option<String>, String>;
    fn send(&mut self, request: Request) -> Result<u64, String>;
    fn read(&self, key: &str) -> Option<Vec<u8>>;
    fn write(&self, key: &str, value: Option<&[u8]>);
    fn tell_agent(&self, thread: &str, text: &str) -> Result<(), String>;
    /// Ask the app to draw the view again.
    fn redraw(&self, thread: &str);
}

/// What the plugin knows around the review.
pub struct Env<'a> {
    pub instances: &'a [Instance],
    /// Where the thread's branch is, from the merge request panel.
    pub context: Option<&'a Context>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Files,
    Discussions,
    Drafts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Mr,
    /// The merge request again, before posting.
    Recheck,
    Files(u32),
    /// The older `/changes`, for a GitLab without `/diffs`.
    Changes,
    Discussions(u32),
    Scope,
    Viewer,
    Post(u32),
}

struct Run {
    thread: String,
    generation: u64,
    step: Step,
}

/// A merge request open in the panel.
pub struct Session {
    pub base: String,
    pub project: String,
    pub iid: u64,
    generation: u64,
    pub mr: Option<Mr>,
    pub files: Option<Vec<File>>,
    pub discussions: Option<Vec<Discussion>>,
    pub viewer: Option<String>,
    /// `None` until GitLab says (or when it cannot).
    pub can_write: Option<bool>,
    pending: usize,
    pub error: Option<String>,
    pub notice: Option<(Tone, String)>,
    pub tab: Tab,
    pub file: Option<usize>,
    pub drafts: Vec<Draft>,
    next_id: u32,
    /// The drafts the user is about to post.
    pub confirm: Option<Vec<u32>>,
    publishing: Option<Publishing>,
    fetched: Option<Instant>,
    open: bool,
}

struct Publishing {
    queue: Vec<u32>,
    total: usize,
    /// The merge request was read again and has not moved.
    checked: bool,
}

impl Session {
    fn new(base: String, project: String, iid: u64) -> Self {
        Self {
            base,
            project,
            iid,
            generation: 0,
            mr: None,
            files: None,
            discussions: None,
            viewer: None,
            can_write: None,
            pending: 0,
            error: None,
            notice: None,
            tab: Tab::Files,
            file: None,
            drafts: Vec::new(),
            next_id: 1,
            confirm: None,
            publishing: None,
            fetched: None,
            open: true,
        }
    }

    pub fn loading(&self) -> bool {
        self.pending > 0
    }

    pub fn posting(&self) -> Option<(usize, usize)> {
        self.publishing.as_ref().map(|p| (p.total - p.queue.len(), p.total))
    }

    pub fn age(&self) -> Option<std::time::Duration> {
        self.fetched.map(|at| at.elapsed())
    }

    fn draft(&self, id: u32) -> Option<&Draft> {
        self.drafts.iter().find(|d| d.id == id)
    }

    fn same(&self, base: &str, project: &str, iid: u64) -> bool {
        self.base == base && self.project == project && self.iid == iid
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    base: String,
    project: String,
    iid: u64,
    next_id: u32,
    drafts: Vec<Draft>,
}

impl Saved {
    fn same(&self, base: &str, project: &str, iid: u64) -> bool {
        self.base == base && self.project == project && self.iid == iid
    }
}

#[derive(Default)]
pub struct Review {
    /// The secret of each server, by its URL, as the settings last said.
    secrets: HashMap<String, String>,
    sessions: HashMap<String, Session>,
    requests: HashMap<u64, Run>,
    /// What `kv` holds of each thread, read once.
    saved: HashMap<String, Vec<Saved>>,
}

/// Where a merge request is, from what the user typed.
#[derive(Debug, PartialEq, Eq)]
pub struct Located {
    pub base: String,
    pub project: String,
    pub iid: u64,
}

/// `42`, `!42`, or the link of a merge request on a server of the settings.
pub fn locate(
    text: &str,
    context: Option<&Context>,
    instances: &[Instance],
) -> Result<Located, String> {
    let text = text.trim();
    let number = text.strip_prefix('!').unwrap_or(text);
    if let Ok(iid) = number.parse::<u64>() {
        let context = context.ok_or("the thread's project is not known yet: refresh the panel")?;
        return Ok(Located {
            base: context.instance.clone(),
            project: context.project.clone(),
            iid,
        });
    }
    let url = text.split(['?', '#']).next().unwrap_or(text);
    let (project_url, rest) = url
        .split_once("/-/merge_requests/")
        .ok_or("give the number of the merge request (42 or !42) or its link")?;
    let iid: u64 = rest
        .split('/')
        .next()
        .and_then(|number| number.parse().ok())
        .ok_or("no merge request number in the link")?;
    let remote = remote::parse(project_url).ok_or("the link is not a merge request's")?;
    let project = instances::find(instances, &remote)
        .ok_or_else(|| format!("{} is not a GitLab named in the plugin's settings", remote.host))?;
    Ok(Located { base: project.instance.url.clone(), project: project.path, iid })
}

impl Review {
    pub fn session(&self, thread: &str) -> Option<&Session> {
        self.sessions.get(thread).filter(|session| session.open)
    }

    /// The panel of the review of `thread`.
    pub fn render(&self, thread: &str, env: &Env<'_>) -> Option<Node> {
        let session = self.session(thread)?;
        let local = env.context.zip(session.mr.as_ref()).is_some_and(|(context, mr)| {
            context.branch == mr.source_branch
                && context.project == session.project
                && context.instance == session.base
        });
        Some(panel::render(thread, session, local))
    }

    /// A node of the review's panel was activated.
    pub fn action(
        &mut self,
        host: &mut dyn Host,
        thread: &str,
        env: &Env<'_>,
        action: &str,
        value: Option<&str>,
    ) {
        self.secrets = env.instances.iter().map(|i| (i.url.clone(), i.secret.clone())).collect();
        let name = action.strip_prefix(ACTION).unwrap_or(action);
        let value = value.unwrap_or("");
        if let Some(session) = self.sessions.get_mut(thread) {
            session.notice = None;
        }
        match name {
            "open" => match value.parse::<u64>() {
                Ok(iid) => self.open_iid(host, thread, env, iid),
                Err(_) => self.notice(thread, Tone::Warning, "No such merge request."),
            },
            "open-input" => match locate(value, env.context, env.instances) {
                Ok(found) => self.open(host, thread, found),
                Err(error) => self.notice_or_new(thread, env, error),
            },
            "close" => {
                if let Some(session) = self.sessions.get_mut(thread) {
                    session.open = false;
                }
            }
            "refresh" => {
                if self.sessions.get(thread).is_some_and(|s| s.publishing.is_none()) {
                    self.load(host, thread, true);
                }
            }
            "tab" => {
                if let Some(session) = self.sessions.get_mut(thread) {
                    session.tab = match value {
                        "discussions" => Tab::Discussions,
                        "drafts" => Tab::Drafts,
                        _ => Tab::Files,
                    };
                    session.confirm = None;
                }
            }
            "file" => {
                if let Some(session) = self.sessions.get_mut(thread) {
                    session.file = value
                        .parse()
                        .ok()
                        .filter(|n| session.files.as_ref().is_some_and(|files| *n < files.len()));
                }
            }
            "file-close" => {
                if let Some(session) = self.sessions.get_mut(thread) {
                    session.file = None;
                }
            }
            "line" => self.add_line_draft(host, thread, value),
            "general" => self.add_draft(host, thread, Kind::General, value),
            "draft-del" => self.delete_draft(host, thread, value),
            "as-general" => self.draft_as_general(host, thread, value),
            "confirm" => self.ask_confirmation(thread),
            "cancel" => {
                if let Some(session) = self.sessions.get_mut(thread)
                    && session.publishing.is_none()
                {
                    session.confirm = None;
                }
            }
            "publish" => self.publish(host, thread, value),
            "agent-file" => self.agent_file(host, thread, env, value),
            "agent-discussion" => self.agent_discussions(host, thread, env, Some(value)),
            "agent-open" => self.agent_discussions(host, thread, env, None),
            other => {
                if let Some(discussion) = other.strip_prefix("reply:") {
                    let about = self.reply_about(thread, discussion);
                    match about {
                        Some(about) => self.add_draft(
                            host,
                            thread,
                            Kind::Reply { discussion: discussion.to_owned(), about },
                            value,
                        ),
                        None => {
                            self.notice(thread, Tone::Warning, "That discussion is gone: refresh.")
                        }
                    }
                }
            }
        }
        host.redraw(thread);
    }

    fn notice(&mut self, thread: &str, tone: Tone, text: impl Into<String>) {
        if let Some(session) = self.sessions.get_mut(thread) {
            session.notice = Some((tone, text.into()));
        }
    }

    /// An error with no review open to show it in is shown in a session of its own
    /// that has nothing but the error.
    fn notice_or_new(&mut self, thread: &str, env: &Env<'_>, error: String) {
        if self.sessions.contains_key(thread) {
            return self.notice(thread, Tone::Warning, error);
        }
        let (base, project) =
            env.context.map(|c| (c.instance.clone(), c.project.clone())).unwrap_or_default();
        let mut session = Session::new(base, project, 0);
        session.error = Some(error);
        self.sessions.insert(thread.to_owned(), session);
    }

    fn open_iid(&mut self, host: &mut dyn Host, thread: &str, env: &Env<'_>, iid: u64) {
        match env.context {
            Some(context) => self.open(
                host,
                thread,
                Located { base: context.instance.clone(), project: context.project.clone(), iid },
            ),
            None => {
                self.notice_or_new(thread, env, "The thread's project is not known yet.".into())
            }
        }
    }

    fn open(&mut self, host: &mut dyn Host, thread: &str, found: Located) {
        let keep = self
            .sessions
            .get(thread)
            .is_some_and(|s| s.same(&found.base, &found.project, found.iid));
        if keep {
            if let Some(session) = self.sessions.get_mut(thread) {
                session.open = true;
            }
        } else {
            let mut session = Session::new(found.base.clone(), found.project.clone(), found.iid);
            self.read_saved(host, thread);
            if let Some(saved) = self.saved.get(thread).and_then(|list| {
                list.iter().find(|s| s.same(&found.base, &found.project, found.iid))
            }) {
                session.drafts = saved.drafts.clone();
                session.next_id = saved.next_id;
            }
            self.sessions.insert(thread.to_owned(), session);
        }
        self.load(host, thread, true);
    }

    fn read_saved(&mut self, host: &dyn Host, thread: &str) {
        if self.saved.contains_key(thread) {
            return;
        }
        let list = host
            .read(&format!("{KV_KEY}{thread}"))
            .and_then(|bytes| serde_json::from_slice::<Vec<Saved>>(&bytes).ok())
            .unwrap_or_default();
        self.saved.insert(thread.to_owned(), list);
    }

    fn save(&mut self, host: &dyn Host, thread: &str) {
        self.read_saved(host, thread);
        let Some(session) = self.sessions.get(thread) else { return };
        let list = self.saved.entry(thread.to_owned()).or_default();
        list.retain(|saved| !saved.same(&session.base, &session.project, session.iid));
        if !session.drafts.is_empty() {
            list.push(Saved {
                base: session.base.clone(),
                project: session.project.clone(),
                iid: session.iid,
                next_id: session.next_id,
                drafts: session.drafts.clone(),
            });
        }
        if list.len() > MAX_SAVED {
            list.remove(0);
        }
        let key = format!("{KV_KEY}{thread}");
        match list.is_empty() {
            true => host.write(&key, None),
            false => match serde_json::to_vec(&*list) {
                Ok(bytes) => host.write(&key, Some(&bytes)),
                Err(error) => {
                    qcc_plugin_sdk::prelude::log::warn(format!("cannot keep drafts: {error}"))
                }
            },
        }
    }

    // Reading.

    /// Ask for everything the review shows. `scope` also asks what the token may do.
    fn load(&mut self, host: &mut dyn Host, thread: &str, scope: bool) {
        let Some(session) = self.sessions.get_mut(thread) else { return };
        session.generation += 1;
        session.pending = 0;
        session.error = None;
        let (base, project, iid) = (session.base.clone(), session.project.clone(), session.iid);
        let mut asks = vec![
            (Step::Mr, api::detail_url(&base, &project, iid)),
            (Step::Files(1), api::files_url(&base, &project, iid, 1)),
            (Step::Discussions(1), api::discussions_url(&base, &project, iid, 1)),
        ];
        if session.viewer.is_none() {
            asks.push((Step::Viewer, format!("{base}/api/v4/user")));
        }
        if scope && session.can_write.is_none() {
            asks.push((Step::Scope, api::token_url(&base)));
        }
        for (step, url) in asks {
            self.get(host, thread, step, url);
        }
    }

    fn token_for(&self, host: &dyn Host, thread: &str) -> Result<(String, String), String> {
        let session = self.sessions.get(thread).ok_or("no review is open")?;
        let secret = self
            .secrets
            .get(&session.base)
            .cloned()
            .ok_or_else(|| format!("{} is not named in the plugin's settings", session.base))?;
        match host.token(&secret, thread) {
            Ok(Some(token)) => Ok((token, secret)),
            Ok(None) => Err(format!(
                "No token: store one as the secret {secret} (qcc secret set {secret} --global)."
            )),
            Err(error) => Err(format!("Cannot read the secret {secret}: {error}")),
        }
    }

    fn request(
        &self,
        host: &dyn Host,
        thread: &str,
        method: &str,
        url: String,
        body: Option<&serde_json::Value>,
    ) -> Result<Request, String> {
        let (token, _) = self.token_for(host, thread)?;
        let mut headers = client::auth(&token);
        headers.push(("Accept".into(), "application/json".into()));
        if body.is_some() {
            headers.push(("Content-Type".into(), "application/json".into()));
        }
        Ok(Request {
            method: method.into(),
            url,
            headers,
            body: body.map(|body| body.to_string().into_bytes()),
            timeout_ms: Some(REQUEST_TIMEOUT_MS),
        })
    }

    /// One request of a look; its answer is counted in `pending`.
    fn get(&mut self, host: &mut dyn Host, thread: &str, step: Step, url: String) {
        let sent =
            self.request(host, thread, "GET", url, None).and_then(|request| host.send(request));
        let Some(session) = self.sessions.get_mut(thread) else { return };
        match sent {
            Ok(id) => {
                session.pending += 1;
                let generation = session.generation;
                self.requests.insert(id, Run { thread: thread.to_owned(), generation, step });
            }
            Err(error) => {
                if matches!(step, Step::Mr | Step::Files(_) | Step::Discussions(_)) {
                    session.error = Some(error);
                }
            }
        }
    }

    /// An answer to a request of the review; `None` when it was, the response back
    /// when it is not the review's.
    pub fn on_http_response(
        &mut self,
        host: &mut dyn Host,
        response: HttpResponse,
    ) -> Option<HttpResponse> {
        let Some(run) = self.requests.remove(&response.request) else { return Some(response) };
        let thread = run.thread.clone();
        let current = self.sessions.get(&thread).is_some_and(|s| s.generation == run.generation);
        if current {
            self.answered(host, run, response.answer);
        }
        host.redraw(&thread);
        None
    }

    fn answered(
        &mut self,
        host: &mut dyn Host,
        run: Run,
        answer: Result<qcc_plugin_sdk::types::HttpReply, String>,
    ) {
        let thread = run.thread.as_str();
        let reading = !matches!(run.step, Step::Post(_) | Step::Recheck);
        if reading && let Some(session) = self.sessions.get_mut(thread) {
            session.pending = session.pending.saturating_sub(1);
        }
        let reply = match answer {
            Ok(reply) => reply,
            Err(error) => {
                return self.failed(
                    host,
                    thread,
                    run.step,
                    format!("GitLab did not answer: {error}"),
                );
            }
        };
        let ok = (200..300).contains(&reply.status);
        if !ok {
            if run.step == Step::Files(1) && reply.status == 404 {
                let Some(s) = self.sessions.get(thread) else { return };
                let url = api::changes_url(&s.base, &s.project, s.iid);
                return self.get(host, thread, Step::Changes, url);
            }
            let message = match run.step {
                Step::Post(_) => client::write_error_message(reply.status, &reply.body),
                _ => client::error_message(reply.status, &reply.body),
            };
            return self.failed(host, thread, run.step, message);
        }
        let next_page = next_page(&reply.headers);
        let Some(session) = self.sessions.get_mut(thread) else { return };
        let (base, project, iid) = (session.base.clone(), session.project.clone(), session.iid);
        let mut more = None;
        match run.step {
            Step::Mr => match api::parse_mr(&reply.body) {
                Ok(mr) => session.mr = Some(mr),
                Err(error) => session.error = Some(error),
            },
            Step::Recheck => return self.rechecked(host, thread, &reply.body),
            Step::Files(page) => match api::parse_files(&reply.body) {
                Ok(mut files) => {
                    if page > 1
                        && let Some(have) = session.files.as_mut()
                    {
                        have.append(&mut files);
                    } else {
                        session.files = Some(files);
                    }
                    if let Some(next) = next_page.filter(|n| *n <= api::MAX_PAGES) {
                        more =
                            Some((Step::Files(next), api::files_url(&base, &project, iid, next)));
                    }
                }
                Err(error) => session.error = Some(error),
            },
            Step::Changes => match api::parse_files(&reply.body) {
                Ok(files) => session.files = Some(files),
                Err(error) => session.error = Some(error),
            },
            Step::Discussions(page) => match api::parse_discussions(&reply.body) {
                Ok(mut list) => {
                    if page > 1
                        && let Some(have) = session.discussions.as_mut()
                    {
                        have.append(&mut list);
                    } else {
                        session.discussions = Some(list);
                    }
                    if let Some(next) = next_page.filter(|n| *n <= api::MAX_PAGES) {
                        more = Some((
                            Step::Discussions(next),
                            api::discussions_url(&base, &project, iid, next),
                        ));
                    }
                }
                Err(error) => session.error = Some(error),
            },
            Step::Scope => session.can_write = api::can_write(&reply.body),
            Step::Viewer => {
                session.viewer = serde_json::from_slice::<serde_json::Value>(&reply.body)
                    .ok()
                    .and_then(|user| user["username"].as_str().map(str::to_owned));
            }
            Step::Post(id) => return self.posted(host, thread, id),
        }
        if let Some((step, url)) = more {
            self.get(host, thread, step, url);
        }
        self.maybe_loaded(host, thread);
    }

    fn failed(&mut self, host: &mut dyn Host, thread: &str, step: Step, message: String) {
        match step {
            Step::Post(id) => {
                let left = self.sessions.get(thread).map_or(0, |s| {
                    s.publishing.as_ref().map_or(0, |p| p.queue.len().saturating_sub(1))
                });
                if let Some(session) = self.sessions.get_mut(thread) {
                    session.publishing = None;
                    session.confirm = None;
                    session.tab = Tab::Drafts;
                    let what = session.draft(id).map(Draft::summary).unwrap_or_default();
                    session.notice = Some((
                        Tone::Danger,
                        format!(
                            "Not posted {what}: {message}. {left} other draft(s) were not sent; nothing was lost."
                        ),
                    ));
                }
                self.load(host, thread, false);
            }
            Step::Recheck => {
                if let Some(session) = self.sessions.get_mut(thread) {
                    session.publishing = None;
                    session.confirm = None;
                    session.notice = Some((
                        Tone::Danger,
                        format!("Could not check the merge request before posting: {message}"),
                    ));
                }
            }
            Step::Mr | Step::Files(_) | Step::Changes | Step::Discussions(_) => {
                if let Some(session) = self.sessions.get_mut(thread) {
                    session.error = Some(message);
                }
                self.maybe_loaded(host, thread);
            }
            // Only nice to know: the review works without them.
            Step::Scope | Step::Viewer => self.maybe_loaded(host, thread),
        }
    }

    /// Every answer of a look is in: the drafts follow the code.
    fn maybe_loaded(&mut self, host: &mut dyn Host, thread: &str) {
        let Some(session) = self.sessions.get_mut(thread) else { return };
        if session.pending > 0 {
            return;
        }
        session.fetched = Some(Instant::now());
        if session.error.is_none()
            && let (Some(mr), Some(files)) = (&session.mr, &session.files)
        {
            let moved = draft::reanchor(&mut session.drafts, mr, files);
            if moved > 0 {
                session.notice = Some((
                    Tone::Warning,
                    format!(
                        "The merge request has new commits: {moved} draft(s) were placed on their lines again; those whose line is gone are marked outdated."
                    ),
                ));
                session.confirm = None;
            }
        }
        if session.file.is_some_and(|n| session.files.as_ref().is_none_or(|f| n >= f.len())) {
            session.file = None;
        }
        self.save(host, thread);
    }

    // Drafts.

    fn add_draft(&mut self, host: &mut dyn Host, thread: &str, kind: Kind, text: &str) {
        let text = text.trim();
        let Some(session) = self.sessions.get_mut(thread) else { return };
        if session.publishing.is_some() {
            return;
        }
        if text.is_empty() {
            session.notice = Some((Tone::Warning, "Write the comment first.".into()));
            return;
        }
        if text.chars().count() > MAX_DRAFT_CHARS {
            session.notice = Some((Tone::Warning, "That comment is too long.".into()));
            return;
        }
        let id = session.next_id;
        session.next_id += 1;
        let head = session.mr.as_ref().and_then(|mr| mr.head()).map(str::to_owned);
        session.drafts.push(Draft { id, kind, text: text.to_owned(), head, outdated: false });
        session.confirm = None;
        session.notice = Some((
            Tone::Muted,
            "Added to the drafts. Nothing is posted to GitLab until you confirm it.".into(),
        ));
        self.save(host, thread);
    }

    fn add_line_draft(&mut self, host: &mut dyn Host, thread: &str, form: &str) {
        let fields: HashMap<String, String> = serde_json::from_str(form).unwrap_or_default();
        let field = |name: &str| fields.get(name).map(|v| v.trim().to_owned()).unwrap_or_default();
        let Some(session) = self.sessions.get(thread) else { return };
        let Some(file) = session.file.and_then(|n| session.files.as_ref()?.get(n)) else {
            return self.notice(thread, Tone::Warning, "Pick a file first.");
        };
        let side = if field("side") == "old" { Side::Old } else { Side::New };
        let Ok(number) = field("line").trim_start_matches(['L', 'l']).parse::<u32>() else {
            return self.notice(
                thread,
                Tone::Warning,
                "Give the line number, as in the diff's columns.",
            );
        };
        let Some(line) = diff::find(&file.rows, side, number) else {
            let say = format!(
                "{} has no {} line {number} in the diff: GitLab takes comments only on changed lines and the lines around them.",
                file.path(),
                side.label()
            );
            return self.notice(thread, Tone::Warning, say);
        };
        if session.mr.as_ref().is_none_or(|mr| mr.refs.is_none()) {
            return self.notice(thread, Tone::Warning, "GitLab has not worked out the diff of this merge request yet: refresh in a moment.");
        }
        let target = LineTarget {
            old_path: file.old_path.clone(),
            new_path: file.new_path.clone(),
            side,
            old_line: line.old,
            new_line: line.new,
            quote: line.text.clone(),
        };
        self.add_draft(host, thread, Kind::Line(target), &field("text"));
    }

    fn delete_draft(&mut self, host: &mut dyn Host, thread: &str, value: &str) {
        let Some(session) = self.sessions.get_mut(thread) else { return };
        if session.publishing.is_some() {
            return;
        }
        if let Ok(id) = value.parse::<u32>() {
            session.drafts.retain(|d| d.id != id);
            session.confirm = None;
        }
        self.save(host, thread);
    }

    fn draft_as_general(&mut self, host: &mut dyn Host, thread: &str, value: &str) {
        let Some(session) = self.sessions.get_mut(thread) else { return };
        let Ok(id) = value.parse::<u32>() else { return };
        if session.publishing.is_some() {
            return;
        }
        if let Some(draft) = session.drafts.iter_mut().find(|d| d.id == id)
            && let Kind::Line(target) = &draft.kind
        {
            draft.text = draft::adrift_text(target, &draft.text);
            draft.kind = Kind::General;
            draft.outdated = false;
        }
        session.confirm = None;
        self.save(host, thread);
    }

    fn reply_about(&self, thread: &str, discussion: &str) -> Option<String> {
        let found =
            self.sessions.get(thread)?.discussions.as_ref()?.iter().find(|d| d.id == discussion)?;
        let first = found.notes.first()?;
        let head: String = first.body.chars().take(40).collect();
        Some(format!("{}'s \"{}\"", first.author, head.replace('\n', " ")))
    }

    // Posting.

    fn ask_confirmation(&mut self, thread: &str) {
        let Some(session) = self.sessions.get_mut(thread) else { return };
        if session.publishing.is_some() || session.drafts.is_empty() {
            return;
        }
        session.confirm = Some(session.drafts.iter().map(|d| d.id).collect());
        session.tab = Tab::Drafts;
    }

    /// The user pressed "Post to GitLab" under the list `fingerprint` names.
    fn publish(&mut self, host: &mut dyn Host, thread: &str, fingerprint: &str) {
        let Some(session) = self.sessions.get_mut(thread) else { return };
        let Some(ids) = session.confirm.clone() else { return };
        if session.publishing.is_some() {
            return;
        }
        if panel::fingerprint(&ids) != fingerprint
            || ids.iter().any(|id| session.draft(*id).is_none())
        {
            session.confirm = None;
            session.notice = Some((
                Tone::Warning,
                "The drafts changed since you looked: check the list again.".into(),
            ));
            return;
        }
        if session.can_write == Some(false) || session.drafts.iter().any(|d| d.outdated) {
            return;
        }
        session.publishing = Some(Publishing { total: ids.len(), queue: ids, checked: false });
        let (base, project, iid) = (session.base.clone(), session.project.clone(), session.iid);
        let sent = self
            .request(host, thread, "GET", api::detail_url(&base, &project, iid), None)
            .and_then(|request| host.send(request));
        match sent {
            Ok(id) => {
                let generation = self.sessions.get(thread).map_or(0, |s| s.generation);
                self.requests
                    .insert(id, Run { thread: thread.to_owned(), generation, step: Step::Recheck });
            }
            Err(error) => self.failed(host, thread, Step::Recheck, error),
        }
    }

    /// The merge request, read just before posting: has it moved since the user looked?
    fn rechecked(&mut self, host: &mut dyn Host, thread: &str, body: &[u8]) {
        let fresh = api::parse_mr(body);
        let Some(session) = self.sessions.get_mut(thread) else { return };
        let moved = match (&fresh, session.mr.as_ref().and_then(|mr| mr.head())) {
            (Ok(fresh), Some(seen)) => fresh.head() != Some(seen) || !fresh.is_open(),
            (Err(_), _) => true,
            (_, None) => true,
        };
        if moved {
            let why = match &fresh {
                Ok(fresh) if !fresh.is_open() => {
                    format!("The merge request is {} now.", fresh.state)
                }
                Ok(_) => "The merge request has new commits since you looked.".to_owned(),
                Err(error) => format!("Could not read the merge request: {error}"),
            };
            session.publishing = None;
            session.confirm = None;
            session.tab = Tab::Drafts;
            session.notice = Some((
                Tone::Warning,
                format!(
                    "{why} Nothing was posted: the review is refreshed, check the drafts and post again."
                ),
            ));
            return self.load(host, thread, false);
        }
        if let Some(publishing) = session.publishing.as_mut() {
            publishing.checked = true;
        }
        self.post_next(host, thread);
    }

    fn post_next(&mut self, host: &mut dyn Host, thread: &str) {
        let Some(session) = self.sessions.get_mut(thread) else { return };
        let Some(next) = session.publishing.as_ref().and_then(|p| p.queue.first().copied()) else {
            session.publishing = None;
            session.confirm = None;
            session.notice = Some((Tone::Success, "Posted to GitLab.".into()));
            return self.load(host, thread, false);
        };
        let (base, project, iid) = (session.base.clone(), session.project.clone(), session.iid);
        let Some(draft) = session.draft(next).cloned() else {
            if let Some(p) = session.publishing.as_mut() {
                p.queue.remove(0);
            }
            return self.post_next(host, thread);
        };
        let built = match (&draft.kind, session.mr.as_ref().and_then(|mr| mr.refs.as_ref())) {
            (Kind::General, _) => {
                Ok((api::post_discussion_url(&base, &project, iid), api::text_body(&draft.text)))
            }
            (Kind::Reply { discussion, .. }, _) => Ok((
                api::post_reply_url(&base, &project, iid, discussion),
                api::text_body(&draft.text),
            )),
            (Kind::Line(target), Some(refs))
                if draft.head.as_deref() == Some(refs.head.as_str()) && !draft.outdated =>
            {
                Ok((
                    api::post_discussion_url(&base, &project, iid),
                    api::line_body(&draft.text, refs, target),
                ))
            }
            (Kind::Line(_), _) => Err("its line is not placed on the current version".to_owned()),
        };
        let sent = built.and_then(|(url, body)| {
            self.request(host, thread, "POST", url, Some(&body))
                .and_then(|request| host.send(request))
        });
        match sent {
            Ok(id) => {
                let generation = self.sessions.get(thread).map_or(0, |s| s.generation);
                self.requests.insert(
                    id,
                    Run { thread: thread.to_owned(), generation, step: Step::Post(next) },
                );
            }
            Err(error) => self.failed(host, thread, Step::Post(next), error),
        }
    }

    fn posted(&mut self, host: &mut dyn Host, thread: &str, id: u32) {
        if let Some(session) = self.sessions.get_mut(thread) {
            session.drafts.retain(|d| d.id != id);
            if let Some(p) = session.publishing.as_mut() {
                p.queue.retain(|queued| *queued != id);
            }
        }
        self.save(host, thread);
        self.post_next(host, thread);
    }

    // The agent.

    fn subject_parts(&self, thread: &str, env: &Env<'_>) -> Option<(Mr, String, String, bool)> {
        let session = self.sessions.get(thread)?;
        let mr = session.mr.clone()?;
        let local = env.context.is_some_and(|c| {
            c.branch == mr.source_branch
                && c.project == session.project
                && c.instance == session.base
        });
        let server =
            session.base.split_once("://").map_or(session.base.as_str(), |(_, h)| h).to_owned();
        Some((mr, session.project.clone(), server, local))
    }

    fn tell(&mut self, host: &mut dyn Host, thread: &str, text: String, what: &str) {
        match host.tell_agent(thread, &text) {
            Ok(()) => self.notice(thread, Tone::Success, format!("Sent {what} to the agent.")),
            Err(error) => self.notice(
                thread,
                Tone::Danger,
                format!("Could not send it to the agent: {error}"),
            ),
        }
    }

    fn agent_file(&mut self, host: &mut dyn Host, thread: &str, env: &Env<'_>, value: &str) {
        let Some((mr, project, server, local)) = self.subject_parts(thread, env) else {
            return self.notice(thread, Tone::Warning, "The merge request has not loaded yet.");
        };
        let session = &self.sessions[thread];
        let Some(file) = value.parse::<usize>().ok().and_then(|n| session.files.as_ref()?.get(n))
        else {
            return;
        };
        let on_it: Vec<&Discussion> = session
            .discussions
            .iter()
            .flatten()
            .filter(|d| d.position.as_ref().and_then(|p| p.path()) == Some(file.path()))
            .collect();
        let subject = message::Subject { mr: &mr, project: &project, server: &server, local };
        let text = message::file(&subject, file, &on_it);
        let name = file.path().to_owned();
        self.tell(host, thread, text, &format!("{name} with its discussions"));
    }

    /// One discussion, or with `None` every unresolved one.
    fn agent_discussions(
        &mut self,
        host: &mut dyn Host,
        thread: &str,
        env: &Env<'_>,
        id: Option<&str>,
    ) {
        let Some((mr, project, server, local)) = self.subject_parts(thread, env) else {
            return self.notice(thread, Tone::Warning, "The merge request has not loaded yet.");
        };
        let session = &self.sessions[thread];
        let list: Vec<&Discussion> = session
            .discussions
            .iter()
            .flatten()
            .filter(|d| match id {
                Some(id) => d.id == id,
                None => d.is_open(),
            })
            .collect();
        if list.is_empty() {
            return self.notice(thread, Tone::Muted, "There is nothing unresolved to send.");
        }
        let subject = message::Subject { mr: &mr, project: &project, server: &server, local };
        let text = message::discussions(&subject, &list);
        let what = if list.len() == 1 {
            "the discussion".to_owned()
        } else {
            format!("{} discussions", list.len())
        };
        self.tell(host, thread, text, &what);
    }
}

/// The page after this one, from `x-next-page`.
fn next_page(headers: &[(String, String)]) -> Option<u32> {
    qcc_forge::tracker::header(headers, "x-next-page")?.trim().parse().ok()
}

#[cfg(test)]
mod tests;
