//! Comments to the author through the gitlab plugin on the real wasm host, the test
//! playing the GitLab server.

use std::sync::{Arc, Mutex};

use qcc_domain::{CommentOutcome, CommentTarget, DiffLine, PostedComment, ReviewState};
use qcc_plugin_host::{Outcome, PluginRequest, ReviewRequest};
use qcc_plugin_testkit::{Bench, HttpReply, HttpRequest, SecretValue, ThreadsAnswer, ThreadsCall};
use serde_json::{Value, json};

const HOST: &str = "https://gitlab.example.com";
const ID: &str = "https://gitlab.example.com/shop/api!7";
const DETAIL: &str = "/projects/shop%2Fapi/merge_requests/7";
const POST: &str = "/projects/shop%2Fapi/merge_requests/7/discussions";

type Answer = Result<HttpReply, String>;

fn reply(status: u16, value: &Value) -> Answer {
    Ok(HttpReply { status, headers: Vec::new(), body: value.to_string().into_bytes() })
}

fn request(state: &str, head: &str) -> Answer {
    reply(
        200,
        &json!({
            "iid": 7, "state": state, "sha": head, "web_url": format!("{HOST}/shop/api/-/merge_requests/7"),
            "diff_refs": { "base_sha": "b", "start_sha": "s", "head_sha": head },
        }),
    )
}

/// An open merge request at `h`; `written` answers what is written to it.
fn open(written: impl Fn(&Value) -> Answer + Send + Sync + 'static) -> Bench {
    bench(move |path, body| match (path, body) {
        (DETAIL, None) => request("opened", "h"),
        (POST, Some(body)) => written(&body),
        other => panic!("unexpected {other:?}"),
    })
}

fn bench(server: impl Fn(&str, Option<Value>) -> Answer + Send + Sync + 'static) -> Bench {
    let bench = Bench::bundled("gitlab")
        .daemon(|call| match call {
            ThreadsCall::Secret { .. } => {
                Ok(ThreadsAnswer::Secret(Some(SecretValue::new("glpat-1"))))
            }
            other => Err(format!("unexpected {other:?}")),
        })
        .network(move |request: &HttpRequest| {
            let path = request.url.strip_prefix(HOST).and_then(|path| path.strip_prefix("/api/v4"));
            let body = request.body.as_ref().map(|body| serde_json::from_slice(body).unwrap());
            assert_eq!(request.method, if body.is_some() { "POST" } else { "GET" });
            server(path.expect("the server of the review"), body)
        })
        .build();
    bench.post(PluginRequest::Settings(vec![("instances".into(), HOST.into())]));
    bench
}

fn line(old: Option<u32>, new: Option<u32>) -> DiffLine {
    DiffLine { old, new }
}

fn lines(first: DiffLine, last: DiffLine) -> CommentTarget {
    CommentTarget::Lines { path: "a.rs".into(), old_path: None, first, last }
}

fn send(bench: &Bench, text: &str, target: CommentTarget) -> Result<CommentOutcome, String> {
    let (id, head, text) = (ID.into(), "h".into(), text.into());
    let request = ReviewRequest::Comment { id, head, text, target };
    match bench.call(PluginRequest::Review(request)) {
        Ok(Outcome::ReviewComment(outcome)) => Ok(outcome),
        Ok(other) => panic!("not told what became of it: {other:?}"),
        Err(error) => Err(error.to_string()),
    }
}

fn posts(bench: &Bench) -> usize {
    bench.take_requests().iter().filter(|request| request.method == "POST").count()
}

#[test]
fn a_comment_goes_to_its_line_with_nothing_that_gitlab_would_run() {
    let written = Arc::new(Mutex::new(Vec::new()));
    let kept = written.clone();
    let bench = open(move |body| {
        kept.lock().unwrap().push(body.clone());
        reply(201, &json!({ "id": "d", "notes": [{ "id": 31 }] }))
    });
    let added = line(None, Some(4));
    let outcome = send(&bench, "This breaks.\n/approve", lines(added, added)).unwrap();
    let url = format!("{HOST}/shop/api/-/merge_requests/7#note_31");
    assert_eq!(
        outcome,
        CommentOutcome::Posted(PostedComment {
            id: "31".into(),
            url,
            discussion: Some("d".into())
        })
    );
    let written = written.lock().unwrap();
    let [body] = written.as_slice() else { panic!("sent more than once: {written:?}") };
    assert_eq!(body["body"], "This breaks.\n\\/approve");
    assert_eq!(body["position"]["new_line"], 4);
    assert_eq!(body["position"]["head_sha"], "h");
}

#[test]
fn lines_have_an_address_in_the_project_the_change_is_made_to() {
    let bench = bench(|_, _| panic!("the server is not needed for that"));
    let url = |id: &str, commit: &str, path: &str, first, last| {
        let (id, commit, path) = (id.into(), commit.into(), path.into());
        let request = ReviewRequest::LinesUrl { id, commit, path, first, last };
        match bench.call(PluginRequest::Review(request)) {
            Ok(Outcome::ReviewLinesUrl(url)) => url,
            other => panic!("no address: {other:?}"),
        }
    };
    let commit = "0123456789abcdef0123456789abcdef01234567";
    let blob = format!("{HOST}/shop/api/-/blob/{commit}");
    assert_eq!(
        url(ID, commit, "docs/a (b)#.md", 28, 38).unwrap(),
        format!("{blob}/docs/a%20%28b%29%23.md?plain=1#L28-38")
    );
    assert_eq!(url(ID, commit, "a.rs", 4, 4).unwrap(), format!("{blob}/a.rs?plain=1#L4"));
    assert_eq!(url(ID, "main", "a.rs", 4, 4), None, "a branch goes on");
    assert_eq!(url("https://elsewhere.example/a!1", commit, "a.rs", 4, 4), None);
}

#[test]
fn an_answer_goes_to_its_discussion_whatever_commit_the_change_is_at() {
    let written = Arc::new(Mutex::new(Vec::new()));
    let kept = written.clone();
    let bench = bench(move |path, body| match (path, body) {
        (DETAIL, None) => request("opened", "newer"),
        (path, Some(body)) => {
            kept.lock().unwrap().push((path.to_owned(), body));
            reply(201, &json!({ "id": 32, "body": "hm" }))
        }
        other => panic!("unexpected {other:?}"),
    });
    let answer = || CommentTarget::Discussion { discussion: "d1".into() };
    let outcome = send(&bench, "Agreed.\n/close", answer()).unwrap();
    let url = format!("{HOST}/shop/api/-/merge_requests/7#note_32");
    let posted = PostedComment { id: "32".into(), url, discussion: Some("d1".into()) };
    assert_eq!(outcome, CommentOutcome::Posted(posted));
    assert_eq!(
        *written.lock().unwrap(),
        [(format!("{POST}/d1/notes"), json!({ "body": "Agreed.\n\\/close" }))]
    );
    let over = self::bench(|_, _| request("merged", "h"));
    assert_eq!(send(&over, "hm", answer()), Ok(CommentOutcome::Over(ReviewState::Merged)));
    assert_eq!(posts(&over), 0);
}

#[test]
fn nothing_is_sent_about_a_commit_or_a_change_that_is_past() {
    for (state, head, outcome) in [
        ("opened", "h2", CommentOutcome::Behind),
        ("merged", "h", CommentOutcome::Over(ReviewState::Merged)),
        ("closed", "h2", CommentOutcome::Over(ReviewState::Closed)),
    ] {
        let bench = bench(move |_, _| request(state, head));
        assert_eq!(send(&bench, "hm", CommentTarget::Change), Ok(outcome));
        assert_eq!(posts(&bench), 0);
    }
    // Commits are there, and GitLab has no diff of them yet.
    let bench = bench(|_, _| {
        reply(
            200,
            &json!({ "iid": 7, "state": "opened", "sha": "h",
            "diff_refs": { "base_sha": "b", "start_sha": "s", "head_sha": "g" } }),
        )
    });
    assert!(send(&bench, "hm", CommentTarget::Change).unwrap_err().contains("still working"));
    assert_eq!(posts(&bench), 0);
}

#[test]
fn only_a_comment_that_may_have_arrived_is_unsure() {
    let unsure =
        |outcome: Result<CommentOutcome, String>| matches!(outcome, Ok(CommentOutcome::Unsure(_)));
    let broken = open(|_| Err("the connection broke".into()));
    assert!(unsure(send(&broken, "hm", CommentTarget::Change)));
    let failing = open(|_| reply(502, &json!({})));
    assert!(unsure(send(&failing, "hm", CommentTarget::Change)));

    let unreachable = bench(|_, _| Err("no route to host".into()));
    assert!(send(&unreachable, "hm", CommentTarget::Change).unwrap_err().contains("no route"));
    let read_only = open(|_| reply(403, &json!({ "error": "insufficient_scope" })));
    let error = send(&read_only, "hm", CommentTarget::Change).unwrap_err();
    assert!(error.contains("needs the api scope"), "{error}");
    let refused = bench(|_, _| reply(401, &json!({ "message": "401 Unauthorized" })));
    assert!(send(&refused, "hm", CommentTarget::Change).unwrap_err().contains("token was refused"));
}

#[test]
fn a_place_the_server_does_not_know_is_told_apart_from_other_refusals() {
    let no_line = |_: &Value| reply(400, &json!({ "message": "line_code can't be blank" }));
    let bench = open(no_line);
    let one = line(Some(1), Some(1));
    let outcome = send(&bench, "hm", lines(one, one)).unwrap();
    assert!(matches!(outcome, CommentOutcome::Misplaced(_)), "{outcome:?}");
    assert_eq!(posts(&bench), 1);

    let too_long = open(|_| reply(400, &json!({ "message": "note is too long" })));
    assert!(send(&too_long, "hm", lines(one, one)).unwrap_err().contains("too long"));
}

#[test]
fn a_server_that_takes_no_range_gets_the_last_line_of_it() {
    let bench = open(|body| {
        if body["position"].get("line_range").is_some() {
            return reply(400, &json!({ "message": "position[line_range] is invalid" }));
        }
        assert_eq!(body["position"]["new_line"], 6);
        reply(201, &json!({ "notes": [{ "id": 5 }] }))
    });
    let outcome = send(&bench, "hm", lines(line(None, Some(4)), line(None, Some(6))));
    assert!(matches!(outcome, Ok(CommentOutcome::Posted(_))), "{outcome:?}");
}

const SENT_AT: u64 = 1_798_545_600_000;

fn find(bench: &Bench, text: &str, known: &[&str]) -> Result<Option<PostedComment>, String> {
    let known = known.iter().map(|id| (*id).to_owned()).collect();
    let request =
        ReviewRequest::FindComment { id: ID.into(), text: text.into(), since: SENT_AT, known };
    match bench.call(PluginRequest::Review(request)) {
        Ok(Outcome::ReviewCommentFound(found)) => Ok(found),
        Ok(other) => panic!("not told whether it is there: {other:?}"),
        Err(error) => Err(error.to_string()),
    }
}

#[test]
fn a_lost_comment_is_found_by_its_author_text_and_time() {
    let bench = bench(|path, body| {
        assert!(body.is_none(), "looking writes nothing");
        if path == "/user" {
            return reply(200, &json!({ "username": "me" }));
        }
        let note = |id: u32, author: &str, body: &str, at: &str| json!({ "id": id, "author": { "username": author }, "body": body, "created_at": at });
        let now = "2026-12-29T12:00:10.000Z";
        let (notes, next) = if path.ends_with("&page=1") {
            (json!([note(9, "ann", "hm", now), note(8, "me", "other", now)]), "2")
        } else {
            let old = "2026-12-20T12:00:00.000Z";
            (json!([note(7, "me", "hm\n\\/close", now), note(3, "me", "old", old)]), "3")
        };
        let headers = vec![("X-Next-Page".to_owned(), next.to_owned())];
        Ok(HttpReply { status: 200, headers, body: notes.to_string().into_bytes() })
    });
    let found = find(&bench, "hm\n/close", &[]).unwrap().expect("it is on the second page");
    assert_eq!(found.id, "7");
    assert_eq!(found.url, format!("{HOST}/shop/api/-/merge_requests/7#note_7"));
    // Another comment of the review, someone else's, one from long before.
    assert_eq!(find(&bench, "hm\n/close", &["7"]), Ok(None));
    assert_eq!(find(&bench, "hm", &[]), Ok(None));
    assert_eq!(find(&bench, "old", &[]), Ok(None));
}

#[test]
fn a_server_that_does_not_tell_leaves_a_lost_comment_lost() {
    let down = bench(|_, _| Err("no route to host".into()));
    assert!(find(&down, "hm", &[]).is_err());
}
