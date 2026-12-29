//! The gitlab plugin's list of reviews on the real wasm host, the test playing the
//! GitLab servers and the store of secrets.

use std::path::Path;
use std::sync::{Arc, Mutex};

use qcc_domain::{
    ChangeKind, ReviewApprovals, ReviewChecks, ReviewDetail, ReviewList, ReviewProblemKind,
    ReviewScope, ReviewStanding, ReviewState,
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
                                      "headPipeline": { "status": "SUCCESS" } } },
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
    assert_eq!(detail.approvals, Some(ReviewApprovals { given: 1, required: Some(2) }));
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
