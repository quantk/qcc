//! The discussions of a merge request through the gitlab plugin on the real wasm host, the
//! test playing the GitLab server.

use std::sync::{Arc, Mutex};

use qcc_domain::{ReviewDiscussion, ReviewDiscussions};
use qcc_plugin_host::{Outcome, PluginRequest, ReviewRequest};
use qcc_plugin_testkit::{Bench, HttpReply, HttpRequest, SecretValue, ThreadsAnswer, ThreadsCall};
use serde_json::{Value, json};

const HOST: &str = "https://gitlab.example.com";
const ID: &str = "https://gitlab.example.com/shop/api!7";
const UNDER: &str = "/api/v4/projects/shop%2Fapi/merge_requests/7/discussions";

type Answer = Result<HttpReply, String>;

fn reply(status: u16, value: &Value) -> Answer {
    Ok(HttpReply { status, headers: Vec::new(), body: value.to_string().into_bytes() })
}

/// What GitLab says of the user through GraphQL.
fn rights(resolve: bool) -> Answer {
    rights_to(resolve, true)
}

fn rights_to(resolve: bool, comment: bool) -> Answer {
    let nodes = json!([{ "resolvable": true, "userPermissions": { "resolveNote": resolve } }]);
    let request = json!({ "diffHeadSha": "h2", "userPermissions": { "createNote": comment },
                          "discussions": { "nodes": nodes } });
    let user = json!({ "username": "me" });
    let project = json!({ "mergeRequest": request });
    reply(200, &json!({ "data": { "currentUser": user, "project": project } }))
}

fn discussion(id: &str, resolved: bool) -> Value {
    json!({ "id": id, "notes": [
        { "id": 5, "body": "Why?", "author": { "username": "priya" }, "resolvable": true,
          "resolved": resolved, "created_at": "2026-12-29T09:00:00Z" },
        { "id": 6, "body": "So.", "author": { "username": "me" }, "resolvable": true,
          "resolved": resolved, "created_at": "2026-12-29T09:01:00Z" },
    ] })
}

fn bench(
    server: impl Fn(&str, &str, Option<Value>) -> Answer + Send + Sync + 'static,
) -> (Bench, Arc<Mutex<Vec<String>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let bench = Bench::bundled("gitlab")
        .daemon(|call| match call {
            ThreadsCall::Secret { .. } => {
                Ok(ThreadsAnswer::Secret(Some(SecretValue::new("glpat-1"))))
            }
            other => Err(format!("unexpected {other:?}")),
        })
        .network(move |request: &HttpRequest| {
            let path = request.url.strip_prefix(HOST).expect("the server of the review");
            log.lock().unwrap().push(format!("{} {path}", request.method));
            let body = request.body.as_ref().map(|body| serde_json::from_slice(body).unwrap());
            server(&request.method, path, body)
        })
        .build();
    bench.post(PluginRequest::Settings(vec![("instances".into(), HOST.into())]));
    (bench, asked)
}

fn read(bench: &Bench) -> Result<ReviewDiscussions, String> {
    let request = ReviewRequest::Discussions { id: ID.into() };
    match bench.call(PluginRequest::Review(request)) {
        Ok(Outcome::ReviewDiscussions(found)) => Ok(found),
        Ok(other) => panic!("not the discussions: {other:?}"),
        Err(error) => Err(error.to_string()),
    }
}

fn resolve(bench: &Bench, resolved: bool) -> Result<ReviewDiscussion, String> {
    let request = ReviewRequest::Resolve { id: ID.into(), discussion: "a".into(), resolved };
    match bench.call(PluginRequest::Review(request)) {
        Ok(Outcome::ReviewDiscussion(found)) => Ok(*found),
        Ok(other) => panic!("not the discussion: {other:?}"),
        Err(error) => Err(error.to_string()),
    }
}

#[test]
fn all_pages_are_read_and_the_token_is_asked_about_once() {
    let (bench, asked) = bench(|_, path, _| match path {
        "/api/graphql" => rights(true),
        "/api/v4/personal_access_tokens/self" => reply(200, &json!({ "scopes": ["api"] })),
        path if path.starts_with(UNDER) => {
            let first = path.ends_with("page=1");
            let page = json!([discussion(if first { "a" } else { "b" }, false)]);
            let next = if first { "2" } else { "" };
            let mut reply = reply(200, &page)?;
            reply.headers.push(("X-Next-Page".into(), next.into()));
            Ok(reply)
        }
        other => panic!("unexpected {other}"),
    });
    let found = read(&bench).unwrap();
    assert_eq!((found.head.as_deref(), found.cut), (Some("h2"), false));
    assert_eq!(found.discussions.iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    let one = &found.discussions[0];
    assert!(one.may_resolve && one.may_reply && !one.is_resolved());
    assert_eq!(one.notes.iter().map(|note| note.mine).collect::<Vec<_>>(), [false, true]);
    assert_eq!(asked.lock().unwrap().len(), 4);
    read(&bench).unwrap();
    assert_eq!(asked.lock().unwrap().len(), 7, "{:?}", asked.lock().unwrap());
}

#[test]
fn what_the_user_may_not_do_is_not_offered() {
    let open = |resolves: bool, scope: &'static str| {
        bench(move |_, path, _| match path {
            "/api/graphql" => rights(resolves),
            "/api/v4/personal_access_tokens/self" => reply(200, &json!({ "scopes": [scope] })),
            _ => reply(200, &json!([discussion("a", false)])),
        })
        .0
    };
    let may = |bench: &Bench| {
        let found = read(bench).unwrap();
        (found.discussions[0].may_resolve, found.discussions[0].may_reply)
    };
    assert_eq!(may(&open(false, "api")), (false, true));
    assert_eq!(may(&open(true, "read_api")), (false, false));
    let blocked = |bench: &Bench| read(bench).unwrap().comments_blocked;
    assert_eq!(blocked(&open(true, "api")), None);
    let why = blocked(&open(true, "read_api")).unwrap();
    assert!(why.contains("needs the api scope"), "{why}");
    let (locked, _) = bench(|_, path, _| match path {
        "/api/graphql" => rights_to(false, false),
        "/api/v4/personal_access_tokens/self" => reply(200, &json!({ "scopes": ["api"] })),
        _ => reply(200, &json!([])),
    });
    assert!(blocked(&locked).unwrap().contains("does not let you comment"));
    // Without GraphQL the server tells when it is asked to.
    let (plain, _) = bench(|_, path, _| match path {
        "/api/graphql" => reply(404, &json!({})),
        "/api/v4/user" => reply(200, &json!({ "username": "me" })),
        "/api/v4/personal_access_tokens/self" => reply(404, &json!({})),
        _ => reply(200, &json!([discussion("a", false)])),
    });
    assert_eq!(may(&plain), (true, true));
}

#[test]
fn a_discussion_is_resolved_and_opened_again_as_the_server_says() {
    let (stand, asked) = bench(|method, path, body| match (method, path) {
        ("PUT", path) => {
            assert_eq!(path, format!("{UNDER}/a"));
            reply(200, &discussion("a", body.unwrap()["resolved"] == true))
        }
        ("GET", "/api/v4/user") => reply(200, &json!({ "username": "me" })),
        other => panic!("unexpected {other:?}"),
    });
    assert!(resolve(&stand, true).unwrap().is_resolved());
    assert!(!resolve(&stand, false).unwrap().is_resolved());
    assert!(asked.lock().unwrap().iter().all(|one| !one.starts_with("POST")));

    let (refusing, _) = bench(|_, _, _| reply(403, &json!({ "message": "403 Forbidden" })));
    let error = resolve(&refusing, true).unwrap_err();
    assert!(error.contains("does not let you resolve"), "{error}");
}

#[test]
fn a_lost_answer_to_a_resolution_is_read_from_the_server() {
    let (stand, asked) = bench(|method, path, _| match (method, path) {
        ("PUT", _) => reply(502, &json!({})),
        ("GET", "/api/v4/user") => reply(200, &json!({ "username": "me" })),
        ("GET", _) => reply(200, &discussion("a", true)),
        other => panic!("unexpected {other:?}"),
    });
    assert!(resolve(&stand, true).unwrap().is_resolved());
    let puts = asked.lock().unwrap().iter().filter(|one| one.starts_with("PUT")).count();
    assert_eq!(puts, 1);
}
