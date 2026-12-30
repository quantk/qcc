//! The merge requests that wait for the user, for the app's list of reviews, and all
//! there is to know of one before it is opened.
//!
//! Nothing here belongs to a thread, so each server is asked with the global secret of
//! its instance. One question of the app is a [`Job`]: many requests, sent a few at a
//! time, and answered when the last of them is in or the time is up. What a server did
//! not say is left out or taken from the last answer, never made up, and a server that
//! fails says so beside the others' merge requests. One that refused the token is not
//! asked for a list again until something changed or the user asks.
//!
//! - [`api`]: the requests and their answers;
//! - [`standing`]: whose move a merge request is.

mod api;
mod standing;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

use qcc_forge::{Instance, Tracker, remote, tracker};
use qcc_plugin_sdk::http::{self, Request};
use qcc_plugin_sdk::prelude::*;

use crate::client::{self, FORGE};
use crate::merge_requests::{MergeRequests, api as requests};
use crate::review::{self, api as review_api};
use api::{Extras, MergeRequest, Talk};
pub use api::{graphql_url, time};
use standing::{Discussion, Reading};

/// The panels beside the threads need some of the 16 a plugin may have.
const MAX_IN_FLIGHT: usize = 10;
const REQUEST_TIMEOUT_MS: u64 = 20_000;
/// The app waits a little longer than this.
const DEADLINE_MS: u64 = 45_000;
/// An answer this fresh is given again without asking the servers.
const FRESH: Duration = Duration::from_secs(60);
/// Gitaly runs `git diff --find-renames=30%`, where git itself takes 50%.
const RENAME_SIMILARITY: u32 = 30;
/// Repositories whose open merge requests are listed at once.
const MAX_REPOSITORIES: usize = 40;

#[derive(Default)]
pub struct Inbox {
    jobs: HashMap<u64, Job>,
    last_job: u64,
    queue: VecDeque<(Call, Request)>,
    calls: HashMap<u64, Call>,
    /// Timer to job.
    deadlines: HashMap<u64, u64>,
    /// The last answers, by what was asked.
    lists: HashMap<Scope, (Instant, ReviewList)>,
    /// What the discussions of a merge request said, by its id: good until it changes.
    readings: HashMap<String, Known>,
    /// Where each project is cloned from, by its URL: servers hardly ever change that.
    addresses: HashMap<String, Vec<String>>,
    /// Fields each server does not know, by its URL.
    lacking: HashMap<String, Vec<&'static str>>,
}

/// The repositories asked about, or `None` for what involves the user.
type Scope = Option<Vec<String>>;

struct Known {
    me: String,
    updated_at: u64,
    /// GitLab does not always count a push as an update.
    head: Option<String>,
    talk: Option<Talk>,
    /// Whether `me` approves of it: that is no update for GitLab either.
    approved: Option<bool>,
    /// Read when the head and the approval were already known. GitLab writes its notes of
    /// new commits and of approvals a moment after them, so the first reading may lack them.
    settled: bool,
    reading: Reading,
}

impl Known {
    fn is_of(&self, request: &MergeRequest, me: &str) -> bool {
        self.settled
            && self.me == me
            && self.updated_at == request.updated_at
            && self.head == request.head
    }
}

/// Which request of which job.
struct Call {
    job: u64,
    server: usize,
    step: Step,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    User,
    List(Listing),
    /// By the place in [`Server::items`].
    Reviewers(usize),
    Discussions(usize, u32),
    /// The items from the first place up to the second.
    Extras(usize, usize),
    One,
    Approvals,
    Files(u32),
    /// The files of a server that has no pages of them.
    AllFiles,
    /// Where the project of the only item is cloned from.
    Addresses,
    /// How merge requests of this project stand.
    States(String, Vec<u64>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Listing {
    ToReview,
    Authored,
    Repository(String),
}

impl Listing {
    /// Whether `review` would be in it.
    fn has(&self, review: &ReviewSummary) -> bool {
        match self {
            Self::ToReview => review.standing != ReviewStanding::Mine,
            Self::Authored => review.standing == ReviewStanding::Mine,
            Self::Repository(path) => review.repository.eq_ignore_ascii_case(path),
        }
    }
}

struct Job {
    pending: usize,
    deadline: Option<u64>,
    servers: Vec<Server>,
    asked: Asked,
}

enum Asked {
    List {
        scope: Scope,
        /// The user wants the servers asked, also those that refused the token.
        fresh: bool,
    },
    One(Box<One>),
    States(Vec<(String, ReviewState)>),
}

/// What only the request for one merge request brings.
#[derive(Default)]
struct One {
    approvals: Option<requests::Approvals>,
    files: Vec<review_api::File>,
    files_cut: bool,
    addresses: Vec<String>,
    failure: Option<String>,
}

struct Server {
    instance: Instance,
    /// Kept only while the job runs, never shown or logged.
    token: String,
    me: Option<String>,
    listings: Vec<Listing>,
    items: Vec<Item>,
    problem: Option<ReviewProblem>,
    /// Lists that did not come.
    lost: Vec<Listing>,
    /// Repositories the token does not see.
    unseen: Vec<String>,
    cut: bool,
    /// Fields it does not know.
    lacking: Vec<&'static str>,
}

#[derive(Default)]
struct Item {
    request: Option<MergeRequest>,
    reviewers: Option<Vec<u8>>,
    discussions: Vec<Discussion>,
    /// Its reviewers or discussions did not come.
    unread: bool,
    reading: Option<Reading>,
    /// `None` while the server has not said.
    extras: Option<Extras>,
}

fn empty() -> ReviewList {
    ReviewList { servers: Vec::new(), reviews: Vec::new() }
}

fn problem(kind: ReviewProblemKind, message: impl Into<String>) -> ReviewProblem {
    ReviewProblem { kind, message: message.into() }
}

fn refusal(instance: &Instance, said: &str) -> ReviewProblem {
    problem(ReviewProblemKind::Setup, format!("{}: {said}", instance.host))
}

/// The user has to do something about these; anything else may pass by itself.
fn kind_of(status: u16) -> ReviewProblemKind {
    if matches!(status, 401 | 403) { ReviewProblemKind::Setup } else { ReviewProblemKind::Trouble }
}

pub fn token_of(instance: &Instance) -> Result<String, ReviewProblem> {
    match secrets::get(&instance.secret, None) {
        Ok(Some(token)) => Ok(token),
        Ok(None) => Err(problem(
            ReviewProblemKind::Setup,
            format!(
                "No token for {}. Store one {} as the global secret {}.",
                instance.host, FORGE.token_kind, instance.secret
            ),
        )),
        Err(error) => Err(problem(
            ReviewProblemKind::Trouble,
            format!("Cannot read the secret {}: {error}", instance.secret),
        )),
    }
}

/// `https://gitlab.example.com/group/project!128`.
fn id_of(instance: &Instance, project: &str, iid: u64) -> String {
    format!("{}/{project}!{iid}", instance.url)
}

pub fn by_id<'a>(instances: &'a [Instance], id: &'a str) -> Option<(&'a Instance, &'a str, u64)> {
    let (project_url, iid) = id.rsplit_once('!')?;
    let iid = iid.parse().ok()?;
    instances.iter().find_map(|instance| {
        let project = project_url.strip_prefix(&instance.url)?.strip_prefix('/')?;
        (!project.is_empty()).then_some((instance, project, iid))
    })
}

/// The projects of `instance` among repositories named by the keys of their remotes.
fn projects_on(instance: &Instance, keys: &[String]) -> Vec<String> {
    let prefix = format!("{}/", instance.prefix.to_lowercase());
    let mut projects: Vec<String> = keys
        .iter()
        .filter_map(|key| key.strip_prefix(&instance.host)?.strip_prefix('/'))
        .map(|path| match path.strip_prefix(&prefix) {
            Some(rest) if !instance.prefix.is_empty() => rest.to_owned(),
            _ => path.to_owned(),
        })
        .collect();
    projects.sort();
    projects.dedup();
    projects
}

/// Every key a remote of `project` may have: over https a server under a path has that
/// path in its remotes, over ssh it does not.
fn remote_keys(instance: &Instance, project: &str) -> Vec<String> {
    let mut keys = vec![format!("{}/{project}", instance.host).to_lowercase()];
    if !instance.prefix.is_empty() {
        keys.push(format!("{}/{}/{project}", instance.host, instance.prefix).to_lowercase());
    }
    keys
}

/// `addresses` that lead to `project`, as the server itself tells them: they say which
/// host serves git, which may be another one than the API's.
fn own_addresses(instance: &Instance, project: &str, addresses: Vec<String>) -> Vec<String> {
    let paths = [project.to_owned(), format!("{}/{project}", instance.prefix)];
    let is_own = |address: &String| {
        remote::parse(address)
            .is_some_and(|remote| paths.iter().any(|path| path.eq_ignore_ascii_case(&remote.path)))
    };
    addresses.into_iter().filter(is_own).collect()
}

/// The server as git would name it over plain http, if the user's settings say `http://`.
fn http_server(instance: &Instance) -> Option<String> {
    let server = instance.url.strip_prefix("http://")?;
    Some(server.split('/').next().unwrap_or(server).to_owned())
}

fn review_approvals(approvals: &requests::Approvals, me: Option<&str>) -> ReviewApprovals {
    let given = u32::try_from(approvals.approved_by.len()).unwrap_or(u32::MAX);
    let required = approvals.required.filter(|required| *required > 0);
    ReviewApprovals {
        given,
        required,
        // Two approvals are not enough when a rule waits for somebody else's.
        enough: match (required, approvals.left) {
            (Some(_), Some(left)) => left == 0,
            (Some(required), None) => given >= required,
            (None, _) => given > 0,
        },
        by_me: me.map(|me| approvals.approved_by.iter().any(|name| name == me)),
    }
}

impl Server {
    fn new(instance: Instance, listings: Vec<Listing>) -> Self {
        Self {
            instance,
            token: String::new(),
            me: None,
            listings,
            items: Vec::new(),
            problem: None,
            lost: Vec::new(),
            unseen: Vec::new(),
            cut: false,
            lacking: Vec::new(),
        }
    }

    /// The server as a whole cannot be asked, or a list of it did not come.
    fn fail(&mut self, step: &Step, problem: ReviewProblem) {
        match step {
            Step::User => self.lost.clone_from(&self.listings),
            Step::List(listing) => self.lost.push(listing.clone()),
            Step::Reviewers(at) | Step::Discussions(at, _) => self.items[*at].unread = true,
            Step::Extras(..) => return,
            Step::Addresses => return,
            Step::One | Step::Approvals | Step::Files(_) | Step::AllFiles | Step::States(..) => {}
        }
        self.problem.get_or_insert(problem);
    }

    fn url(&self, step: &Step) -> Option<String> {
        let base = &self.instance.url;
        let me = self.me.as_deref();
        let place = |at: &usize| {
            let request = self.items.get(*at)?.request.as_ref()?;
            Some((request.project.as_str(), request.iid))
        };
        Some(match step {
            Step::User => requests::user_url(base),
            Step::List(Listing::ToReview) => api::to_review_url(base, me?),
            Step::List(Listing::Authored) => api::authored_url(base, me?),
            Step::List(Listing::Repository(project)) => api::in_project_url(base, project),
            Step::Reviewers(at) => {
                let (project, iid) = place(at)?;
                api::reviewers_url(base, project, iid)
            }
            Step::Discussions(at, page) => {
                let (project, iid) = place(at)?;
                review_api::discussions_url(base, project, iid, *page)
            }
            Step::Extras(..) => api::graphql_url(base),
            Step::One => {
                let (project, iid) = place(&0)?;
                review_api::detail_url(base, project, iid)
            }
            Step::Approvals => {
                let (project, iid) = place(&0)?;
                requests::approvals_url(base, project, iid)
            }
            Step::Files(page) => {
                let (project, iid) = place(&0)?;
                review_api::files_url(base, project, iid, *page)
            }
            Step::AllFiles => {
                let (project, iid) = place(&0)?;
                review_api::changes_url(base, project, iid)
            }
            Step::Addresses => crate::client::project_url(base, place(&0)?.0),
            Step::States(project, iids) => api::states_url(base, project, iids),
        })
    }

    fn request(&self, step: &Step) -> Option<Request> {
        let url = self.url(step)?;
        let mut headers = vec![("Accept".to_owned(), "application/json".to_owned())];
        let mut request = Request {
            method: "GET".into(),
            url,
            headers: Vec::new(),
            body: None,
            timeout_ms: Some(REQUEST_TIMEOUT_MS),
        };
        if let Step::Extras(from, to) = step {
            let of = self.items[*from..*to].iter().filter_map(|item| item.request.as_ref());
            let of = of.map(|request| (request.project.as_str(), request.iid));
            let query = api::extras_query(of, &self.lacking);
            request.method = "POST".into();
            request.body = Some(query.to_string().into_bytes());
            headers.push(("Content-Type".into(), "application/json".into()));
            // The way GraphQL documents, unlike REST.
            headers.push(("Authorization".into(), format!("Bearer {}", self.token)));
        } else {
            headers.extend(client::auth(&self.token));
        }
        request.headers = headers;
        Some(request)
    }

    fn standing_of(&self, item: &Item, known: Option<&Known>) -> Option<Reading> {
        let request = item.request.as_ref()?;
        let me = self.me.as_deref()?;
        if request.author == me || !request.reviewers.iter().any(|name| name == me) {
            return None;
        }
        if item.unread {
            return known.map(|known| known.reading);
        }
        item.reading.or_else(|| {
            let attention = item
                .reviewers
                .as_deref()
                .and_then(|body| api::parse_reviewer(body, me).ok().flatten())
                .unwrap_or_default();
            Some(standing::read(me, &attention, &item.discussions))
        })
    }

    /// Whether the user approves of `item`, as far as the server said.
    fn approved(&self, item: &Item) -> Option<bool> {
        let approvals = item.extras.as_ref()?.approvals.as_ref()?;
        Some(approvals.approved_by.contains(self.me.as_ref()?))
    }

    fn summary(&self, item: &Item, reading: Option<Reading>) -> Option<ReviewSummary> {
        let request = item.request.as_ref()?;
        let extras = item.extras.as_ref();
        let me = self.me.as_deref();
        let standing = if me == Some(request.author.as_str()) {
            ReviewStanding::Mine
        } else if let Some(reading) = reading {
            reading.standing
        } else if request.reviewers.iter().any(|name| Some(name.as_str()) == me) {
            // Asked for, and no word on what became of it: better seen than missed.
            ReviewStanding::WaitingForMe
        } else {
            ReviewStanding::Other
        };
        Some(ReviewSummary {
            id: id_of(&self.instance, &request.project, request.iid),
            server: self.instance.url.clone(),
            label: format!("!{}", request.iid),
            title: request.title.clone(),
            url: request.url.clone(),
            repository: request.project.clone(),
            author: request.author.clone(),
            draft: request.draft,
            standing,
            asked_at: reading.and_then(|reading| reading.asked_at),
            updated_at: request.updated_at,
            checks: extras.map_or(request.checks, |extras| extras.checks),
            approvals: extras
                .and_then(|extras| extras.approvals.as_ref())
                .map(|approvals| review_approvals(approvals, me)),
            additions: extras.and_then(|extras| extras.additions),
            deletions: extras.and_then(|extras| extras.deletions),
            new_commits: reading.and_then(|reading| reading.new_commits).filter(|count| *count > 0),
            answers: reading.and_then(|reading| reading.answers),
            verdict: reading.and_then(|reading| reading.verdict),
            discussed: Some(format!(
                "{} {} {:?}",
                request.updated_at,
                request.head.as_deref().unwrap_or_default(),
                extras.map(|extras| extras.talk),
            )),
        })
    }

    fn note(&self) -> Option<String> {
        let mut notes = Vec::new();
        if self.cut {
            notes.push(format!(
                "Only the {} latest changed merge requests of a list are shown.",
                api::PER_PAGE
            ));
        }
        if !self.unseen.is_empty() {
            notes.push(format!("The token does not see {}.", self.unseen.join(", ")));
        }
        (!notes.is_empty()).then(|| notes.join(" "))
    }
}

impl Inbox {
    pub fn info() -> ReviewSourceInfo {
        ReviewSourceInfo {
            name: "GitLab".into(),
            mark: "GL".into(),
            noun: "merge request".into(),
            submits: true,
            approves: true,
            discusses: true,
        }
    }

    pub fn list(
        &mut self,
        panel: &mut Tracker<MergeRequests>,
        query: ReviewQuery,
    ) -> Result<Reply<ReviewList>, String> {
        let instances = panel
            .instances()
            .map_err(|error| format!("The instances setting is wrong: {error}"))?;
        let scope: Scope = match query.scope {
            ReviewScope::InvolvingMe => None,
            ReviewScope::InRepositories(keys) => Some(keys),
        };
        if !query.fresh
            && let Some((at, list)) = self.lists.get(&scope)
            && at.elapsed() < FRESH
            && list.servers.iter().all(|server| server.problem.is_none())
        {
            return Ok(Reply::Now(list.clone()));
        }
        let mut servers = Vec::new();
        for instance in instances {
            let listings = match &scope {
                None => vec![Listing::ToReview, Listing::Authored],
                Some(keys) => projects_on(&instance, keys)
                    .into_iter()
                    .take(MAX_REPOSITORIES)
                    .map(Listing::Repository)
                    .collect(),
            };
            if !listings.is_empty() {
                servers.push(Server::new(instance, listings));
            }
        }
        if servers.is_empty() {
            return Ok(Reply::Now(empty()));
        }
        let first = vec![Step::User; servers.len()].into_iter().enumerate().collect();
        let asked = Asked::List { scope, fresh: query.fresh };
        Ok(Reply::Later(self.begin(panel, servers, asked, first)))
    }

    pub fn get(
        &mut self,
        panel: &mut Tracker<MergeRequests>,
        id: &str,
    ) -> Result<Reply<ReviewDetail>, String> {
        let instances = panel
            .instances()
            .map_err(|error| format!("The instances setting is wrong: {error}"))?;
        let (instance, project, iid) = by_id(&instances, id)
            .ok_or_else(|| format!("{id} is on no GitLab named in the plugin's settings"))?;
        let mut server = Server::new(instance.clone(), Vec::new());
        // Only where to look, until the merge request itself comes.
        let place = api::parse_one(format!("{{\"iid\": {iid}}}").as_bytes(), project)?;
        server.items.push(Item { request: Some(place), ..Item::default() });
        let addresses = self.addresses.get(&format!("{}/{project}", instance.url)).cloned();
        let first = [
            Step::One,
            Step::User,
            Step::Approvals,
            Step::Reviewers(0),
            Step::Discussions(0, 1),
            Step::Files(1),
            Step::Extras(0, 1),
        ];
        let first = first.into_iter().chain(addresses.is_none().then_some(Step::Addresses));
        let first = first.map(|step| (0, step)).collect();
        let one = One { addresses: addresses.unwrap_or_default(), ..One::default() };
        Ok(Reply::Later(self.begin(panel, vec![server], Asked::One(Box::new(one)), first)))
    }

    /// The merge request a link points to, on whichever server it is; anything else is
    /// not GitLab's.
    pub fn find(instances: &[Instance], url: &str) -> Option<String> {
        let found = review::locate(url, None, instances).ok()?;
        let instance = instances.iter().find(|instance| instance.url == found.base)?;
        Some(id_of(instance, &found.project, found.iid))
    }

    /// One request per project, however many of its merge requests are asked about.
    pub fn states(
        &mut self,
        panel: &mut Tracker<MergeRequests>,
        ids: &[String],
    ) -> Result<Reply<Vec<(String, ReviewState)>>, String> {
        let instances = panel
            .instances()
            .map_err(|error| format!("The instances setting is wrong: {error}"))?;
        let mut servers = Vec::new();
        let mut first = Vec::new();
        for instance in &instances {
            let mut projects: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
            for id in ids {
                if let Some((of, project, iid)) = by_id(&instances, id)
                    && of.url == instance.url
                {
                    projects.entry(project).or_default().push(iid);
                }
            }
            for (project, iids) in &projects {
                for iids in iids.chunks(api::STATES_AT_ONCE) {
                    first.push((servers.len(), Step::States((*project).to_owned(), iids.to_vec())));
                }
            }
            if !projects.is_empty() {
                servers.push(Server::new(instance.clone(), Vec::new()));
            }
        }
        if servers.is_empty() {
            return Ok(Reply::Now(Vec::new()));
        }
        Ok(Reply::Later(self.begin(panel, servers, Asked::States(Vec::new()), first)))
    }

    pub fn forget(&mut self) {
        self.addresses.clear();
        self.lacking.clear();
        self.lists.clear();
        self.readings.clear();
    }

    fn begin(
        &mut self,
        panel: &mut Tracker<MergeRequests>,
        servers: Vec<Server>,
        asked: Asked,
        first: Vec<(usize, Step)>,
    ) -> u64 {
        self.last_job += 1;
        let id = self.last_job;
        let mut job = Job { pending: 0, deadline: None, servers, asked };
        let mut unasked = vec![false; job.servers.len()];
        for (at, server) in job.servers.iter_mut().enumerate() {
            server.lacking = self.lacking.get(&server.instance.url).cloned().unwrap_or_default();
            let token = token_of(&server.instance).and_then(|token| {
                let url = &server.instance.url;
                match job.asked {
                    Asked::List { fresh: true, .. } => panel.refusals.forget(url, &token),
                    Asked::List { fresh: false, .. } => {
                        if let Some(said) = panel.refusals.of(url, &token) {
                            return Err(refusal(&server.instance, said));
                        }
                    }
                    Asked::One(_) | Asked::States(_) => {}
                }
                Ok(token)
            });
            match token {
                Ok(token) => server.token = token,
                Err(problem) => {
                    server.fail(&Step::User, problem.clone());
                    if let Asked::One(one) = &mut job.asked {
                        one.failure = Some(problem.message);
                    }
                    unasked[at] = true;
                }
            }
        }
        job.deadline = timers::start(DEADLINE_MS).ok();
        if let Some(timer) = job.deadline {
            self.deadlines.insert(timer, id);
        }
        self.jobs.insert(id, job);
        for (server, step) in first {
            if !unasked[server] {
                self.ask(id, server, step);
            }
        }
        self.pump(panel);
        self.finish_if_done(id);
        id
    }

    fn ask(&mut self, id: u64, server: usize, step: Step) {
        let Some(job) = self.jobs.get_mut(&id) else { return };
        let Some(request) = job.servers[server].request(&step) else { return };
        job.pending += 1;
        self.queue.push_back((Call { job: id, server, step }, request));
    }

    /// Send what is queued, as far as allowed.
    fn pump(&mut self, panel: &mut Tracker<MergeRequests>) {
        while self.calls.len() < MAX_IN_FLIGHT {
            let Some((call, request)) = self.queue.pop_front() else { return };
            let Some(job) = self.jobs.get_mut(&call.job) else { continue };
            let server = &job.servers[call.server];
            let refused = match panel.asked_to_wait(&server.instance.url) {
                Some(wait) => Some(format!(
                    "{} asked to slow down; ask again in {} s.",
                    server.instance.host,
                    wait.as_secs().max(1)
                )),
                None => match http::send(&request) {
                    Ok(sent) => {
                        self.calls.insert(sent, call);
                        continue;
                    }
                    Err(error) => Some(format!("Cannot ask {}: {error}", server.instance.host)),
                },
            };
            if let Some(message) = refused {
                self.failed(&call, problem(ReviewProblemKind::Trouble, message));
            }
        }
    }

    fn failed(&mut self, call: &Call, problem: ReviewProblem) {
        let Some(job) = self.jobs.get_mut(&call.job) else { return };
        job.pending -= 1;
        if let Asked::One(one) = &mut job.asked {
            match call.step {
                Step::One => one.failure = Some(problem.message.clone()),
                Step::Files(_) | Step::AllFiles => one.files_cut = true,
                _ => {}
            }
        }
        job.servers[call.server].fail(&call.step, problem);
    }

    /// Gives back what was not asked here.
    pub fn on_http_response(
        &mut self,
        panel: &mut Tracker<MergeRequests>,
        response: HttpResponse,
    ) -> Option<HttpResponse> {
        let Some(call) = self.calls.remove(&response.request) else {
            return Some(response);
        };
        if let Some(job) = self.jobs.get(&call.job) {
            let server = &job.servers[call.server];
            let (instance, token) = (server.instance.clone(), server.token.clone());
            match response.answer {
                Err(error) => {
                    let message = format!("{} did not answer: {error}", instance.host);
                    self.failed(&call, problem(ReviewProblemKind::Trouble, message));
                }
                Ok(reply) => {
                    if reply.status == 429 {
                        let wait = tracker::retry_after(&reply.headers);
                        let wait = wait.unwrap_or(tracker::DEFAULT_RETRY_AFTER);
                        panel.leave_alone(&instance.url, wait);
                    }
                    // This request is about nothing but the token.
                    if call.step == Step::User {
                        match reply.status {
                            200..300 => panel.refusals.forget(&instance.url, &token),
                            401 => {
                                let said = client::error_message(reply.status, &reply.body);
                                panel.refusals.remember(&instance.url, &token, said);
                            }
                            _ => {}
                        }
                    }
                    self.answered(&call, &reply, &instance);
                }
            }
        }
        self.pump(panel);
        // A refusal while sending may have ended other jobs than this one.
        let ids: Vec<u64> = self.jobs.keys().copied().collect();
        for id in ids {
            self.finish_if_done(id);
        }
        None
    }

    fn answered(&mut self, call: &Call, reply: &HttpReply, instance: &Instance) {
        if !(200..300).contains(&reply.status) {
            return self.refused(call, reply, instance);
        }
        match self.took(call, reply) {
            Ok(more) => {
                if let Some(job) = self.jobs.get_mut(&call.job) {
                    job.pending -= 1;
                }
                for step in more {
                    self.ask(call.job, call.server, step);
                }
            }
            Err(message) => {
                let message = format!("{}: {message}", instance.host);
                self.failed(call, problem(ReviewProblemKind::Trouble, message));
            }
        }
    }

    /// A status that says no. Some of them are answers.
    fn refused(&mut self, call: &Call, reply: &HttpReply, instance: &Instance) {
        let Some(job) = self.jobs.get_mut(&call.job) else { return };
        let server = &mut job.servers[call.server];
        match (&call.step, reply.status) {
            // GitLab before 13.8 has no reviewers to speak of.
            (Step::Reviewers(_), 404) => job.pending -= 1,
            (Step::List(Listing::Repository(path)), 403 | 404) => {
                server.unseen.push(path.clone());
                job.pending -= 1;
            }
            // GitLab before 15.7 gives the files only all at once.
            (Step::Files(1), 404) => {
                job.pending -= 1;
                self.ask(call.job, call.server, Step::AllFiles);
            }
            _ => {
                let message = client::error_message(reply.status, &reply.body);
                let message = format!("{}: {message}", instance.host);
                self.failed(call, problem(kind_of(reply.status), message));
            }
        }
    }

    /// What an answer says goes into the job; gives back what to ask next.
    fn took(&mut self, call: &Call, reply: &HttpReply) -> Result<Vec<Step>, String> {
        let Self { jobs, readings, addresses, lacking, .. } = self;
        let Some(job) = jobs.get_mut(&call.job) else { return Ok(Vec::new()) };
        let server = &mut job.servers[call.server];
        let more = tracker::header(&reply.headers, "x-next-page")
            .is_some_and(|page| !page.trim().is_empty());
        match &call.step {
            Step::User => {
                server.me = Some(requests::parse_user(&reply.body)?);
                Ok(server.listings.iter().cloned().map(Step::List).collect())
            }
            Step::List(listing) => {
                let project = match listing {
                    Listing::Repository(path) => Some(path.as_str()),
                    _ => None,
                };
                let listed = api::parse_list(&reply.body, project)?;
                server.cut |= more;
                Ok(take_listed(server, listed, readings))
            }
            Step::Reviewers(at) => {
                server.items[*at].reviewers = Some(reply.body.clone());
                Ok(Vec::new())
            }
            Step::Discussions(at, page) => {
                let item = &mut server.items[*at];
                item.discussions.extend(api::parse_discussions(&reply.body)?);
                let next = more && *page < review_api::MAX_PAGES;
                Ok(next.then(|| Step::Discussions(*at, page + 1)).into_iter().collect())
            }
            Step::Extras(from, to) => {
                let unknown = api::unknown_fields(&reply.body);
                if !unknown.is_empty() {
                    server.lacking.extend(unknown);
                    server.lacking.sort_unstable();
                    server.lacking.dedup();
                    lacking.insert(server.instance.url.clone(), server.lacking.clone());
                    return Ok(vec![call.step.clone()]);
                }
                let extras = api::parse_extras(&reply.body, to - from)?;
                let mut steps = Vec::new();
                for (at, extras) in (*from..*to).zip(extras) {
                    server.items[at].extras = extras;
                    let item = &server.items[at];
                    let (Some(_), Some(extras), Some(request)) =
                        (item.reading, &item.extras, &item.request)
                    else {
                        continue;
                    };
                    let id = id_of(&server.instance, &request.project, request.iid);
                    let approved = server.approved(item);
                    let same = readings.get(&id).is_some_and(|known| {
                        known.talk == Some(extras.talk) && known.approved == approved
                    });
                    if !same {
                        server.items[at].reading = None;
                        steps.extend([Step::Reviewers(at), Step::Discussions(at, 1)]);
                    }
                }
                Ok(steps)
            }
            Step::One => {
                let item = &mut server.items[0];
                let project = item.request.as_ref().map(|place| place.project.clone());
                item.request =
                    Some(api::parse_one(&reply.body, project.as_deref().unwrap_or_default())?);
                Ok(Vec::new())
            }
            Step::Addresses => {
                let Asked::One(one) = &mut job.asked else { return Ok(Vec::new()) };
                let Some(request) = server.items.first().and_then(|item| item.request.as_ref())
                else {
                    return Ok(Vec::new());
                };
                let told = api::parse_addresses(&reply.body)?;
                one.addresses = own_addresses(&server.instance, &request.project, told);
                let project = format!("{}/{}", server.instance.url, request.project);
                addresses.insert(project, one.addresses.clone());
                Ok(Vec::new())
            }
            Step::States(project, iids) => {
                let Asked::States(states) = &mut job.asked else { return Ok(Vec::new()) };
                let listed = api::parse_list(&reply.body, Some(project))?;
                states.extend(
                    listed.iter().filter(|request| iids.contains(&request.iid)).map(|request| {
                        (id_of(&server.instance, project, request.iid), request.state)
                    }),
                );
                Ok(Vec::new())
            }
            Step::Approvals | Step::Files(_) | Step::AllFiles => {
                let Asked::One(one) = &mut job.asked else { return Ok(Vec::new()) };
                let page = match call.step {
                    Step::Approvals => {
                        one.approvals = Some(requests::parse_approvals(&reply.body)?);
                        return Ok(Vec::new());
                    }
                    Step::Files(page) => page,
                    _ => review_api::MAX_PAGES,
                };
                one.files.extend(review_api::parse_files(&reply.body)?);
                let next = more && page < review_api::MAX_PAGES;
                one.files_cut |= more && !next;
                Ok(next.then(|| Step::Files(page + 1)).into_iter().collect())
            }
        }
    }

    /// Whether the timer was one of these; a job that ran out of time is answered with
    /// what came.
    pub fn on_timer(&mut self, timer: u64) -> bool {
        let Some(id) = self.deadlines.remove(&timer) else { return false };
        self.queue.retain(|(call, _)| call.job != id);
        let Some(job) = self.jobs.get_mut(&id) else { return true };
        job.deadline = None;
        let late: Vec<&Call> = self.calls.values().filter(|call| call.job == id).collect();
        for call in late {
            let server = &mut job.servers[call.server];
            let message = format!("{} did not answer in time", server.instance.host);
            if let (Asked::One(one), Step::One) = (&mut job.asked, &call.step) {
                one.failure = Some(message.clone());
            }
            if let (Asked::One(one), Step::Files(_) | Step::AllFiles) = (&mut job.asked, &call.step)
            {
                one.files_cut = true;
            }
            server.fail(&call.step, problem(ReviewProblemKind::Trouble, message));
        }
        self.finish(id);
        true
    }

    fn finish_if_done(&mut self, id: u64) {
        if self.jobs.get(&id).is_some_and(|job| job.pending == 0) {
            self.finish(id);
        }
    }

    fn finish(&mut self, id: u64) {
        let Some(job) = self.jobs.remove(&id) else { return };
        if let Some(timer) = job.deadline {
            self.deadlines.remove(&timer);
            timers::cancel(timer);
        }
        let answer = match job.asked {
            Asked::List { scope, .. } => Ok(Outcome::ReviewList(self.listed(scope, job.servers))),
            Asked::States(states) => Ok(Outcome::ReviewStates(states)),
            Asked::One(one) => match job.servers.into_iter().next() {
                Some(server) => detail(&server, *one).map(Outcome::ReviewDetail),
                None => Err("nothing was asked".to_owned()),
            },
        };
        if let Err(error) = completions::complete(id, answer.as_ref().map_err(String::as_str)) {
            log::warn(format!("cannot answer about reviews: {error}"));
        }
    }

    fn listed(&mut self, scope: Scope, servers: Vec<Server>) -> ReviewList {
        let before = self.lists.remove(&scope).map(|(_, list)| list.reviews).unwrap_or_default();
        let mut list = empty();
        for server in servers {
            let first = list.reviews.len();
            for item in &server.items {
                let Some(request) = &item.request else { continue };
                let id = id_of(&server.instance, &request.project, request.iid);
                let reading = server.standing_of(item, self.readings.get(&id));
                if let (Some(reading), Some(me), false) = (reading, &server.me, item.unread) {
                    let before = self.readings.get(&id);
                    let approved =
                        server.approved(item).or(before.and_then(|known| known.approved));
                    let known = Known {
                        me: me.clone(),
                        updated_at: request.updated_at,
                        head: request.head.clone(),
                        talk: item
                            .extras
                            .as_ref()
                            .map(|extras| extras.talk)
                            .or(before.and_then(|known| known.talk)),
                        approved,
                        settled: before.is_none_or(|known| {
                            known.head == request.head && known.approved == approved
                        }),
                        reading,
                    };
                    self.readings.insert(id, known);
                }
                list.reviews.extend(server.summary(item, reading));
            }
            let kept: Vec<ReviewSummary> = before
                .iter()
                .filter(|review| review.server == server.instance.url)
                .filter(|review| server.lost.iter().any(|listing| listing.has(review)))
                .filter(|review| !list.reviews[first..].iter().any(|new| new.id == review.id))
                .cloned()
                .collect();
            list.reviews.extend(kept);
            list.servers.push(ReviewServer {
                url: server.instance.url.clone(),
                name: server.instance.host.clone(),
                note: server.note(),
                problem: server.problem,
            });
        }
        // Scopes of projects long gone would pile up.
        self.lists.retain(|other, _| other.is_none());
        self.lists.insert(scope, (Instant::now(), list.clone()));
        list
    }
}

/// Adds the merge requests of one list; gives back what else to ask about them.
fn take_listed(
    server: &mut Server,
    listed: Vec<MergeRequest>,
    readings: &HashMap<String, Known>,
) -> Vec<Step> {
    let Some(me) = server.me.clone() else { return Vec::new() };
    let first = server.items.len();
    let mut steps = Vec::new();
    for request in listed {
        let same = |item: &Item| {
            item.request
                .as_ref()
                .is_some_and(|known| known.iid == request.iid && known.project == request.project)
        };
        if server.items.iter().any(same) {
            continue;
        }
        let at = server.items.len();
        let mut item = Item::default();
        if request.author != me && request.reviewers.contains(&me) {
            let id = id_of(&server.instance, &request.project, request.iid);
            match readings.get(&id) {
                Some(known) if known.is_of(&request, &me) => {
                    item.reading = Some(known.reading);
                }
                _ => steps.extend([Step::Reviewers(at), Step::Discussions(at, 1)]),
            }
        }
        item.request = Some(request);
        server.items.push(item);
    }
    let last = server.items.len();
    steps.extend(
        (first..last)
            .step_by(api::EXTRAS_AT_ONCE)
            .map(|from| Step::Extras(from, last.min(from + api::EXTRAS_AT_ONCE))),
    );
    steps
}

fn detail(server: &Server, one: One) -> Result<ReviewDetail, String> {
    if let Some(failure) = one.failure {
        return Err(failure);
    }
    let missing = || "GitLab did not say what the merge request is".to_owned();
    let item = server.items.first().ok_or_else(missing)?;
    let request = item.request.as_ref().ok_or_else(missing)?;
    let head = request.head.clone().ok_or_else(|| {
        format!("!{} has no commits to read: its source branch may be empty", request.iid)
    })?;
    let mut summary = server.summary(item, server.standing_of(item, None)).ok_or_else(missing)?;
    let count = |lines: usize| u32::try_from(lines).ok();
    let files: Vec<ReviewFile> = one
        .files
        .iter()
        .map(|file| ReviewFile {
            path: file.path().to_owned(),
            old_path: file.renamed.then(|| file.old_path.clone()),
            kind: match file {
                file if file.new_file => ChangeKind::Added,
                file if file.deleted => ChangeKind::Deleted,
                _ => ChangeKind::Modified,
            },
            additions: count(file.added).filter(|_| !file.withheld),
            deletions: count(file.removed).filter(|_| !file.withheld),
        })
        .collect();
    if let Some(approvals) = &one.approvals {
        summary.approvals = Some(review_approvals(approvals, server.me.as_deref()));
    }
    if !one.files_cut {
        // `None` when any file has no count, a binary one too: a sum would be too small.
        let sum = |lines: fn(&ReviewFile) -> Option<u32>| files.iter().map(lines).sum();
        summary.additions = summary.additions.or_else(|| sum(|file| file.additions));
        summary.deletions = summary.deletions.or_else(|| sum(|file| file.deletions));
    }
    let mut remotes = remote_keys(&server.instance, &request.project);
    for remote in one.addresses.iter().filter_map(|address| remote::parse(address)) {
        if !remotes.contains(&remote.key()) {
            remotes.push(remote.key());
        }
    }
    let addresses = if one.addresses.is_empty() {
        // Not told: it is where every GitLab has it.
        vec![format!("{}/{}.git", server.instance.url, request.project)]
    } else {
        one.addresses
    };
    let open = item.discussions.iter().filter(|discussion| discussion.is_open()).count();
    Ok(ReviewDetail {
        summary,
        description: request.description.clone(),
        source_branch: request.source_branch.clone(),
        target_branch: request.target_branch.clone(),
        head: head.clone(),
        state: request.state,
        conflicts: request.conflicts,
        open_discussions: count(open).filter(|_| !item.unread),
        files,
        files_cut: one.files_cut,
        fetch: EnvironmentFetch {
            remotes,
            head_ref: format!("refs/merge-requests/{}/head", request.iid),
            base_ref: format!("refs/heads/{}", request.target_branch),
            commit: head,
            rename_similarity: Some(RENAME_SIMILARITY),
        },
        addresses,
        http_server: http_server(&server.instance),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instances() -> Vec<Instance> {
        let setting = "https://gitlab.com, https://example.org/gitlab GITLAB_HOME";
        qcc_forge::instances::parse(&FORGE, setting).unwrap()
    }

    #[test]
    fn an_id_leads_back_to_its_server_and_project() {
        let instances = instances();
        for (at, project) in [(0, "shop/shop-api"), (1, "a/b/c")] {
            let id = id_of(&instances[at], project, 128);
            assert_eq!(by_id(&instances, &id), Some((&instances[at], project, 128)));
        }
        assert_eq!(by_id(&instances, "https://gitlab.com.evil.example/a/b!1"), None);
        assert_eq!(by_id(&instances, "https://gitlab.com/a/b"), None);
    }

    #[test]
    fn a_link_is_found_on_the_servers_of_the_settings() {
        let found = |url: &str| Inbox::find(&instances(), url);
        assert_eq!(
            found("https://gitlab.com/shop/shop-api/-/merge_requests/128/diffs?x=1#note_2"),
            Some("https://gitlab.com/shop/shop-api!128".into())
        );
        assert_eq!(
            found("https://example.org/gitlab/a/b/-/merge_requests/7"),
            Some("https://example.org/gitlab/a/b!7".into())
        );
        assert_eq!(found("https://github.com/a/b/pull/7"), None);
        assert_eq!(found("https://gitlab.com/shop/shop-api"), None);
        assert_eq!(found("128"), None);
    }

    #[test]
    fn a_server_is_cloned_from_over_http_only_when_the_settings_say_so() {
        let setting = "https://gitlab.com, http://127.0.0.1:8929, http://git.lan/gitlab";
        let instances = qcc_forge::instances::parse(&FORGE, setting).unwrap();
        let servers: Vec<_> = instances.iter().map(http_server).collect();
        assert_eq!(servers, [None, Some("127.0.0.1:8929".into()), Some("git.lan".into())]);
    }

    #[test]
    fn repositories_are_told_apart_by_server() {
        let keys: Vec<String> = [
            "example.org/gitlab/a/b",
            "example.org/a/b",
            "github.com/x/y",
            "gitlab.com/shop/shop-api",
            "gitlab.com.evil.example/z",
        ]
        .map(String::from)
        .into();
        let instances = instances();
        assert_eq!(projects_on(&instances[0], &keys), ["shop/shop-api"]);
        assert_eq!(projects_on(&instances[1], &keys), ["a/b"]);
        let told = [
            "git@git.example.org:a/b.git",
            "https://example.org/gitlab/a/b.git",
            "git@git.example.org:a/other.git",
            "/srv/a/b.git",
        ];
        let own = own_addresses(&instances[1], "a/b", told.map(String::from).into());
        assert_eq!(own, told[..2]);
        assert_eq!(remote_keys(&instances[0], "Shop/Shop-API"), ["gitlab.com/shop/shop-api"]);
        assert_eq!(
            remote_keys(&instances[1], "a/b"),
            ["example.org/a/b", "example.org/gitlab/a/b"]
        );
    }
}
