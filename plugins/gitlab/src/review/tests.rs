//! The review end to end against recorded GitLab answers and a host that only
//! remembers what it was asked.

use std::cell::RefCell;
use std::collections::HashMap;

use qcc_forge::{Context, Instance};
use qcc_plugin_sdk::http::Request;
use qcc_plugin_sdk::types::{HttpReply, HttpResponse};
use serde_json::{Value, json};

use super::diff::Side;
use super::*;

const MR: &str = include_str!("../../tests/fixtures/review_mr.json");
const FILES: &str = include_str!("../../tests/fixtures/review_diffs.json");
const DISCUSSIONS: &str = include_str!("../../tests/fixtures/review_discussions.json");
const BASE: &str = "https://gitlab.example.com";
const PROJECT: &str = "group/sub/project";
const THREAD: &str = "thr_1";

#[derive(Default)]
struct Fake {
    sent: Vec<(u64, Request)>,
    kv: RefCell<HashMap<String, Vec<u8>>>,
    told: RefCell<Vec<String>>,
    next: u64,
    token: Option<String>,
}

impl Fake {
    fn new() -> Self {
        Self { token: Some("secret-token".into()), ..Self::default() }
    }

    /// The requests sent so far with this method, as `METHOD url`.
    fn log(&self) -> Vec<String> {
        self.sent.iter().map(|(_, r)| format!("{} {}", r.method, r.url.replace(BASE, ""))).collect()
    }

    fn posts(&self) -> Vec<&Request> {
        self.sent.iter().map(|(_, r)| r).filter(|r| r.method == "POST").collect()
    }

    fn id_of(&self, needle: &str) -> u64 {
        self.sent
            .iter()
            .rev()
            .find(|(_, r)| {
                r.url.ends_with(needle) || r.url.split('?').next().unwrap().ends_with(needle)
            })
            .map(|(id, _)| *id)
            .unwrap_or_else(|| panic!("no request for {needle}: {:?}", self.log()))
    }
}

impl Host for Fake {
    fn token(&self, _: &str, _: &str) -> Result<Option<String>, String> {
        Ok(self.token.clone())
    }
    fn send(&mut self, request: Request) -> Result<u64, String> {
        self.next += 1;
        self.sent.push((self.next, request));
        Ok(self.next)
    }
    fn token_works(&mut self, _: &str, _: &str) {}
    fn read(&self, key: &str) -> Option<Vec<u8>> {
        self.kv.borrow().get(key).cloned()
    }
    fn write(&self, key: &str, value: Option<&[u8]>) {
        match value {
            Some(value) => self.kv.borrow_mut().insert(key.to_owned(), value.to_vec()),
            None => self.kv.borrow_mut().remove(key),
        };
    }
    fn tell_agent(&self, _: &str, text: &str) -> Result<(), String> {
        self.told.borrow_mut().push(text.to_owned());
        Ok(())
    }
    fn redraw(&self, _: &str) {}
}

fn instances() -> Vec<Instance> {
    qcc_forge::instances::parse(
        &crate::client::FORGE,
        r#"[{"url":"https://gitlab.example.com","token":"GITLAB_WORK"}]"#,
    )
    .unwrap()
}

fn context(branch: &str) -> Context {
    Context { branch: branch.into(), project: PROJECT.into(), instance: BASE.into() }
}

fn answer(review: &mut Review, host: &mut Fake, needle: &str, status: u16, body: &str) {
    let id = host.id_of(needle);
    answer_id(review, host, id, status, body);
}

fn answer_id(review: &mut Review, host: &mut Fake, id: u64, status: u16, body: &str) {
    answer_with_id(review, host, id, status, body, Vec::new());
}

fn answer_with(
    review: &mut Review,
    host: &mut Fake,
    needle: &str,
    status: u16,
    body: &str,
    headers: Vec<(String, String)>,
) {
    let id = host.id_of(needle);
    answer_with_id(review, host, id, status, body, headers);
}

fn answer_with_id(
    review: &mut Review,
    host: &mut Fake,
    id: u64,
    status: u16,
    body: &str,
    headers: Vec<(String, String)>,
) {
    let response = HttpResponse {
        request: id,
        answer: Ok(HttpReply { status, headers, body: body.as_bytes().to_vec() }),
    };
    assert!(review.on_http_response(host, response).is_none(), "not the review's answer");
}

fn act(review: &mut Review, host: &mut Fake, branch: &str, action: &str, value: &str) {
    let instances = instances();
    let context = context(branch);
    let env = Env { instances: &instances, context: Some(&context) };
    review.action(host, THREAD, &env, &format!("{ACTION}{action}"), Some(value));
}

/// Opens !42 and answers everything it asks, as a token with `scopes` would.
fn opened(branch: &str, scopes: &[&str]) -> (Review, Fake) {
    let (mut review, mut host) = (Review::default(), Fake::new());
    act(&mut review, &mut host, branch, "open", "42");
    answer(&mut review, &mut host, "/merge_requests/42", 200, MR);
    answer(&mut review, &mut host, "/diffs", 200, FILES);
    answer(&mut review, &mut host, "/discussions", 200, DISCUSSIONS);
    answer(&mut review, &mut host, "/user", 200, r#"{"username":"alice"}"#);
    let scopes = json!({ "scopes": scopes }).to_string();
    answer(&mut review, &mut host, "/personal_access_tokens/self", 200, &scopes);
    (review, host)
}

fn session(review: &Review) -> &Session {
    review.session(THREAD).unwrap()
}

fn tree(review: &Review, branch: &str) -> String {
    let context = context(branch);
    let instances = instances();
    let env = Env { instances: &instances, context: Some(&context) };
    review.render(THREAD, &env).unwrap().to_json()
}

fn pick_cache_file(review: &mut Review, host: &mut Fake) {
    act(review, host, "x", "file", "0");
}

fn comment_form(line: &str, side: &str, text: &str) -> String {
    json!({ "line": line, "side": side, "text": text }).to_string()
}

#[test]
fn opening_reads_the_merge_request_and_never_writes() {
    let (review, host) = opened("other", &["api"]);
    assert_eq!(
        host.log(),
        [
            "GET /api/v4/projects/group%2Fsub%2Fproject/merge_requests/42",
            "GET /api/v4/projects/group%2Fsub%2Fproject/merge_requests/42/diffs?per_page=100&page=1",
            "GET /api/v4/projects/group%2Fsub%2Fproject/merge_requests/42/discussions?per_page=100&page=1",
            "GET /api/v4/user",
            "GET /api/v4/personal_access_tokens/self",
        ]
    );
    let (_, first) = &host.sent[0];
    assert!(first.headers.contains(&("PRIVATE-TOKEN".to_owned(), "secret-token".to_owned())));
    let s = session(&review);
    assert_eq!(s.files.as_ref().unwrap().len(), 4);
    assert_eq!(s.viewer.as_deref(), Some("alice"));
    assert_eq!(s.can_write, Some(true));
    let shown = tree(&review, "other");
    assert!(shown.contains("Files (4)") && shown.contains("Discussions (1 open)"), "{shown}");
}

#[test]
fn a_merge_request_is_found_by_number_or_link() {
    let instances = instances();
    let context = context("b");
    let found = |text: &str| locate(text, Some(&context), &instances);
    let expected = Located { base: BASE.into(), project: PROJECT.into(), iid: 7 };
    assert_eq!(found("7").unwrap(), expected);
    assert_eq!(found(" !7 ").unwrap(), expected);
    assert_eq!(
        found("https://gitlab.example.com/other/repo/-/merge_requests/9/diffs?x=1#note_3").unwrap(),
        Located { base: BASE.into(), project: "other/repo".into(), iid: 9 }
    );
    assert!(
        found("https://elsewhere.org/a/b/-/merge_requests/9")
            .unwrap_err()
            .contains("not a GitLab named")
    );
    assert!(found("hello").is_err());
    assert!(locate("7", None, &instances).is_err());
}

#[test]
fn a_line_comment_waits_as_a_draft_and_posts_only_after_confirmation() {
    let (mut review, mut host) = opened("other", &["api"]);
    pick_cache_file(&mut review, &mut host);
    // `+        self.load_cached();` is line 39 of the new file.
    act(&mut review, &mut host, "x", "line", &comment_form("39", "new", "Name this better."));
    let s = session(&review);
    assert_eq!(s.drafts.len(), 1);
    let Kind::Line(target) = &s.drafts[0].kind else { panic!() };
    assert_eq!((target.new_line, target.old_line), (Some(39), None));
    assert_eq!(target.quote, "        self.load_cached();");
    assert!(host.posts().is_empty(), "a draft is not a post");
    assert!(host.kv.borrow().contains_key("review/thr_1"));

    act(&mut review, &mut host, "x", "confirm", "");
    let confirm = tree(&review, "other");
    assert!(confirm.contains("Post 1 to GitLab?") && confirm.contains("as @alice"), "{confirm}");
    assert!(host.posts().is_empty(), "asking is not posting");

    act(&mut review, &mut host, "x", "publish", "1");
    // The merge request is read again first.
    assert_eq!(host.sent.last().unwrap().1.method, "GET");
    assert!(host.posts().is_empty());
    answer(&mut review, &mut host, "/merge_requests/42", 200, MR);
    let posts = host.posts();
    assert_eq!(posts.len(), 1);
    assert!(posts[0].url.ends_with("/merge_requests/42/discussions"));
    let body: Value = serde_json::from_slice(posts[0].body.as_ref().unwrap()).unwrap();
    assert_eq!(
        body,
        json!({ "body": "Name this better.", "position": {
            "position_type": "text", "base_sha": "aaaa1111", "start_sha": "bbbb2222",
            "head_sha": "9a1b2c3d4e5f", "old_path": "src/cache.rs", "new_path": "src/cache.rs",
            "new_line": 39 } })
    );
    let id = host.sent.last().unwrap().0;
    answer_id(&mut review, &mut host, id, 201, "{}");
    assert!(session(&review).drafts.is_empty());
    assert!(session(&review).notice.as_ref().unwrap().1.contains("Posted"));
    assert!(!host.kv.borrow().contains_key("review/thr_1"), "nothing left to keep");
}

#[test]
fn a_line_that_is_not_in_the_diff_is_refused() {
    let (mut review, mut host) = opened("other", &["api"]);
    pick_cache_file(&mut review, &mut host);
    act(&mut review, &mut host, "x", "line", &comment_form("500", "new", "x"));
    assert!(session(&review).drafts.is_empty());
    assert!(session(&review).notice.as_ref().unwrap().1.contains("has no new line 500"));
    act(&mut review, &mut host, "x", "line", &comment_form("abc", "new", "x"));
    assert!(session(&review).notice.as_ref().unwrap().1.contains("line number"));
    act(&mut review, &mut host, "x", "line", &comment_form("39", "new", "  "));
    assert!(session(&review).drafts.is_empty());
}

#[test]
fn a_comment_on_an_unchanged_line_carries_both_numbers() {
    let (mut review, mut host) = opened("other", &["api"]);
    pick_cache_file(&mut review, &mut host);
    act(&mut review, &mut host, "x", "line", &comment_form("38", "new", "Context."));
    act(&mut review, &mut host, "x", "line", &comment_form("39", "old", "The removed one."));
    let kinds: Vec<_> = session(&review)
        .drafts
        .iter()
        .map(|d| match &d.kind {
            Kind::Line(t) => (t.old_line, t.new_line, t.side),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(kinds, [(Some(38), Some(38), Side::New), (Some(39), None, Side::Old)]);
}

#[test]
fn a_reply_and_a_general_comment_are_posted_in_order() {
    let (mut review, mut host) = opened("other", &["api"]);
    act(&mut review, &mut host, "x", "reply:d1", "Yes, done.");
    act(&mut review, &mut host, "x", "general", "Looks good.");
    act(&mut review, &mut host, "x", "reply:gone", "x");
    assert_eq!(session(&review).drafts.len(), 2);
    act(&mut review, &mut host, "x", "confirm", "");
    act(&mut review, &mut host, "x", "publish", "1,2");
    answer(&mut review, &mut host, "/merge_requests/42", 200, MR);
    assert!(host.posts()[0].url.ends_with("/discussions/d1/notes"));
    let id = host.sent.last().unwrap().0;
    answer_id(&mut review, &mut host, id, 201, "{}");
    assert!(host.posts()[1].url.ends_with("/merge_requests/42/discussions"));
    let id = host.sent.last().unwrap().0;
    answer_id(&mut review, &mut host, id, 201, "{}");
    assert_eq!(host.posts().len(), 2);
    assert!(session(&review).drafts.is_empty());
}

#[test]
fn a_stale_confirmation_posts_nothing() {
    let (mut review, mut host) = opened("other", &["api"]);
    act(&mut review, &mut host, "x", "general", "One.");
    act(&mut review, &mut host, "x", "confirm", "");
    act(&mut review, &mut host, "x", "publish", "1,2");
    assert_eq!(host.sent.len(), 5, "no recheck and no post");
    assert!(session(&review).notice.as_ref().unwrap().1.contains("changed"));
    // A publish without asking first does nothing either.
    act(&mut review, &mut host, "x", "publish", "1");
    assert_eq!(host.sent.len(), 5);
}

#[test]
fn new_commits_stop_the_posting_and_the_drafts_follow_their_lines() {
    let (mut review, mut host) = opened("other", &["api"]);
    pick_cache_file(&mut review, &mut host);
    act(&mut review, &mut host, "x", "line", &comment_form("39", "new", "Here."));
    act(&mut review, &mut host, "x", "confirm", "");
    act(&mut review, &mut host, "x", "publish", "1");
    let moved = MR.replace("9a1b2c3d4e5f", "ffff00001111");
    answer(&mut review, &mut host, "/merge_requests/42", 200, &moved);
    assert!(host.posts().is_empty(), "the head moved: nothing is posted");
    let s = session(&review);
    assert!(s.confirm.is_none() && s.publishing.is_none());
    assert!(s.notice.as_ref().unwrap().1.contains("new commits"));

    // The refresh finds the line three lines lower; the draft follows its text.
    let mut files: Vec<Value> = serde_json::from_str(FILES).unwrap();
    files[0]["diff"] = json!(
        "@@ -41,4 +41,5 @@ impl Cache {\n     fn get(&self) {\n-        self.load();\n+        self.load_cached();\n+        self.touch();\n     }\n"
    );
    let mr = moved.clone();
    let before = host.sent.len();
    assert!(host.sent[before - 3..].iter().any(|(_, r)| r.url.contains("/diffs")));
    answer(&mut review, &mut host, "/merge_requests/42", 200, &mr);
    answer(&mut review, &mut host, "/diffs", 200, &Value::Array(files).to_string());
    answer(&mut review, &mut host, "/discussions", 200, DISCUSSIONS);
    let s = session(&review);
    let Kind::Line(target) = &s.drafts[0].kind else { panic!() };
    assert_eq!(target.new_line, Some(42));
    assert!(!s.drafts[0].outdated);
    assert_eq!(s.drafts[0].head.as_deref(), Some("ffff00001111"));
}

#[test]
fn a_line_that_vanished_cannot_be_posted_there() {
    let (mut review, mut host) = opened("other", &["api"]);
    pick_cache_file(&mut review, &mut host);
    act(&mut review, &mut host, "x", "line", &comment_form("39", "new", "Here."));
    act(&mut review, &mut host, "x", "refresh", "");
    let moved = MR.replace("9a1b2c3d4e5f", "ffff00001111");
    answer(&mut review, &mut host, "/merge_requests/42", 200, &moved);
    let mut files: Vec<Value> = serde_json::from_str(FILES).unwrap();
    files[0]["diff"] = json!("@@ -1,1 +1,1 @@\n-a\n+b\n");
    answer(&mut review, &mut host, "/diffs", 200, &Value::Array(files).to_string());
    answer(&mut review, &mut host, "/discussions", 200, DISCUSSIONS);
    assert!(session(&review).drafts[0].outdated);
    // It cannot be confirmed as it is…
    act(&mut review, &mut host, "x", "confirm", "");
    act(&mut review, &mut host, "x", "publish", "1");
    assert!(host.posts().is_empty());
    // …but can become a general comment that quotes the line.
    act(&mut review, &mut host, "x", "as-general", "1");
    let draft = &session(&review).drafts[0];
    assert_eq!(draft.kind, Kind::General);
    assert!(
        draft.text.contains("src/cache.rs:39") && draft.text.ends_with("Here."),
        "{}",
        draft.text
    );
}

#[test]
fn a_token_that_cannot_write_says_so_and_does_not_post() {
    let (mut review, mut host) = opened("other", &["read_api"]);
    assert_eq!(session(&review).can_write, Some(false));
    assert!(tree(&review, "other").contains("only the read_api scope"));
    act(&mut review, &mut host, "x", "general", "Hello.");
    act(&mut review, &mut host, "x", "confirm", "");
    act(&mut review, &mut host, "x", "publish", "1");
    assert!(host.posts().is_empty());
    assert_eq!(host.sent.len(), 5);
}

#[test]
fn a_refused_post_names_the_scope_and_keeps_the_drafts() {
    let (mut review, mut host) = opened("other", &["api"]);
    act(&mut review, &mut host, "x", "general", "One.");
    act(&mut review, &mut host, "x", "general", "Two.");
    act(&mut review, &mut host, "x", "confirm", "");
    act(&mut review, &mut host, "x", "publish", "1,2");
    answer(&mut review, &mut host, "/merge_requests/42", 200, MR);
    let id = host.sent.last().unwrap().0;
    answer_id(&mut review, &mut host, id, 403, r#"{"message":"403 Forbidden"}"#);
    let s = session(&review);
    assert_eq!(s.drafts.len(), 2);
    let said = &s.notice.as_ref().unwrap().1;
    assert!(said.contains("needs the api scope (read_api only reads)"), "{said}");
    assert_eq!(host.posts().len(), 1, "it stops at the first failure");
    assert!(s.publishing.is_none() && s.confirm.is_none());
}

#[test]
fn drafts_outlive_the_daemon() {
    let (mut review, mut host) = opened("other", &["api"]);
    act(&mut review, &mut host, "x", "general", "Keep me.");
    act(&mut review, &mut host, "x", "close", "");
    assert!(review.session(THREAD).is_none());
    let mut fresh = Review::default();
    act(&mut fresh, &mut host, "other", "open", "42");
    assert_eq!(session(&fresh).drafts.len(), 1);
    assert_eq!(session(&fresh).drafts[0].text, "Keep me.");
    act(&mut fresh, &mut host, "x", "draft-del", "1");
    assert!(!host.kv.borrow().contains_key("review/thr_1"));
}

#[test]
fn a_discussion_goes_to_the_agent_with_its_link_to_the_merge_request() {
    let (mut review, mut host) = opened("feature/review", &["api"]);
    act(&mut review, &mut host, "feature/review", "agent-discussion", "d1");
    act(&mut review, &mut host, "other", "agent-open", "");
    let told = host.told.borrow();
    assert_eq!(told.len(), 2);
    assert!(
        told[0].contains("!42")
            && told[0].contains("Discussion d1")
            && told[0].contains("checkout is on that branch")
    );
    assert!(told[1].contains("NOT on that branch"));
    assert!(host.posts().is_empty(), "telling the agent writes nothing to GitLab");
}

#[test]
fn links_to_local_files_only_when_the_checkout_is_the_branch() {
    let (mut review, mut host) = opened("feature/review", &["api"]);
    act(&mut review, &mut host, "x", "file", "0");
    let local = tree(&review, "feature/review");
    assert!(
        local.contains(r#""type":"link""#) && local.contains(r#""path":"src/cache.rs""#),
        "{local}"
    );
    assert!(!tree(&review, "other").contains(r#""type":"link""#));
    // A discussion made on an earlier version is not linked to a line that moved.
    assert!(local.contains("earlier version") && !local.contains(r#""line":40"#));
    // Nor is a deleted file linked.
    act(&mut review, &mut host, "x", "file", "1");
    assert!(!tree(&review, "feature/review").contains(r#""type":"link""#));
}

#[test]
fn files_come_by_pages_and_an_old_gitlab_falls_back_to_changes() {
    let (mut review, mut host) = (Review::default(), Fake::new());
    act(&mut review, &mut host, "x", "open", "42");
    answer(&mut review, &mut host, "/merge_requests/42", 200, MR);
    answer_with(
        &mut review,
        &mut host,
        "/diffs",
        200,
        FILES,
        vec![("x-next-page".into(), "2".into())],
    );
    assert!(host.log().last().unwrap().contains("/diffs?per_page=100&page=2"));
    answer(&mut review, &mut host, "page=2", 200, FILES);
    assert_eq!(session(&review).files.as_ref().unwrap().len(), 8);

    let (mut review, mut host) = (Review::default(), Fake::new());
    act(&mut review, &mut host, "x", "open", "42");
    answer(&mut review, &mut host, "/diffs", 404, "{}");
    assert!(host.log().last().unwrap().ends_with("/merge_requests/42/changes"));
    answer(&mut review, &mut host, "/changes", 200, &format!("{{\"changes\":{FILES}}}"));
    assert_eq!(session(&review).files.as_ref().unwrap().len(), 4);
}

#[test]
fn a_refused_read_is_shown_in_the_panel() {
    let (mut review, mut host) = (Review::default(), Fake::new());
    act(&mut review, &mut host, "x", "open", "42");
    answer(&mut review, &mut host, "/merge_requests/42", 404, r#"{"message":"404 Not found"}"#);
    answer(&mut review, &mut host, "/discussions", 404, "{}");
    let shown = tree(&review, "x");
    assert!(shown.contains("no such project, or the token cannot see it"), "{shown}");
    host.token = None;
    act(&mut review, &mut host, "x", "refresh", "");
    assert!(tree(&review, "x").contains("No token: store one as the secret GITLAB_WORK"));
}

#[test]
fn the_token_is_never_in_the_panel() {
    let (review, _host) = opened("other", &["api"]);
    assert!(!tree(&review, "other").contains("secret-token"));
}
