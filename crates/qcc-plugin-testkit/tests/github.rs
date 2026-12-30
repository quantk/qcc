//! The github plugin on the real wasm host: a real git checkout, the test playing
//! the daemon (threads and secrets) and GitHub (recorded answers of its GraphQL API).

use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use qcc_domain::{ThreadId, ThreadState, TurnStatus};
use qcc_plugin_host::{Grant, Outcome, Permissions, PluginRequest, UiRequest};
use qcc_plugin_testkit::{
    Bench, HttpReply, HttpRequest, SecretValue, ThreadSummary, ThreadsAnswer, ThreadsCall,
};
use qcc_runtime::NewThread;
use serde_json::Value;

const THREAD: &str = "thr_pr";
const TOKEN: &str = "ghp_test_token_0123";
const VIEW: &str = "pull-requests";
const API: &str = "https://github.example.com/api/graphql";

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/github/tests/fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git").arg("-C").arg(dir).args(args).output().expect("git runs");
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
}

/// A checkout on `branch` whose origin is `remote`.
fn checkout(branch: &str, remote: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "--quiet", "--initial-branch", "main"]);
    git(dir.path(), &["checkout", "--quiet", "-b", branch]);
    git(dir.path(), &["remote", "add", "origin", remote]);
    dir
}

fn summary(cwd: &Path) -> ThreadSummary {
    let thread = NewThread {
        id: ThreadId::new(THREAD),
        provider: "echo".into(),
        cwd: cwd.display().to_string(),
        environment: None,
        model: None,
        effort: None,
        parent: None,
        project: None,
        permission_mode: None,
        skills_enabled: Vec::new(),
        skills_disabled: Vec::new(),
        started_by: None,
        hidden: false,
        automation: None,
        fork: None,
    }
    .into_thread(0);
    ThreadSummary { thread, state: ThreadState::Idle }
}

/// What the pretend GitHub Enterprise server answers: the recorded pull requests
/// to a query for the thread's branch.
fn github(request: &HttpRequest) -> Result<HttpReply, String> {
    if request.method != "POST" || request.url != API {
        return Err(format!("unexpected {} {}", request.method, request.url));
    }
    let body: Value = serde_json::from_slice(request.body.as_deref().unwrap_or_default())
        .map_err(|error| error.to_string())?;
    let expected = serde_json::json!({
        "owner": "octo-org", "name": "hello-world", "branch": "feature/pr-panel", "watch": false
    });
    if body["variables"] != expected {
        return Err(format!("unexpected variables {}", body["variables"]));
    }
    let headers = vec![("content-type".into(), "application/json".into())];
    Ok(HttpReply { status: 200, headers, body: fixture("pull_requests.json") })
}

struct Fixture {
    bench: Bench,
    _checkout: tempfile::TempDir,
}

fn set_instances(bench: &Bench) {
    let settings = vec![(
        "instances".to_owned(),
        "https://github.com, https://github.example.com GITHUB_WORK_TOKEN".to_owned(),
    )];
    bench.post(PluginRequest::Settings(settings));
}

impl Fixture {
    fn new(
        remote: &str,
        secret: Option<&'static str>,
        grant: Grant,
        network: impl Fn(&HttpRequest) -> Result<HttpReply, String> + Send + Sync + 'static,
    ) -> Self {
        let checkout = checkout("feature/pr-panel", remote);
        let summary = summary(checkout.path());
        let bench = Bench::bundled("github")
            .grant(grant)
            .daemon(move |call| match call {
                ThreadsCall::Get(id) if id.as_str() == THREAD => {
                    Ok(ThreadsAnswer::Thread(Box::new(summary.clone())))
                }
                ThreadsCall::Secret { thread, .. } => {
                    assert_eq!(thread.as_ref().map(ThreadId::as_str), Some(THREAD));
                    Ok(ThreadsAnswer::Secret(secret.map(SecretValue::new)))
                }
                ThreadsCall::RefreshView { .. } | ThreadsCall::Send { .. } => {
                    Ok(ThreadsAnswer::Done)
                }
                other => Err(format!("unexpected {other:?}")),
            })
            .network(network)
            .build();
        set_instances(&bench);
        Self { bench, _checkout: checkout }
    }

    fn render(&self) -> Value {
        let request = UiRequest::Render { view: VIEW.into(), thread: Some(ThreadId::new(THREAD)) };
        match self.bench.call(PluginRequest::Ui(request)).unwrap() {
            Outcome::UiTree(tree) => serde_json::from_str(&tree).unwrap(),
            other => panic!("not a tree: {other:?}"),
        }
    }

    /// Draw the panel, wait for the plugin to say it changed, and draw it again.
    fn render_settled(&self) -> Value {
        self.bench.take_calls();
        self.render();
        self.wait_refreshed();
        self.render()
    }

    /// Press Refresh and wait for the answer.
    fn refresh(&self) -> Value {
        self.bench.take_calls();
        let request = UiRequest::Action {
            view: VIEW.into(),
            thread: Some(ThreadId::new(THREAD)),
            action: "refresh".into(),
            value: None,
        };
        self.bench.call(PluginRequest::Ui(request)).unwrap();
        self.wait_refreshed();
        self.render()
    }

    /// End a turn of the agent and wait until the plugin has looked again.
    fn look_after_a_turn(&self) -> Value {
        self.bench.take_calls();
        self.bench.post(PluginRequest::TurnEnded {
            summary: Box::new(summary(Path::new("/unused"))),
            status: TurnStatus::Completed,
        });
        self.wait_refreshed();
        self.render()
    }

    fn wait_refreshed(&self) {
        self.bench.wait_for_call(
            "asked to redraw the panel",
            |call| matches!(call, ThreadsCall::RefreshView { view, .. } if view == VIEW),
        );
    }
}

/// Every text the tree shows, in order.
fn texts(node: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect(node, &mut out);
    out
}

fn collect(node: &Value, out: &mut Vec<String>) {
    for key in ["text", "label"] {
        if let Some(text) = node.get(key).and_then(Value::as_str) {
            out.push(text.to_owned());
        }
    }
    for child in node.get("children").and_then(Value::as_array).into_iter().flatten() {
        collect(child, out);
    }
}

fn shows(tree: &Value, wanted: &str) -> bool {
    texts(tree).iter().any(|text| text.contains(wanted))
}

#[test]
fn the_pull_requests_of_the_threads_branch_with_their_status() {
    let fixture = Fixture::new(
        "git@github.example.com:octo-org/hello-world.git",
        Some(TOKEN),
        Grant::AllRequested,
        github,
    );
    let first = fixture.render();
    assert!(shows(&first, "Looking for pull requests") || shows(&first, "updating"), "{first}");
    let tree = fixture.render_settled();
    let shown = texts(&tree);
    for wanted in [
        "feature/pr-panel · octo-org/hello-world on github.example.com",
        "#42 Show pull requests",
        "checks failed",
        "blocked",
        "changes requested by bob",
        "approved by alice",
        "2 unresolved threads",
        "#40 Refresh after a turn",
        "merged",
        "closed",
    ] {
        assert!(shown.iter().any(|text| text.contains(wanted)), "no {wanted:?} in {shown:#?}");
    }
    assert!(!shown.iter().any(|text| text.contains("#44")), "a fork's pull request: {shown:#?}");
    assert!(!tree.to_string().contains(TOKEN), "the token reached the panel");

    // One query; the token in a header only.
    let requests = fixture.bench.requests();
    assert_eq!(requests.len(), 1, "{requests:#?}");
    let request = &requests[0];
    assert!(!request.url.contains(TOKEN));
    assert!(!String::from_utf8_lossy(request.body.as_deref().unwrap()).contains(TOKEN));
    assert!(request.headers.contains(&("Authorization".into(), format!("bearer {TOKEN}"))));
    assert!(request.headers.contains(&("Content-Type".into(), "application/json".into())));
    // The secret is the instance's own, looked up for the thread.
    assert!(fixture.bench.calls().iter().any(|call| matches!(
        call,
        ThreadsCall::Secret { name, .. } if name == "GITHUB_WORK_TOKEN"
    )));

    // Drawn again within the minute, the panel is answered from what is known.
    fixture.bench.take_requests();
    fixture.render();
    fixture.bench.handle().flush_blocking();
    assert!(fixture.bench.requests().is_empty());
}

#[test]
fn without_a_token_the_panel_says_how_to_store_one() {
    let fixture = Fixture::new(
        "https://github.example.com/octo-org/hello-world.git",
        None,
        Grant::AllRequested,
        github,
    );
    let tree = fixture.render_settled();
    assert!(shows(&tree, "No token for github.example.com"), "{tree}");
    assert!(shows(&tree, "qcc secret set GITHUB_WORK_TOKEN"), "{tree}");
    assert!(fixture.bench.requests().is_empty());
}

#[test]
fn a_branch_elsewhere_than_on_a_known_github_is_explained() {
    let fixture =
        Fixture::new("git@gitlab.com:group/project.git", Some(TOKEN), Grant::AllRequested, github);
    let tree = fixture.render_settled();
    assert!(shows(&tree, "on gitlab.com, which is not a GitHub named"), "{tree}");
    assert!(
        shows(
            &tree,
            "qcc plugin set github instances \"https://github.com, https://github.example.com GITHUB_WORK_TOKEN, https://gitlab.com\""
        ),
        "{tree}"
    );
    assert!(!fixture.bench.calls().iter().any(|call| matches!(call, ThreadsCall::Secret { .. })));
    assert!(fixture.bench.requests().is_empty());
}

#[test]
fn a_repository_the_token_cannot_see_is_explained() {
    let fixture = Fixture::new(
        "git@github.example.com:octo-org/hello-world.git",
        Some(TOKEN),
        Grant::AllRequested,
        |_: &HttpRequest| {
            Ok(HttpReply { status: 200, headers: Vec::new(), body: fixture("not_found.json") })
        },
    );
    let tree = fixture.render_settled();
    assert!(shows(&tree, "GitHub: no such repository, or the token cannot see it"), "{tree}");
    assert!(shows(&tree, "Open GitHub settings"), "{tree}");
}

#[test]
fn a_refused_token_is_explained() {
    let fixture = Fixture::new(
        "git@github.example.com:octo-org/hello-world.git",
        Some(TOKEN),
        Grant::AllRequested,
        |_: &HttpRequest| {
            let body =
                br#"{"message":"Bad credentials","documentation_url":"https://docs.github.com"}"#;
            Ok(HttpReply { status: 401, headers: Vec::new(), body: body.to_vec() })
        },
    );
    let tree = fixture.render_settled();
    assert!(shows(&tree, "GitHub: the token was refused"), "{tree}");
    assert!(shows(&tree, "Bad credentials"), "{tree}");
}

#[test]
fn the_host_refuses_secrets_and_servers_the_permissions_do_not_name() {
    let everything_but = |secrets: bool, http: bool| Permissions {
        timers: true,
        threads: true,
        turn_events: true,
        process: vec!["git".into()],
        secrets: if secrets { vec!["GITHUB_*".into()] } else { Vec::new() },
        http: if http { vec!["https://*".into()] } else { Vec::new() },
        ..Permissions::default()
    };
    let remote = "git@github.example.com:octo-org/hello-world.git";

    let fixture =
        Fixture::new(remote, Some(TOKEN), Grant::Only(everything_but(false, true)), github);
    let tree = fixture.render_settled();
    assert!(shows(&tree, "permission denied: secret GITHUB_WORK_TOKEN"), "{tree}");
    assert!(!fixture.bench.calls().iter().any(|call| matches!(call, ThreadsCall::Secret { .. })));

    let fixture =
        Fixture::new(remote, Some(TOKEN), Grant::Only(everything_but(true, false)), github);
    let tree = fixture.render_settled();
    assert!(shows(&tree, "permission denied: http https://github.example.com:443"), "{tree}");
    assert!(fixture.bench.requests().is_empty());
}

#[test]
fn a_refused_token_is_sent_again_only_when_the_user_asks_or_the_settings_change() {
    let fixture = Fixture::new(
        "git@github.example.com:octo-org/hello-world.git",
        Some(TOKEN),
        Grant::AllRequested,
        |_: &HttpRequest| {
            Ok(HttpReply {
                status: 401,
                headers: Vec::new(),
                body: br#"{"message":"No"}"#.to_vec(),
            })
        },
    );
    let refused = "GitHub: the token was refused: it may be wrong, expired or revoked (401: No)";
    assert!(shows(&fixture.render_settled(), refused));
    assert_eq!(fixture.bench.take_requests().len(), 1);

    // The least time between two looks.
    std::thread::sleep(Duration::from_millis(5_100));
    for _ in 0..3 {
        let tree = fixture.look_after_a_turn();
        assert!(shows(&tree, refused), "{tree}");
    }
    assert!(fixture.bench.take_requests().is_empty(), "looks nobody asked for");

    assert!(shows(&fixture.refresh(), refused));
    assert_eq!(fixture.bench.take_requests().len(), 1, "the user asked");

    set_instances(&fixture.bench);
    std::thread::sleep(Duration::from_millis(5_100));
    fixture.look_after_a_turn();
    assert_eq!(fixture.bench.take_requests().len(), 1, "the settings were saved");
    assert!(!fixture.bench.calls().iter().any(|call| format!("{call:?}").contains(TOKEN)));
}

#[test]
fn a_github_over_its_rate_limit_is_left_alone() {
    let calls = Arc::new(Mutex::new(0));
    let counted = calls.clone();
    let fixture = Fixture::new(
        "git@github.example.com:octo-org/hello-world.git",
        Some(TOKEN),
        Grant::AllRequested,
        move |_: &HttpRequest| {
            *counted.lock().unwrap() += 1;
            Ok(HttpReply {
                status: 403,
                headers: vec![("retry-after".into(), "120".into())],
                body: br#"{"message":"You have exceeded a secondary rate limit."}"#.to_vec(),
            })
        },
    );
    let tree = fixture.render_settled();
    assert!(shows(&tree, "too many requests"), "{tree}");

    // After an agent's turn the plugin looks again, but not at that GitHub.
    let deadline = Instant::now() + Duration::from_secs(15);
    fixture.bench.take_calls();
    loop {
        let ended = PluginRequest::TurnEnded {
            summary: Box::new(summary(Path::new("/unused"))),
            status: TurnStatus::Completed,
        };
        fixture.bench.post(ended);
        if fixture.bench.calls().iter().any(|call| matches!(call, ThreadsCall::RefreshView { .. }))
        {
            break;
        }
        assert!(Instant::now() < deadline, "the plugin never looked again");
        std::thread::sleep(Duration::from_millis(500));
    }
    let tree = fixture.render();
    assert!(shows(&tree, "GitHub asked to slow down"), "{tree}");
    assert_eq!(*calls.lock().unwrap(), 1);
}

#[test]
fn a_watched_pull_request_wakes_the_agent_with_the_news() {
    let answer = Arc::new(Mutex::new(fixture("pull_request_watched.json")));
    let watched = Arc::new(Mutex::new(Vec::new()));
    let (served, asked) = (answer.clone(), watched.clone());
    let bench = Fixture::new(
        "git@github.example.com:octo-org/hello-world.git",
        Some(TOKEN),
        Grant::AllRequested,
        move |request: &HttpRequest| {
            let body: Value =
                serde_json::from_slice(request.body.as_deref().unwrap_or_default()).unwrap();
            asked.lock().unwrap().push(body["variables"]["watch"].as_bool().unwrap());
            let headers = vec![("content-type".into(), "application/json".into())];
            Ok(HttpReply { status: 200, headers, body: served.lock().unwrap().clone() })
        },
    );
    let tree = bench.render_settled();
    assert!(shows(&tree, "Wake the agent when checks fail"), "{tree}");
    assert_eq!(*watched.lock().unwrap(), [false], "the panel alone asks for less");

    let outcome = bench
        .bench
        .call(PluginRequest::Command {
            command: "watch".into(),
            thread: Some(ThreadId::new(THREAD)),
            args: Vec::new(),
            caller: None,
            cwd: None,
        })
        .unwrap();
    let Outcome::CommandResult { message, .. } = outcome else { panic!("{outcome:?}") };
    assert!(message.starts_with("Watching the open pull request of thread thr_pr"), "{message}");
    bench.bench.take_calls();
    std::thread::sleep(Duration::from_secs(6));
    bench.bench.post(PluginRequest::TurnEnded {
        summary: Box::new(summary(Path::new("/unused"))),
        status: TurnStatus::Completed,
    });
    bench.wait_refreshed();
    let tree = bench.render();
    assert!(shows(&tree, "watching #42"), "{tree}");
    assert_eq!(watched.lock().unwrap().last(), Some(&true));
    assert!(
        !bench.bench.calls().iter().any(|call| matches!(call, ThreadsCall::Send { .. })),
        "what was there when the watch began is not news"
    );

    // A push whose checks fail again, and a new comment.
    let news = String::from_utf8(fixture("pull_request_watched.json"))
        .unwrap()
        .replace("0123456789abcdef", "fedcba9876543210")
        .replace(
            r#"{ "id": "C3","#,
            r#"{ "id": "C9", "body": "Please add a test.", "url": null, "author": { "login": "zed" } },
                { "id": "C3","#,
        );
    *answer.lock().unwrap() = news.into_bytes();
    std::thread::sleep(Duration::from_secs(6));
    bench.bench.post(PluginRequest::TurnEnded {
        summary: Box::new(summary(Path::new("/unused"))),
        status: TurnStatus::Completed,
    });
    let calls = bench
        .bench
        .wait_for_call("woke the agent", |call| matches!(call, ThreadsCall::Send { .. }));
    let Some(ThreadsCall::Send { thread, text }) =
        calls.into_iter().find(|call| matches!(call, ThreadsCall::Send { .. }))
    else {
        unreachable!()
    };
    assert_eq!(thread.as_str(), THREAD);
    assert!(text.contains("Checks failed on fedcba9: test"), "{text}");
    assert!(text.contains("zed commented:\n  > Please add a test."), "{text}");
    assert!(!text.contains("Why this way?"), "old news: {text}");
    assert!(!text.contains(TOKEN));
}
