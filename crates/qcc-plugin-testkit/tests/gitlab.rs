//! The gitlab plugin on the real wasm host: a real git checkout, the test playing
//! the daemon (threads and secrets) and GitLab (recorded answers of the API).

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

const THREAD: &str = "thr_mr";
const TOKEN: &str = "glpat-test-token-0123";
const VIEW: &str = "merge-requests";

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/gitlab/tests/fixtures")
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

/// What the pretend GitLab answers, by the path and query of the URL.
fn gitlab(request: &HttpRequest) -> Result<HttpReply, String> {
    let project = "https://gitlab.example.com/api/v4/projects/group%2Fsub%2Fproject";
    let path = request.url.strip_prefix(project).ok_or(format!("unexpected {}", request.url))?;
    let body = if path.starts_with("/merge_requests?") {
        fixture("merge_requests.json")
    } else if path == "/merge_requests/42" {
        fixture("merge_request.json")
    } else if path == "/merge_requests/42/approvals" {
        fixture("approvals.json")
    } else if path.starts_with("/merge_requests/42/discussions") {
        fixture("discussions.json")
    } else if path.starts_with("/merge_requests/40") {
        return Ok(HttpReply { status: 404, headers: Vec::new(), body: b"{}".to_vec() });
    } else {
        return Err(format!("unexpected {}", request.url));
    };
    let headers = vec![("content-type".into(), "application/json".into())];
    Ok(HttpReply { status: 200, headers, body })
}

struct Fixture {
    bench: Bench,
    _checkout: tempfile::TempDir,
}

fn set_instances(bench: &Bench) {
    let settings = vec![(
        "instances".to_owned(),
        "https://gitlab.com, https://gitlab.example.com GITLAB_WORK_TOKEN".to_owned(),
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
        let checkout = checkout("feature/mr-panel", remote);
        let summary = summary(checkout.path());
        let bench = Bench::bundled("gitlab")
            .grant(grant)
            .daemon(move |call| match call {
                ThreadsCall::Get(id) if id.as_str() == THREAD => {
                    Ok(ThreadsAnswer::Thread(Box::new(summary.clone())))
                }
                ThreadsCall::Secret { thread, .. } => {
                    assert_eq!(thread.as_ref().map(ThreadId::as_str), Some(THREAD));
                    Ok(ThreadsAnswer::Secret(secret.map(SecretValue::new)))
                }
                ThreadsCall::RefreshView { .. } => Ok(ThreadsAnswer::Done),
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
fn the_merge_requests_of_the_threads_branch_with_their_status() {
    let fixture = Fixture::new(
        "git@gitlab.example.com:group/sub/project.git",
        Some(TOKEN),
        Grant::AllRequested,
        gitlab,
    );
    let first = fixture.render();
    assert!(shows(&first, "Looking for merge requests") || shows(&first, "updating"), "{first}");
    let tree = fixture.render_settled();
    let shown = texts(&tree);
    for wanted in [
        "feature/mr-panel · group/sub/project on gitlab.example.com",
        "!42 Show merge requests",
        "pipeline failed",
        "pipeline must pass",
        "approvals 1/2",
        "2 unresolved threads",
        "!40 Draft: Refresh after a turn",
        "merged",
        "closed",
    ] {
        assert!(shown.iter().any(|text| text.contains(wanted)), "no {wanted:?} in {shown:#?}");
    }
    assert!(!tree.to_string().contains(TOKEN), "the token reached the panel");

    // One list, then the details of the open ones; the token in a header only.
    let requests = fixture.bench.requests();
    assert!(requests[0].url.contains(
        "/projects/group%2Fsub%2Fproject/merge_requests?source_branch=feature%2Fmr-panel&state=all"
    ));
    assert_eq!(requests.len(), 1 + 2 * 3, "{requests:#?}");
    for request in &requests {
        assert_eq!(request.method, "GET");
        assert!(!request.url.contains(TOKEN));
        assert!(request.headers.contains(&("PRIVATE-TOKEN".into(), TOKEN.into())));
    }
    // The secret is the instance's own, looked up for the thread.
    assert!(fixture.bench.calls().iter().any(|call| matches!(
        call,
        ThreadsCall::Secret { name, .. } if name == "GITLAB_WORK_TOKEN"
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
        "https://gitlab.example.com/group/sub/project.git",
        None,
        Grant::AllRequested,
        gitlab,
    );
    let tree = fixture.render_settled();
    assert!(shows(&tree, "No token for gitlab.example.com"), "{tree}");
    assert!(shows(&tree, "qcc secret set GITLAB_WORK_TOKEN"), "{tree}");
    assert!(fixture.bench.requests().is_empty());
}

#[test]
fn a_branch_elsewhere_than_on_a_known_gitlab_is_explained() {
    let fixture =
        Fixture::new("git@github.com:group/project.git", Some(TOKEN), Grant::AllRequested, gitlab);
    let tree = fixture.render_settled();
    assert!(shows(&tree, "on github.com, which is not a GitLab named"), "{tree}");
    assert!(!fixture.bench.calls().iter().any(|call| matches!(call, ThreadsCall::Secret { .. })));
    assert!(fixture.bench.requests().is_empty());
}

#[test]
fn a_branch_without_merge_requests_says_so() {
    let fixture = Fixture::new(
        "git@gitlab.example.com:group/sub/project.git",
        Some(TOKEN),
        Grant::AllRequested,
        |_: &HttpRequest| Ok(HttpReply { status: 200, headers: Vec::new(), body: b"[]".to_vec() }),
    );
    let tree = fixture.render_settled();
    assert!(shows(&tree, "No merge requests for branch feature/mr-panel."), "{tree}");
}

#[test]
fn the_host_refuses_secrets_and_servers_the_permissions_do_not_name() {
    let everything_but = |secrets: bool, http: bool| Permissions {
        timers: true,
        threads: true,
        turn_events: true,
        process: vec!["git".into()],
        secrets: if secrets { vec!["GITLAB_*".into()] } else { Vec::new() },
        http: if http { vec!["https://*".into()] } else { Vec::new() },
        ..Permissions::default()
    };
    let remote = "git@gitlab.example.com:group/sub/project.git";

    let fixture =
        Fixture::new(remote, Some(TOKEN), Grant::Only(everything_but(false, true)), gitlab);
    let tree = fixture.render_settled();
    assert!(shows(&tree, "permission denied: secret GITLAB_WORK_TOKEN"), "{tree}");
    // The host refused before asking the daemon.
    assert!(!fixture.bench.calls().iter().any(|call| matches!(call, ThreadsCall::Secret { .. })));

    let fixture =
        Fixture::new(remote, Some(TOKEN), Grant::Only(everything_but(true, false)), gitlab);
    let tree = fixture.render_settled();
    assert!(shows(&tree, "permission denied: http https://gitlab.example.com:443"), "{tree}");
    assert!(fixture.bench.requests().is_empty());
}

#[test]
fn a_refused_token_is_sent_again_only_when_the_user_asks_or_the_settings_change() {
    let fixture = Fixture::new(
        "git@gitlab.example.com:group/sub/project.git",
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
    let refused = "GitLab: the token was refused: it may be wrong, expired or revoked (401: No)";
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
fn a_gitlab_that_asks_to_slow_down_is_left_alone() {
    let calls = Arc::new(Mutex::new(0));
    let counted = calls.clone();
    let fixture = Fixture::new(
        "git@gitlab.example.com:group/sub/project.git",
        Some(TOKEN),
        Grant::AllRequested,
        move |_: &HttpRequest| {
            *counted.lock().unwrap() += 1;
            Ok(HttpReply {
                status: 429,
                headers: vec![("retry-after".into(), "120".into())],
                body: br#"{"message":"Retry later"}"#.to_vec(),
            })
        },
    );
    let tree = fixture.render_settled();
    assert!(shows(&tree, "too many requests"), "{tree}");

    // After an agent's turn the plugin looks again, but not at that GitLab.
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
    assert!(shows(&tree, "GitLab asked to slow down"), "{tree}");
    assert_eq!(*calls.lock().unwrap(), 1);
}
