//! The gitlab plugin's list of reviews on the real wasm host, the test playing the
//! GitLab servers and the store of secrets.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use qcc_domain::{
    ChangeKind, ReviewApprovals, ReviewChecks, ReviewDetail, ReviewList, ReviewProblemKind,
    ReviewScope, ReviewStanding, ReviewState, ReviewVerdict,
};
use qcc_plugin_host::{Outcome, PluginRequest, ReviewRequest};
use qcc_plugin_testkit::{Bench, HttpReply, HttpRequest, SecretValue, ThreadsAnswer, ThreadsCall};
use serde_json::{Value, json};

const HEAD: &str = "9a1b2c3d4e5f60718293a4b5c6d7e8f901234567";
const WORK: &str = "https://gitlab.example.com";

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/gitlab/tests/fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn reply(status: u16, body: impl Into<Vec<u8>>) -> Result<HttpReply, String> {
    Ok(HttpReply { status, headers: Vec::new(), body: body.into() })
}

fn ok(value: &Value) -> Result<HttpReply, String> {
    reply(200, value.to_string())
}

type Network = dyn Fn(&HttpRequest) -> Result<HttpReply, String> + Send + Sync;

/// gitlab.com has no token; the work server has the merge requests of the fixtures.
fn work(request: &HttpRequest) -> Result<HttpReply, String> {
    let Some(path) = request.url.strip_prefix(WORK) else {
        return Err("no route to host".into());
    };
    if path == "/api/graphql" {
        assert_eq!(request.method, "POST");
        return ok(&json!({ "data": {
            "m0": { "mergeRequest": { "diffStatsSummary": { "additions": 64, "deletions": 31 },
                                      "headPipeline": { "status": "SUCCESS" },
                                      "approvedBy": { "nodes": [{ "username": "alice" },
                                                                { "username": "me" }] },
                                      "approvalsRequired": 2, "approvalsLeft": 1 } },
            "m1": null,
        }}));
    }
    let path = path.strip_prefix("/api/v4").expect("an API request");
    match path {
        "/user" => ok(&json!({ "username": "me" })),
        path if path.starts_with("/merge_requests?") && path.contains("reviewer_username=me") => {
            reply(200, fixture("inbox_to_review.json"))
        }
        path if path.starts_with("/merge_requests?") && path.contains("author_username=me") => {
            ok(&json!([{
                "iid": 7, "title": "Mine", "state": "opened", "author": { "username": "me" },
                "updated_at": "2026-12-01T00:00:00Z", "sha": "77",
                "references": { "full": "shop/shop-api!7" },
            }]))
        }
        "/projects/shop%2Fshop-api" => ok(&json!({
            "path_with_namespace": "shop/shop-api",
            "ssh_url_to_repo": "git@git.example.com:shop/shop-api.git",
            "http_url_to_repo": "https://gitlab.example.com/shop/shop-api.git",
        })),
        path if path.starts_with("/projects/shop%2Fshop-api/merge_requests?iids[]=") => {
            assert_eq!(path.matches("iids[]=").count(), 3, "all of a project at once: {path}");
            ok(&json!([
                { "iid": 128, "state": "opened", "references": { "full": "shop/shop-api!128" } },
                { "iid": 90, "state": "merged", "references": { "full": "shop/shop-api!90" } },
                { "iid": 555, "state": "closed", "references": { "full": "shop/shop-api!555" } },
            ]))
        }
        path if path.starts_with("/projects/shop%2Fshop-api/merge_requests?") => {
            reply(200, fixture("inbox_to_review.json"))
        }
        path if path.starts_with("/projects/shop%2Fsecret/") => reply(404, "{}"),
        "/projects/shop%2Fshop-api/merge_requests/128" => reply(200, fixture("inbox_mr.json")),
        "/projects/shop%2Fshop-api/merge_requests/128/reviewers" => {
            reply(200, fixture("inbox_reviewers.json"))
        }
        "/projects/shop%2Fshop-api/merge_requests/128/approvals" => {
            reply(200, fixture("approvals.json"))
        }
        // No word of the user's yet.
        "/projects/shop%2Fshop-api/merge_requests/128/discussions?per_page=100&page=1" => {
            ok(&json!([]))
        }
        path if path.starts_with("/projects/shop%2Fshop-api/merge_requests/128/diffs") => {
            reply(200, fixture("review_diffs.json"))
        }
        // An old server: no states of reviewers, only what they said.
        "/projects/shop%2Fweb%2Fstorefront/merge_requests/90/reviewers" => reply(404, "{}"),
        path if path
            .starts_with("/projects/shop%2Fweb%2Fstorefront/merge_requests/90/discussions") =>
        {
            reply(200, fixture("inbox_discussions.json"))
        }
        _ => Err(format!("unexpected {}", request.url)),
    }
}

fn bench(network: Arc<Network>) -> Bench {
    let bench = Bench::bundled("gitlab")
        .daemon(|call| match call {
            ThreadsCall::Secret { name, thread } => {
                assert_eq!(*thread, None, "a list of reviews belongs to no thread");
                let known = name == "GITLAB_WORK_TOKEN";
                Ok(ThreadsAnswer::Secret(known.then(|| SecretValue::new("glpat-work"))))
            }
            other => Err(format!("unexpected {other:?}")),
        })
        .network(move |request| network(request))
        .build();
    let setting = format!("https://gitlab.com, {WORK} GITLAB_WORK_TOKEN");
    bench.post(PluginRequest::Settings(vec![("instances".into(), setting)]));
    bench
}

fn list(bench: &Bench, scope: ReviewScope, fresh: bool) -> ReviewList {
    match bench.call(PluginRequest::Review(ReviewRequest::List { scope, fresh })).unwrap() {
        Outcome::ReviewList(list) => list,
        other => panic!("not a list: {other:?}"),
    }
}

fn involving_me(bench: &Bench) -> ReviewList {
    list(bench, ReviewScope::InvolvingMe, true)
}

fn get(bench: &Bench, id: &str) -> Result<ReviewDetail, String> {
    match bench.call(PluginRequest::Review(ReviewRequest::Get { id: id.into() })) {
        Ok(Outcome::ReviewDetail(detail)) => Ok(*detail),
        Ok(other) => panic!("not a review: {other:?}"),
        Err(error) => Err(error.to_string()),
    }
}

fn standings(list: &ReviewList) -> Vec<(&str, ReviewStanding)> {
    list.reviews.iter().map(|review| (review.label.as_str(), review.standing)).collect()
}

#[test]
fn reviews_are_grouped_by_whose_move_it_is_and_one_server_without_a_token_hides_nothing() {
    let bench = bench(Arc::new(work));
    let list = involving_me(&bench);
    assert_eq!(
        standings(&list),
        [
            ("!128", ReviewStanding::WaitingForMe),
            ("!90", ReviewStanding::ChangedSinceReview),
            ("!7", ReviewStanding::Mine),
        ]
    );
    let [first, second, _] = list.reviews.as_slice() else { unreachable!() };
    assert_eq!(first.id, format!("{WORK}/shop/shop-api!128"));
    assert_eq!((first.additions, first.deletions), (Some(64), Some(31)));
    assert_eq!(first.checks, Some(ReviewChecks::Passed));
    // Two approve, but a rule waits for somebody else.
    let approvals =
        ReviewApprovals { given: 2, required: Some(2), enough: false, by_me: Some(true) };
    assert_eq!(first.approvals, Some(approvals));
    assert_eq!(second.approvals, None, "the server does not have it");
    assert!(first.asked_at.is_some());
    assert_eq!(second.new_commits, Some(2));
    let answers = second.answers.unwrap();
    assert_eq!((answers.answered, answers.total), (2, 3));

    let problems: Vec<_> = list
        .servers
        .iter()
        .map(|server| (server.name.as_str(), server.problem.as_ref().map(|problem| problem.kind)))
        .collect();
    assert_eq!(
        problems,
        [("gitlab.com", Some(ReviewProblemKind::Setup)), ("gitlab.example.com", None)]
    );
    let requests = bench.take_requests();
    assert!(requests.iter().all(|request| !request.url.contains("glpat")));

    // Nothing changed since: the discussions are not read again.
    involving_me(&bench);
    let again: Vec<String> = bench.take_requests().into_iter().map(|request| request.url).collect();
    assert!(!again.iter().any(|url| url.contains("discussions")), "{again:#?}");
}

/// A push, a comment and a resolved discussion may all leave `updated_at` as it was.
#[test]
fn discussions_are_read_again_when_only_the_head_or_their_counts_changed() {
    let state = Arc::new(Mutex::new((HEAD, 1)));
    let server = state.clone();
    let bench = bench(Arc::new(move |request: &HttpRequest| {
        let (head, resolved) = *server.lock().unwrap();
        if request.url.ends_with("/api/graphql") {
            let of = |resolved: u32| {
                json!({ "mergeRequest": {
                    "userNotesCount": 5, "resolvedDiscussionsCount": resolved,
                }})
            };
            return ok(&json!({ "data": { "m0": of(0), "m1": of(resolved) } }));
        }
        if request.url.contains("reviewer_username=me") {
            let mut list: Value = serde_json::from_slice(&fixture("inbox_to_review.json")).unwrap();
            list[1]["sha"] = head.into();
            return ok(&list);
        }
        work(request)
    }));
    let read = || {
        involving_me(&bench);
        let requests = bench.take_requests();
        requests.iter().filter(|request| request.url.contains("/90/discussions")).count()
    };
    assert_eq!((read(), read()), (1, 0));

    state.lock().unwrap().1 = 2;
    assert_eq!((read(), read()), (1, 0), "one more is resolved");

    state.lock().unwrap().0 = "5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f7081";
    // GitLab's note of the new commits may come a moment after the commits.
    assert_eq!((read(), read(), read()), (1, 1, 0), "commits were pushed");
}

/// Neither changes `updated_at`, the head or the number of comments.
#[test]
fn an_approval_and_its_withdrawal_are_seen_though_nothing_else_changed() {
    let notes = Arc::new(Mutex::new(Vec::<&str>::new()));
    let server = notes.clone();
    let bench = bench(Arc::new(move |request: &HttpRequest| {
        let notes = server.lock().unwrap();
        if request.url.ends_with("/api/graphql") {
            let by: Vec<Value> = match notes.last() {
                Some(&"approved this merge request") => vec![json!({ "username": "me" })],
                _ => Vec::new(),
            };
            let of = |by: &[Value]| {
                json!({ "mergeRequest": {
                    "userNotesCount": 5, "resolvedDiscussionsCount": 1,
                    "approvedBy": { "nodes": by }, "approvalsRequired": 1,
                    "approvalsLeft": 1 - by.len(),
                }})
            };
            return ok(&json!({ "data": { "m0": of(&[]), "m1": of(&by) } }));
        }
        if request.url.contains("/90/discussions") {
            let notes = notes.iter().enumerate().map(|(at, body)| {
                json!({ "notes": [{
                    "author": { "username": "me" }, "system": true, "body": body,
                    "created_at": format!("2026-12-20T10:00:0{at}Z"),
                }]})
            });
            return ok(&notes.collect());
        }
        work(request)
    }));
    let read = || {
        let list = involving_me(&bench);
        let review = list.reviews.iter().find(|review| review.label == "!90").unwrap();
        let approvals = review.approvals.unwrap();
        assert_eq!(approvals.enough, approvals.given == 1);
        (approvals.by_me.unwrap(), review.standing, review.verdict)
    };
    let waiting = (false, ReviewStanding::WaitingForMe, None);
    assert_eq!(read(), waiting);

    let approved = (true, ReviewStanding::WaitingForAuthor, Some(ReviewVerdict::Approved));
    notes.lock().unwrap().push("approved this merge request");
    assert_eq!((read(), read()), (approved, approved));
    bench.take_requests();
    assert_eq!(read(), approved);
    let again = bench.take_requests();
    assert!(!again.iter().any(|request| request.url.contains("discussions")), "{again:#?}");

    notes.lock().unwrap().push("unapproved this merge request");
    assert_eq!((read(), read()), (waiting, waiting));
}

/// GitLab refuses the whole query for one field it does not know.
#[test]
fn a_server_without_approval_rules_is_asked_without_them() {
    let bench = bench(Arc::new(|request: &HttpRequest| {
        if !request.url.ends_with("/api/graphql") {
            return work(request);
        }
        let query = String::from_utf8(request.body.clone().unwrap()).unwrap();
        let refused: Vec<Value> = ["approvalsRequired", "approvalsLeft"]
            .into_iter()
            .filter(|field| query.contains(field))
            .map(|field| {
                json!({
                    "message": format!("Field '{field}' doesn't exist on type 'MergeRequest'"),
                    "extensions": { "code": "undefinedField", "typeName": "MergeRequest",
                                    "fieldName": field },
                })
            })
            .collect();
        if !refused.is_empty() {
            return ok(&json!({ "errors": refused }));
        }
        let one = |by: Value| {
            json!({ "mergeRequest": {
                "headPipeline": { "status": "FAILED" }, "approvedBy": { "nodes": by },
            }})
        };
        ok(&json!({ "data": { "m0": one(json!([{ "username": "bob" }])), "m1": one(json!([])) } }))
    }));
    let queries = || {
        let requests = bench.take_requests();
        requests.iter().filter(|request| request.url.ends_with("/api/graphql")).count()
    };
    let list = involving_me(&bench);
    let first = &list.reviews[0];
    assert_eq!(first.checks, Some(ReviewChecks::Failed), "the rest is there");
    let by_bob = ReviewApprovals { given: 1, required: None, enough: true, by_me: Some(false) };
    assert_eq!(first.approvals, Some(by_bob));
    let nobody = ReviewApprovals { given: 0, enough: false, ..by_bob };
    assert_eq!(list.reviews[1].approvals, Some(nobody));
    assert_eq!(list.servers[1].problem, None);

    let first_time = queries();
    involving_me(&bench);
    assert_eq!(queries() * 2, first_time, "what it does not know is asked for once");
}

#[test]
fn approvals_a_server_does_not_tell_are_unknown_and_not_missing() {
    let bench = bench(Arc::new(|request: &HttpRequest| {
        if !request.url.ends_with("/api/graphql") {
            return work(request);
        }
        let query = String::from_utf8(request.body.clone().unwrap()).unwrap();
        if query.contains("approvedBy") {
            return ok(&json!({ "errors": [{ "message": "?", "extensions": {
                "code": "undefinedField", "typeName": "MergeRequest", "fieldName": "approvedBy",
            }}]}));
        }
        let one = json!({ "mergeRequest": { "headPipeline": { "status": "SUCCESS" } } });
        ok(&json!({ "data": { "m0": one, "m1": one } }))
    }));
    let list = involving_me(&bench);
    assert_eq!(list.reviews[0].checks, Some(ReviewChecks::Passed));
    assert!(list.reviews.iter().all(|review| review.approvals.is_none()));
}

#[test]
fn a_server_that_fails_keeps_what_it_last_said() {
    let down = Arc::new(Mutex::new(false));
    let switch = down.clone();
    let bench = bench(Arc::new(move |request: &HttpRequest| {
        if *switch.lock().unwrap() { reply(502, "bad gateway") } else { work(request) }
    }));
    let before = involving_me(&bench);
    *down.lock().unwrap() = true;
    let after = involving_me(&bench);
    assert_eq!(after.reviews, before.reviews);
    let problem = after.servers[1].problem.as_ref().unwrap();
    assert_eq!(problem.kind, ReviewProblemKind::Trouble);
    assert!(problem.message.contains("gitlab.example.com"), "{}", problem.message);
}

#[test]
fn a_server_that_asks_to_wait_is_not_asked_again() {
    let bench = bench(Arc::new(|request: &HttpRequest| {
        if request.url.contains("reviewer_username") {
            let headers = vec![("Retry-After".to_owned(), "120".to_owned())];
            return Ok(HttpReply { status: 429, headers, body: Vec::new() });
        }
        work(request)
    }));
    let list = involving_me(&bench);
    let problem = list.servers[1].problem.as_ref().unwrap();
    assert_eq!(problem.kind, ReviewProblemKind::Trouble);
    bench.take_requests();

    let list = involving_me(&bench);
    let problem = list.servers[1].problem.as_ref().unwrap();
    assert!(problem.message.contains("asked to slow down"), "{}", problem.message);
    assert!(bench.take_requests().is_empty());
}

#[test]
fn a_refused_token_is_the_users_to_fix() {
    let bench = bench(Arc::new(|_: &HttpRequest| reply(401, r#"{"message":"401 Unauthorized"}"#)));
    let list = involving_me(&bench);
    let problem = list.servers[1].problem.as_ref().unwrap();
    assert_eq!(problem.kind, ReviewProblemKind::Setup);
    assert!(problem.message.contains("token was refused"), "{}", problem.message);
}

const HOME: &str = "https://gitlab.example.org";

/// What stands behind a bench whose tokens and servers change as the test goes.
#[derive(Clone, Default)]
struct World {
    /// By the name of the secret.
    tokens: Arc<Mutex<HashMap<String, &'static str>>>,
    /// The answer to a request without a good token.
    refusal: Arc<Mutex<Option<Result<HttpReply, String>>>>,
}

impl World {
    fn store(&self, name: &str, token: &'static str) {
        self.tokens.lock().unwrap().insert(name.to_owned(), token);
    }

    fn refuse_with(&self, answer: Result<HttpReply, String>) {
        *self.refusal.lock().unwrap() = Some(answer);
    }

    /// Both servers have the merge requests of the fixtures for the token `good`.
    fn bench(&self) -> Bench {
        let (tokens, refusal) = (self.tokens.clone(), self.refusal.clone());
        Bench::bundled("gitlab")
            .daemon(move |call| match call {
                ThreadsCall::Secret { name, .. } => {
                    let token = tokens.lock().unwrap().get(name).copied();
                    Ok(ThreadsAnswer::Secret(token.map(SecretValue::new)))
                }
                other => Err(format!("unexpected {other:?}")),
            })
            .network(move |request| {
                let good = ["good", "Bearer good"];
                if request.headers.iter().any(|(_, value)| good.contains(&value.as_str())) {
                    let mut request = request.clone();
                    request.url = request.url.replace(HOME, WORK);
                    return work(&request);
                }
                let refusal = refusal.lock().unwrap().clone();
                refusal.unwrap_or_else(|| reply(401, r#"{"message":"401 Unauthorized"}"#))
            })
            .build()
    }
}

fn set_instances(bench: &Bench, value: &str) {
    bench.post(PluginRequest::Settings(vec![("instances".into(), value.into())]));
}

/// The list as the app reads it every five minutes, and how many requests it took.
fn quietly(bench: &Bench) -> (ReviewList, usize) {
    bench.take_requests();
    let list = list(bench, ReviewScope::InvolvingMe, false);
    (list, bench.take_requests().len())
}

#[test]
fn without_a_token_nothing_is_asked() {
    let world = World::default();
    let bench = world.bench();
    for instances in [None, Some(format!("{WORK} GITLAB_WORK_TOKEN"))] {
        if let Some(instances) = instances {
            set_instances(&bench, &instances);
        }
        for fresh in [false, true, false] {
            let list = list(&bench, ReviewScope::InvolvingMe, fresh);
            assert_eq!(list.servers.len(), 1);
            let problem = list.servers[0].problem.as_ref().unwrap();
            assert!(problem.message.starts_with("No token for gitlab."), "{}", problem.message);
        }
    }
    assert!(bench.requests().is_empty());
}

#[test]
fn a_refused_token_is_sent_again_only_after_something_changed() {
    let world = World::default();
    world.store("GITLAB_WORK_TOKEN", "expired");
    let bench = world.bench();
    let setting = format!("{WORK} GITLAB_WORK_TOKEN");
    set_instances(&bench, &setting);

    let (first, asked) = quietly(&bench);
    assert_eq!(asked, 1);
    for _ in 0..5 {
        assert_eq!(quietly(&bench), (first.clone(), 0), "the same words, and no request");
    }
    let keys = vec!["gitlab.example.com/shop/shop-api".to_owned()];
    let projects = list(&bench, ReviewScope::InRepositories(keys), false);
    assert_eq!(projects.servers, first.servers);
    assert!(bench.take_requests().is_empty(), "another list, the same token");

    assert_eq!(involving_me(&bench), first);
    assert_eq!(bench.take_requests().len(), 1, "the user asked");
    assert_eq!(quietly(&bench).1, 0);

    world.store("GITLAB_WORK_TOKEN", "expired too");
    assert_eq!(quietly(&bench).1, 1, "another token");
    assert_eq!(quietly(&bench).1, 0);

    set_instances(&bench, &setting);
    assert_eq!(quietly(&bench).1, 1, "the settings were saved");
    assert_eq!(quietly(&bench).1, 0);

    world.store("GITLAB_WORK_TOKEN", "good");
    let (list, _) = quietly(&bench);
    assert_eq!(list.servers[0].problem, None);
    assert!(!list.reviews.is_empty());
}

#[test]
fn a_refused_token_does_not_silence_the_other_servers() {
    let world = World::default();
    world.store("GITLAB_WORK_TOKEN", "expired");
    world.store("GITLAB_HOME_TOKEN", "good");
    let bench = world.bench();
    set_instances(&bench, &format!("{WORK} GITLAB_WORK_TOKEN, {HOME} GITLAB_HOME_TOKEN"));

    quietly(&bench);
    let list = list(&bench, ReviewScope::InvolvingMe, false);
    let asked = bench.take_requests();
    assert!(!asked.is_empty() && asked.iter().all(|request| request.url.starts_with(HOME)));
    assert_eq!(list.servers[0].problem.as_ref().unwrap().kind, ReviewProblemKind::Setup);
    assert_eq!(list.servers[1].problem, None);
    assert!(list.reviews.iter().any(|review| review.server == HOME));
}

#[test]
fn only_a_refused_token_is_remembered() {
    let world = World::default();
    world.store("GITLAB_WORK_TOKEN", "unlucky");
    let bench = world.bench();
    set_instances(&bench, &format!("{WORK} GITLAB_WORK_TOKEN"));
    for answer in [reply(502, "bad gateway"), Err("connection reset".into()), reply(403, "{}")] {
        world.refuse_with(answer);
        for _ in 0..3 {
            let (list, asked) = quietly(&bench);
            assert!(list.servers[0].problem.is_some());
            assert_eq!(asked, 1);
        }
    }
}

#[test]
fn what_the_user_opens_is_asked_for_and_success_ends_the_refusal() {
    let world = World::default();
    world.store("GITLAB_WORK_TOKEN", "expired");
    let bench = world.bench();
    set_instances(&bench, &format!("{WORK} GITLAB_WORK_TOKEN"));
    let id = format!("{WORK}/shop/shop-api!128");

    assert_eq!(quietly(&bench).1, 1);
    assert!(get(&bench, &id).is_err());
    assert!(!bench.take_requests().is_empty(), "opening a review asks the server");
    assert_eq!(quietly(&bench).1, 0);

    // The server takes the same token again.
    world.refuse_with(ok(&json!({ "username": "me" })));
    let approval = PluginRequest::Review(ReviewRequest::Approval { id });
    let _ = bench.call(approval);
    assert!(!bench.take_requests().is_empty(), "so does looking at the approval");
    assert_ne!(quietly(&bench).1, 0);
}

#[test]
fn every_open_one_of_the_repositories_the_token_sees() {
    let bench = bench(Arc::new(work));
    let keys =
        ["gitlab.example.com/shop/shop-api", "gitlab.example.com/shop/secret", "github.com/a/b"];
    let list = list(&bench, ReviewScope::InRepositories(keys.map(String::from).into()), false);
    assert_eq!(list.servers.len(), 1, "gitlab.com has none of them");
    assert_eq!(list.servers[0].problem, None);
    assert!(list.servers[0].note.as_ref().unwrap().contains("shop/secret"));
    assert_eq!(standings(&list)[0], ("!128", ReviewStanding::WaitingForMe));
}

#[test]
fn one_merge_request_with_its_files_and_the_way_to_its_commits() {
    let bench = bench(Arc::new(work));
    let detail = get(&bench, &format!("{WORK}/shop/shop-api!128")).unwrap();
    assert_eq!(detail.summary.label, "!128");
    assert_eq!(detail.summary.standing, ReviewStanding::WaitingForMe);
    assert_eq!(detail.state, ReviewState::Open);
    // The answer about this one alone goes before that of the list.
    let approvals =
        ReviewApprovals { given: 1, required: Some(2), enough: false, by_me: Some(false) };
    assert_eq!(detail.summary.approvals, Some(approvals));
    assert_eq!((detail.conflicts, detail.open_discussions), (Some(false), Some(0)));
    let files: Vec<_> = detail
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.kind, file.additions, file.old_path.is_some()))
        .collect();
    assert_eq!(
        files,
        [
            ("src/cache.rs", ChangeKind::Modified, Some(2), false),
            ("src/old.rs", ChangeKind::Deleted, Some(0), false),
            ("docs/new_name.md", ChangeKind::Modified, Some(0), true),
            ("big.lock", ChangeKind::Modified, None, false),
        ]
    );
    // One file is not counted, so the sum is GitLab's own.
    assert_eq!((detail.summary.additions, detail.summary.deletions), (Some(64), Some(31)));
    assert_eq!(detail.summary.checks, Some(ReviewChecks::Passed));
    assert_eq!(
        detail.fetch.remotes,
        ["gitlab.example.com/shop/shop-api", "git.example.com/shop/shop-api"]
    );
    assert_eq!(
        detail.addresses,
        ["git@git.example.com:shop/shop-api.git", "https://gitlab.example.com/shop/shop-api.git"]
    );
    assert_eq!(detail.http_server, None, "the settings name it with https");
    assert_eq!(detail.fetch.head_ref, "refs/merge-requests/128/head");
    assert_eq!(detail.fetch.base_ref, "refs/heads/main");
    assert_eq!(detail.fetch.commit, HEAD);
    assert_eq!(detail.fetch.rename_similarity, Some(30), "as GitLab finds renames itself");

    let error = get(&bench, "https://gitlab.com/a/b!1").unwrap_err();
    assert!(error.contains("No token for gitlab.com"), "{error}");
    let error = get(&bench, "https://elsewhere.example/a/b!1").unwrap_err();
    assert!(error.contains("on no GitLab named"), "{error}");
}

fn states(bench: &Bench, ids: &[&str]) -> Vec<(String, ReviewState)> {
    let ids = ids.iter().map(|id| format!("{WORK}/{id}")).collect();
    match bench.call(PluginRequest::Review(ReviewRequest::States { ids })).unwrap() {
        Outcome::ReviewStates(states) => states,
        other => panic!("not states: {other:?}"),
    }
}

#[test]
fn only_what_the_server_says_of_a_merge_request_is_told_and_a_project_is_asked_once() {
    let bench = bench(Arc::new(work));
    let asked = ["shop/shop-api!128", "shop/shop-api!90", "shop/shop-api!7", "shop/secret!1"];
    assert_eq!(
        states(&bench, &asked),
        [
            (format!("{WORK}/shop/shop-api!128"), ReviewState::Open),
            (format!("{WORK}/shop/shop-api!90"), ReviewState::Merged),
        ]
    );
    assert_eq!(bench.take_requests().len(), 2);
}

#[test]
fn a_server_that_does_not_answer_says_nothing_of_its_merge_requests() {
    for answer in [reply(502, "bad gateway"), reply(200, "<html>"), reply(401, "{}")] {
        let bench = bench(Arc::new(move |_: &HttpRequest| answer.clone()));
        assert_eq!(states(&bench, &["shop/shop-api!128"]), []);
    }
    let bench = bench(Arc::new(|_: &HttpRequest| Err("no route to host".into())));
    assert_eq!(states(&bench, &["shop/shop-api!128"]), []);
}

#[test]
fn a_project_that_does_not_say_where_it_is_cloned_from_is_where_gitlab_has_it() {
    let bench = bench(Arc::new(|request: &HttpRequest| {
        if request.url.ends_with("/projects/shop%2Fshop-api") {
            return reply(403, "{}");
        }
        work(request)
    }));
    let detail = get(&bench, &format!("{WORK}/shop/shop-api!128")).unwrap();
    assert_eq!(detail.addresses, ["https://gitlab.example.com/shop/shop-api.git"]);
}

#[test]
fn checks_of_an_older_commit_are_not_those_of_the_merge_request() {
    // The REST API goes on giving the pipeline that passed before the push.
    let bench = bench(Arc::new(|request: &HttpRequest| {
        if request.url.ends_with("/api/graphql") {
            let one = json!({ "mergeRequest": { "diffStatsSummary": null, "headPipeline": null } });
            return ok(&json!({ "data": { "m0": one } }));
        }
        work(request)
    }));
    let detail = get(&bench, &format!("{WORK}/shop/shop-api!128")).unwrap();
    assert_eq!(detail.summary.checks, None);
    assert_eq!(detail.summary.additions, None, "one file is not counted, so there is no sum");
}

#[test]
fn without_graphql_the_checks_are_those_the_rest_api_gives() {
    let bench = bench(Arc::new(|request: &HttpRequest| {
        if request.url.ends_with("/api/graphql") { reply(403, "{}") } else { work(request) }
    }));
    let detail = get(&bench, &format!("{WORK}/shop/shop-api!128")).unwrap();
    assert_eq!(detail.summary.checks, Some(ReviewChecks::Passed));
}

#[test]
fn a_pasted_link_leads_to_its_merge_request() {
    let bench = bench(Arc::new(work));
    let find = |url: &str| match bench
        .call(PluginRequest::Review(ReviewRequest::Find { url: url.into() }))
        .unwrap()
    {
        Outcome::ReviewFound(found) => found,
        other => panic!("not an id: {other:?}"),
    };
    let id = format!("{WORK}/shop/shop-api!128");
    assert_eq!(find(&format!("{WORK}/shop/shop-api/-/merge_requests/128/diffs")), Some(id));
    assert_eq!(find("https://github.com/a/b/pull/1"), None);
}
