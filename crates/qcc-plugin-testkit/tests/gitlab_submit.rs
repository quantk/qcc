//! Comments sent to the author together, and approvals, through the gitlab plugin on the
//! real wasm host. The test plays a GitLab that keeps drafts, notes and approvals.

use std::sync::{Arc, Mutex, MutexGuard};

use qcc_domain::{
    ApprovalOutcome, BegunComment, CommentOutcome, CommentTarget, DiffLine, ReviewApproval,
    ReviewState, SubmissionOutcome, Submitted, SubmittedComment,
};
use qcc_plugin_host::services::{KvStore, MemoryKv};
use qcc_plugin_host::{Outcome, PluginRequest, ReviewRequest};
use qcc_plugin_testkit::{Bench, HttpReply, HttpRequest, SecretValue, ThreadsAnswer, ThreadsCall};
use serde_json::{Value, json};

const HOST: &str = "https://gitlab.example.com";
const ID: &str = "https://gitlab.example.com/shop/api!7";
const MR: &str = "/projects/shop%2Fapi/merge_requests/7";
const URL: &str = "https://gitlab.example.com/shop/api/-/merge_requests/7";

type Answer = Result<HttpReply, String>;
/// Answers in the server's place, or changes something behind the user's back.
type Trick = Arc<dyn Fn(&mut Server, &str, &str) -> Option<Answer> + Send + Sync>;

type Change = fn(&mut Server);

fn reply(status: u16, value: &Value) -> Answer {
    Ok(HttpReply { status, headers: Vec::new(), body: value.to_string().into_bytes() })
}

fn nothing(status: u16) -> Answer {
    Ok(HttpReply { status, headers: Vec::new(), body: Vec::new() })
}

struct Server {
    head: String,
    state: String,
    auto_merge: bool,
    drafts: Vec<Value>,
    /// Texts, with their ids.
    notes: Vec<(u64, String)>,
    last_id: u64,
    approved: bool,
    can_approve: bool,
    required: Option<u32>,
    scopes: Value,
    /// What was written: the method, the path and the body.
    written: Vec<(String, String, Value)>,
    trick: Option<Trick>,
}

impl Server {
    fn draft(&mut self, note: &str) -> u64 {
        self.last_id += 1;
        self.drafts.push(json!({ "id": self.last_id, "note": note }));
        self.last_id
    }

    fn answer(&mut self, method: &str, path: &str, body: Value) -> Answer {
        if method != "GET" {
            self.written.push((method.into(), path.into(), body.clone()));
        }
        if let Some(trick) = self.trick.clone()
            && let Some(answer) = trick(self, method, path)
        {
            return answer;
        }
        match (method, path.split('?').next().unwrap()) {
            ("GET", "/user") => reply(200, &json!({ "username": "me" })),
            ("GET", "/personal_access_tokens/self") => {
                reply(200, &json!({ "scopes": self.scopes }))
            }
            ("GET", MR) => reply(
                200,
                &json!({
                    "iid": 7, "state": self.state, "sha": self.head, "web_url": URL,
                    "merge_when_pipeline_succeeds": self.auto_merge,
                    "diff_refs": { "base_sha": "b", "start_sha": "s", "head_sha": self.head },
                }),
            ),
            (_, path) => {
                self.under(method, path.strip_prefix(MR).expect("the merge request"), body)
            }
        }
    }

    fn under(&mut self, method: &str, path: &str, body: Value) -> Answer {
        match (method, path) {
            ("GET", "/draft_notes") => reply(200, &json!(self.drafts)),
            ("POST", "/draft_notes") => {
                let id = self.draft(body["note"].as_str().unwrap());
                let line = body["position"]["new_line"].as_u64();
                let code = line.filter(|line| *line < 100).map(|line| format!("c_{line}"));
                let draft = self.drafts.last_mut().unwrap();
                draft["line_code"] = json!(code);
                assert_eq!(draft["id"], id);
                reply(201, draft)
            }
            ("POST", "/draft_notes/bulk_publish") => {
                for draft in std::mem::take(&mut self.drafts) {
                    self.last_id += 1;
                    self.notes.push((self.last_id, draft["note"].as_str().unwrap().into()));
                }
                nothing(204)
            }
            ("DELETE", path) => {
                let id: u64 = path.strip_prefix("/draft_notes/").unwrap().parse().unwrap();
                let before = self.drafts.len();
                self.drafts.retain(|draft| draft["id"] != id);
                nothing(if self.drafts.len() < before { 204 } else { 404 })
            }
            ("GET", "/notes") => {
                let note = |(id, body): &(u64, String)| {
                    json!({ "id": id, "body": body, "author": { "username": "me" },
                            "created_at": "2099-01-01T00:00:00Z" })
                };
                reply(200, &json!(self.notes.iter().rev().map(note).collect::<Vec<_>>()))
            }
            ("POST", "/discussions") => {
                self.last_id += 1;
                self.notes.push((self.last_id, body["body"].as_str().unwrap().into()));
                reply(201, &json!({ "notes": [{ "id": self.last_id }] }))
            }
            ("GET", "/approvals") => {
                let by = if self.approved { json!([{ "user": {} }]) } else { json!([]) };
                let mut approvals = json!({
                    "user_has_approved": self.approved, "approved_by": by,
                    "user_can_approve": self.can_approve && !self.approved,
                });
                if let Some(required) = self.required {
                    approvals["approvals_required"] = json!(required);
                }
                reply(200, &approvals)
            }
            ("POST", "/approve") if body["sha"] != self.head => {
                reply(409, &json!({ "message": "SHA does not match HEAD of source branch" }))
            }
            ("POST", "/approve") if self.approved || !self.can_approve => {
                reply(401, &json!({ "message": "401 Unauthorized" }))
            }
            ("POST", "/approve") => {
                self.approved = true;
                reply(201, &json!({}))
            }
            ("POST", "/unapprove") => {
                let was = std::mem::replace(&mut self.approved, false);
                nothing(if was { 201 } else { 404 })
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    fn texts(&self) -> Vec<&str> {
        self.notes.iter().map(|(_, text)| text.as_str()).collect()
    }

    fn wrote(&self, path: &str) -> Vec<&Value> {
        let path = format!("{MR}{path}");
        self.written.iter().filter(|written| written.1 == path).map(|written| &written.2).collect()
    }
}

/// What the plugin keeps, for the next run of it.
#[derive(Clone, Default)]
struct Kv(Arc<Mutex<MemoryKv>>);

impl KvStore for Kv {
    fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, String> {
        self.0.lock().unwrap().get(key)
    }
    fn put(&mut self, key: &str, value: &[u8]) -> Result<(), String> {
        self.0.lock().unwrap().put(key, value)
    }
    fn remove(&mut self, key: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(key)
    }
    fn keys(&mut self, prefix: &str) -> Result<Vec<String>, String> {
        self.0.lock().unwrap().keys(prefix)
    }
}

struct Stand {
    server: Arc<Mutex<Server>>,
    kv: Kv,
    bench: Bench,
}

fn plugin(server: &Arc<Mutex<Server>>, kv: &Kv) -> Bench {
    let server = server.clone();
    let bench = Bench::bundled("gitlab")
        .kv(kv.clone())
        .daemon(|call| match call {
            ThreadsCall::Secret { .. } => {
                Ok(ThreadsAnswer::Secret(Some(SecretValue::new("glpat-1"))))
            }
            other => Err(format!("unexpected {other:?}")),
        })
        .network(move |request: &HttpRequest| {
            let path = request.url.strip_prefix(HOST).and_then(|path| path.strip_prefix("/api/v4"));
            let body = request.body.as_ref().map(|body| serde_json::from_slice(body).unwrap());
            server.lock().unwrap().answer(&request.method, path.unwrap(), body.unwrap_or_default())
        })
        .build();
    bench.post(PluginRequest::Settings(vec![("instances".into(), HOST.into())]));
    bench
}

impl Stand {
    fn new() -> Self {
        let server = Arc::new(Mutex::new(Server {
            head: "h".into(),
            state: "opened".into(),
            auto_merge: false,
            drafts: Vec::new(),
            notes: Vec::new(),
            last_id: 10,
            approved: false,
            can_approve: true,
            required: None,
            scopes: json!(["api"]),
            written: Vec::new(),
            trick: None,
        }));
        let kv = Kv::default();
        let bench = plugin(&server, &kv);
        Self { server, kv, bench }
    }

    fn server(&self) -> MutexGuard<'_, Server> {
        self.server.lock().unwrap()
    }

    /// `trick` sees every request before the server does.
    fn trick(
        &self,
        trick: impl Fn(&mut Server, &str, &str) -> Option<Answer> + Send + Sync + 'static,
    ) {
        self.server().trick = Some(Arc::new(trick));
    }

    fn call(&self, request: ReviewRequest) -> Result<Outcome, String> {
        self.bench.call(PluginRequest::Review(request)).map_err(|error| error.to_string())
    }

    fn begun(&self) -> Vec<BegunComment> {
        match self.call(ReviewRequest::Begun { id: ID.into() }) {
            Ok(Outcome::ReviewBegun(begun)) => begun,
            other => panic!("not told what is begun: {other:?}"),
        }
    }

    fn submit(
        &self,
        comments: Vec<SubmittedComment>,
        begun: Vec<BegunComment>,
        approve: bool,
    ) -> Result<SubmissionOutcome, String> {
        let (id, head) = (ID.into(), "h".into());
        match self.call(ReviewRequest::Submit { id, head, comments, begun, approve })? {
            Outcome::ReviewSubmitted(outcome) => Ok(outcome),
            other => panic!("not told what became of them: {other:?}"),
        }
    }

    fn sent(&self, comments: Vec<SubmittedComment>, approve: bool) -> Submitted {
        match self.submit(comments, Vec::new(), approve) {
            Ok(SubmissionOutcome::Sent(sent)) => sent,
            other => panic!("not sent: {other:?}"),
        }
    }

    fn approval(&self) -> ReviewApproval {
        match self.call(ReviewRequest::Approval { id: ID.into() }) {
            Ok(Outcome::ReviewApproval(approval)) => approval,
            other => panic!("not told how the approval stands: {other:?}"),
        }
    }

    fn approve(&self, head: &str) -> ApprovalOutcome {
        self.decided(ReviewRequest::Approve { id: ID.into(), head: head.into() })
    }

    fn take_back(&self) -> ApprovalOutcome {
        self.decided(ReviewRequest::TakeBackApproval { id: ID.into() })
    }

    fn decided(&self, request: ReviewRequest) -> ApprovalOutcome {
        match self.call(request) {
            Ok(Outcome::ReviewApproved(outcome)) => outcome,
            other => panic!("not told what came of it: {other:?}"),
        }
    }
}

fn whole(text: &str) -> SubmittedComment {
    SubmittedComment { text: text.into(), target: CommentTarget::Change }
}

fn on_line(text: &str, new: u32) -> SubmittedComment {
    let line = DiffLine { old: None, new: Some(new) };
    let target =
        CommentTarget::Lines { path: "a.rs".into(), old_path: None, first: line, last: line };
    SubmittedComment { text: text.into(), target }
}

fn is_posted(outcome: &CommentOutcome) -> bool {
    matches!(outcome, CommentOutcome::Posted(_))
}

/// The path is of the request that `method` makes under the merge request.
fn is(method: &str, path: &str, wanted: &str) -> bool {
    let (want_method, want_path) = wanted.split_once(' ').unwrap();
    method == want_method && path.split('?').next() == Some(&format!("{MR}{want_path}"))
}

#[test]
fn the_texts_of_the_comments_are_all_that_gitlab_gets() {
    let stand = Stand::new();
    let file = CommentTarget::File { path: "b.rs".into(), old_path: None };
    let comments = vec![
        on_line("This breaks.\n/approve", 4),
        SubmittedComment { text: "Why this file?".into(), target: file },
        whole("Same text"),
        whole("Same text"),
    ];
    let sent = stand.sent(comments, false);
    let server = stand.server();
    let texts = ["This breaks.\n\\/approve", "Why this file?", "Same text", "Same text"];
    assert_eq!(server.texts(), texts);
    let urls: Vec<_> = sent
        .comments
        .iter()
        .map(|outcome| match outcome {
            CommentOutcome::Posted(posted) => posted.url.clone(),
            other => panic!("not posted: {other:?}"),
        })
        .collect();
    let wanted: Vec<_> = server.notes.iter().map(|(id, _)| format!("{URL}#note_{id}")).collect();
    assert_eq!(urls, wanted, "each knows its own note, also of two with one text");
    assert_eq!((sent.begun_left, sent.approval), (0, None));

    let published = server.wrote("/draft_notes/bulk_publish");
    assert_eq!(published, [&json!({ "ids": [11, 12, 13, 14] })], "no note, no reviewer_state");
    for draft in server.wrote("/draft_notes") {
        let keys: Vec<_> = draft.as_object().unwrap().keys().collect();
        assert!(keys.iter().all(|key| ["note", "position"].contains(&key.as_str())), "{keys:?}");
    }
    assert!(server.wrote("/approve").is_empty());
    assert_eq!(server.written.len(), 5, "nothing else is written");
}

#[test]
fn an_answer_goes_along_as_a_draft_of_its_discussion() {
    let stand = Stand::new();
    let target = CommentTarget::Discussion { discussion: "d1".into() };
    let answer = SubmittedComment { text: "Agreed.".into(), target };
    let sent = stand.sent(vec![whole("One"), answer], false);
    let discussions = sent.comments.iter().map(|outcome| match outcome {
        CommentOutcome::Posted(posted) => posted.discussion.as_deref(),
        other => panic!("not posted: {other:?}"),
    });
    assert_eq!(discussions.collect::<Vec<_>>(), [None, Some("d1")]);
    let server = stand.server();
    let drafts = server.wrote("/draft_notes");
    let expected = json!({ "note": "Agreed.", "in_reply_to_discussion_id": "d1" });
    assert_eq!(drafts, [&json!({ "note": "One" }), &expected]);
}

#[test]
fn drafts_from_the_site_go_along_only_as_the_user_saw_them() {
    let stand = Stand::new();
    let id = stand.server().draft("Begun on the site");
    let begun = stand.begun();
    assert_eq!(begun.len(), 1);
    assert_eq!(
        (begun[0].id.clone(), begun[0].text.as_str()),
        (id.to_string(), "Begun on the site")
    );

    // Edited, taken away and one more: none of them is what the user saw.
    stand.server().drafts[0]["note"] = json!("Edited");
    let outcome = stand.submit(vec![whole("a")], begun.clone(), false);
    assert_eq!(outcome, Ok(SubmissionOutcome::BegunChanged));
    assert!(stand.server().written.is_empty(), "nothing was even uploaded");
    assert_eq!(stand.submit(vec![whole("a")], Vec::new(), false), outcome);

    let begun = stand.begun();
    match stand.submit(vec![whole("a")], begun, false) {
        Ok(SubmissionOutcome::Sent(sent)) => assert!(sent.comments.iter().all(is_posted)),
        other => panic!("not sent: {other:?}"),
    }
    assert_eq!(stand.server().texts(), ["Edited", "a"]);
}

#[test]
fn a_change_behind_the_users_back_stops_it_and_only_our_drafts_go() {
    let changes: [(Change, SubmissionOutcome, usize); 3] = [
        (
            |server| {
                server.draft("Another tab");
            },
            SubmissionOutcome::BegunChanged,
            2,
        ),
        (|server| server.head = "h2".into(), SubmissionOutcome::Behind, 1),
        (|server| server.state = "merged".into(), SubmissionOutcome::Over(ReviewState::Merged), 1),
    ];
    for (change, outcome, left) in changes {
        let stand = Stand::new();
        stand.server().draft("Mine");
        let begun = stand.begun();
        stand.trick(move |server, method, path| {
            if is(method, path, "POST /draft_notes") && server.drafts.len() == 2 {
                change(server);
            }
            None
        });
        assert_eq!(stand.submit(vec![whole("a"), whole("b")], begun, true), Ok(outcome));
        let server = stand.server();
        assert!(server.notes.is_empty() && !server.approved);
        assert_eq!(server.drafts.len(), left, "{:?}", server.drafts);
        assert!(server.drafts.iter().all(|draft| draft["note"] != "a" && draft["note"] != "b"));
    }
}

#[test]
fn an_upload_that_fails_takes_ours_away_and_says_that_nothing_was_sent() {
    let answers: [fn() -> Answer; 3] = [
        || Err("the connection broke".into()),
        || reply(502, &json!({})),
        || reply(403, &json!({ "error": "insufficient_scope" })),
    ];
    for answer in answers {
        let stand = Stand::new();
        stand.server().draft("Mine");
        let begun = stand.begun();
        stand.trick(move |server, method, path| {
            let second = is(method, path, "POST /draft_notes") && server.drafts.len() == 2;
            second.then(answer)
        });
        stand.submit(vec![whole("a"), whole("b")], begun, false).unwrap_err();
        let server = stand.server();
        assert_eq!(server.drafts.len(), 1);
        assert_eq!(server.drafts[0]["note"], "Mine");
        assert!(server.notes.is_empty());
    }
}

#[test]
fn a_draft_whose_upload_was_not_answered_is_ours_as_well() {
    let stand = Stand::new();
    stand.trick(|server, method, path| {
        is(method, path, "POST /draft_notes").then(|| {
            server.draft("a");
            Err("the connection broke".into())
        })
    });
    stand.submit(vec![whole("a")], Vec::new(), false).unwrap_err();
    assert!(stand.server().drafts.is_empty());

    // It arrives later still, and is no draft of the user's.
    stand.server().trick = None;
    stand.server().draft("a");
    assert!(stand.begun().is_empty());
    assert!(stand.server().drafts.is_empty());
    assert!(stand.sent(vec![whole("a")], false).comments.iter().all(is_posted));
    assert_eq!(stand.server().texts(), ["a"]);
}

#[test]
fn one_comment_that_cannot_be_sent_holds_the_others_and_the_approval() {
    let stand = Stand::new();
    let sent = stand.sent(vec![whole("a"), on_line("b", 200), whole("c")], true);
    assert_eq!(sent.comments[0], CommentOutcome::Held);
    assert!(matches!(sent.comments[1], CommentOutcome::Misplaced(_)), "{sent:?}");
    assert_eq!(sent.comments[2], CommentOutcome::Held);
    assert_eq!(sent.approval, None);
    let server = stand.server();
    assert!(server.drafts.is_empty() && server.notes.is_empty() && !server.approved);
}

#[test]
fn what_gitlab_did_not_publish_is_not_sent_and_nothing_is_approved() {
    let stand = Stand::new();
    stand.trick(|server, method, path| {
        is(method, path, "POST /draft_notes/bulk_publish").then(|| {
            let left = server.drafts.pop().unwrap();
            let published = server.drafts.pop().unwrap();
            server.notes.push((90, published["note"].as_str().unwrap().into()));
            let id = left["id"].clone();
            server.drafts.push(left);
            reply(200, &json!({ "unpublished_drafts": [{ "id": id, "error": "no such line" }] }))
        })
    });
    let sent = stand.sent(vec![whole("a"), whole("b")], true);
    assert!(is_posted(&sent.comments[0]), "{sent:?}");
    let why = CommentOutcome::Refused("GitLab did not publish it: no such line".into());
    assert_eq!(sent.comments[1], why);
    assert_eq!(sent.approval, None);
    let server = stand.server();
    assert!(server.drafts.is_empty(), "it is a draft here again, not there");
    assert!(!server.approved);
}

fn find(stand: &Stand, text: &str) -> Option<String> {
    let (id, text) = (ID.into(), text.into());
    match stand.call(ReviewRequest::FindComment { id, text, since: 1, known: Vec::new() }) {
        Ok(Outcome::ReviewCommentFound(found)) => found.map(|found| found.id),
        other => panic!("not told whether it is there: {other:?}"),
    }
}

#[test]
fn a_lost_answer_to_the_publishing_is_looked_up_and_never_repeated() {
    for published in [true, false] {
        let stand = Stand::new();
        stand.trick(move |server, method, path| {
            is(method, path, "POST /draft_notes/bulk_publish").then(|| {
                if published {
                    let _ = server.under("POST", "/draft_notes/bulk_publish", Value::Null);
                }
                Err("the connection broke".into())
            })
        });
        let sent = stand.sent(vec![whole("a")], true);
        assert!(matches!(sent.comments[0], CommentOutcome::Unsure(_)), "{sent:?}");
        assert_eq!(sent.approval, None);
        assert_eq!(find(&stand, "a").is_some(), published);
        let server = stand.server();
        assert!(server.drafts.is_empty(), "it cannot come out later");
        assert_eq!(server.wrote("/draft_notes/bulk_publish").len(), 1);
        assert!(!server.approved);
    }
}

#[test]
fn drafts_left_by_a_daemon_that_stopped_go_and_are_not_sent_twice() {
    let stand = Stand::new();
    stand.server().draft("Mine");
    let begun = stand.begun();
    // As if it were killed: nothing of ours can be taken away.
    stand.trick(|_, method, path| {
        let ends = method == "DELETE" || is(method, path, "POST /draft_notes/bulk_publish");
        ends.then(|| Err("the connection broke".into()))
    });
    let _ = stand.submit(vec![whole("a"), whole("b")], begun, false);
    assert_eq!(stand.server().drafts.len(), 3);

    let bench = plugin(&stand.server, &stand.kv);
    let next = Stand { server: stand.server.clone(), kv: stand.kv.clone(), bench };
    // While they stay, nothing of theirs is shown as the user's and nothing is published.
    let begun = next.begun();
    assert_eq!(begun.len(), 1);
    assert_eq!(begun[0].text, "Mine");
    next.submit(vec![whole("a")], begun.clone(), false).unwrap_err();
    assert!(next.server().notes.is_empty());

    next.server().trick = None;
    assert_eq!(find(&next, "a"), None);
    assert_eq!(next.server().drafts.len(), 1);
    next.submit(vec![whole("a"), whole("b")], begun, false).unwrap();
    assert_eq!(next.server().texts(), ["Mine", "a", "b"]);
}

#[test]
fn a_server_without_drafts_gets_the_comments_one_by_one() {
    let without: [&str; 3] =
        ["GET /draft_notes", "POST /draft_notes", "POST /draft_notes/bulk_publish"];
    for missing in without {
        let stand = Stand::new();
        stand.trick(move |_, method, path| is(method, path, missing).then(|| nothing(404)));
        let sent = stand.sent(vec![whole("a\n/close"), on_line("b", 4)], true);
        assert!(sent.comments.iter().all(is_posted), "{missing}: {sent:?}");
        assert_eq!(sent.approval, Some(ApprovalOutcome::Done));
        let server = stand.server();
        assert_eq!(server.texts(), ["a\n\\/close", "b"]);
        assert!(server.drafts.is_empty());
    }

    let stand = Stand::new();
    stand.trick(|server, method, path| {
        let refused = is(method, path, "POST /discussions") && server.notes.len() == 1;
        if refused {
            return Some(reply(400, &json!({ "message": "too long" })));
        }
        path.contains("/draft_notes").then(|| nothing(404))
    });
    let sent = stand.sent(vec![whole("a"), whole("b"), whole("c")], true);
    assert!(is_posted(&sent.comments[0]));
    assert!(matches!(sent.comments[1], CommentOutcome::Refused(_)), "{sent:?}");
    assert_eq!(sent.comments[2], CommentOutcome::Held);
    assert_eq!(sent.approval, None);
}

#[test]
fn the_approval_comes_after_the_comments_and_says_what_came_of_it() {
    let stand = Stand::new();
    let sent = stand.sent(vec![whole("a")], true);
    assert_eq!(sent.approval, Some(ApprovalOutcome::Done));
    let last = stand.server().written.last().cloned().unwrap();
    assert_eq!((last.1, last.2), (format!("{MR}/approve"), json!({ "sha": "h" })));

    // The author pushes right after the comments.
    let stand = Stand::new();
    stand.trick(|server, method, path| {
        if is(method, path, "GET /notes") {
            server.head = "h2".into();
        }
        None
    });
    let sent = stand.sent(vec![whole("a")], true);
    assert!(is_posted(&sent.comments[0]));
    assert_eq!(sent.approval, Some(ApprovalOutcome::Behind));
    assert!(!stand.server().approved);
}

#[test]
fn an_approval_is_of_one_commit_and_can_be_taken_back() {
    let stand = Stand::new();
    assert_eq!(stand.approve("old"), ApprovalOutcome::Behind);
    assert_eq!(stand.approve("h"), ApprovalOutcome::Done);
    assert!(stand.approval().by_me);
    assert_eq!(stand.approve("h"), ApprovalOutcome::Done, "approved already, on the site say");
    assert_eq!(stand.take_back(), ApprovalOutcome::Done);
    assert_eq!(stand.take_back(), ApprovalOutcome::Done);
    assert!(!stand.approval().by_me);

    // Commits that arrive between the look and the request.
    stand.trick(|server, method, path| {
        if is(method, path, "POST /approve") {
            server.head = "h2".into();
        }
        None
    });
    assert_eq!(stand.approve("h"), ApprovalOutcome::Behind);

    stand.server().trick = None;
    stand.server().state = "closed".into();
    let closed = ApprovalOutcome::Refused { message: "The merge request is closed".into() };
    assert_eq!(stand.approve("h2"), closed);
    assert!(!stand.server().approved);
}

#[test]
fn a_lost_answer_to_an_approval_is_read_from_the_server() {
    for arrived in [true, false] {
        let stand = Stand::new();
        stand.trick(move |server, method, path| {
            is(method, path, "POST /approve").then(|| {
                server.approved = arrived;
                Err("the connection broke".into())
            })
        });
        let outcome = stand.approve("h");
        assert_eq!(outcome == ApprovalOutcome::Done, arrived, "{outcome:?}");
        assert_eq!(stand.server().wrote("/approve").len(), 1);
    }
    let stand = Stand::new();
    stand.trick(|_, method, path| {
        let silent = is(method, path, "POST /approve") || is(method, path, "GET /approvals");
        silent.then(|| Err("the connection broke".into()))
    });
    assert!(matches!(stand.approve("h"), ApprovalOutcome::Unsure { .. }));
}

#[test]
fn whether_the_user_may_approve_is_what_the_server_says() {
    let stand = Stand::new();
    let approval = stand.approval();
    assert_eq!((approval.blocked, approval.required, approval.auto_merge), (None, None, false));

    stand.server().auto_merge = true;
    stand.server().required = Some(2);
    let approval = stand.approval();
    assert_eq!((approval.given, approval.required, approval.auto_merge), (0, Some(2), true));

    stand.server().scopes = json!(["read_api"]);
    assert!(stand.approval().blocked.unwrap().contains("needs the api scope"));
    stand.server().can_approve = false;
    assert!(stand.approval().blocked.unwrap().contains("does not let you approve"));
    stand.server().state = "merged".into();
    let approval = stand.approval();
    assert_eq!(approval.blocked.as_deref(), Some("The merge request is merged"));
    assert_eq!(approval.state, ReviewState::Merged);
}
