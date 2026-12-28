use std::collections::VecDeque;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::sync::Mutex;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;

const P256DH: &str =
    "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
const PAUSES: &[Duration] = &[Duration::from_millis(100), Duration::from_millis(100)];
/// Longer than any step of a test takes, to see that nothing more comes.
const QUIET: Duration = Duration::from_millis(400);

fn subscription(endpoint: &str) -> PushSubscribeParams {
    PushSubscribeParams { endpoint: endpoint.into(), p256dh: P256DH.into(), auth: AUTH.into() }
}

fn thread(name: &str) -> ThreadId {
    serde_json::from_value(json!(name)).unwrap()
}

fn open_with(dir: &Path, endpoints: PushEndpoints, gone: Gone) -> Push {
    let mut push = Push::open(dir.join("push.json"), endpoints, |id| id != "revoked", gone);
    push.pauses = PAUSES;
    push
}

fn open(dir: &Path, endpoints: PushEndpoints) -> Push {
    open_with(dir, endpoints, Arc::new(|_, _| {}))
}

struct Pushed {
    path: String,
    headers: HeaderMap,
}

impl Pushed {
    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", |value| value.to_str().unwrap())
    }
}

/// What the stand-in answers next; 201 once this runs out.
type Answers = Arc<Mutex<VecDeque<(StatusCode, Vec<(&'static str, &'static str)>)>>>;

struct Service {
    url: String,
    answers: Answers,
    pushed: UnboundedReceiver<Pushed>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Service {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Service {
    async fn start(answers: &[(u16, &[(&'static str, &'static str)])]) -> Self {
        async fn answer(
            State((answers, pushed)): State<(Answers, UnboundedSender<Pushed>)>,
            request: Request,
        ) -> axum::response::Response {
            let path = request.uri().path().to_owned();
            let _ = pushed.send(Pushed { path, headers: request.headers().clone() });
            let (status, headers) =
                answers.lock().unwrap().pop_front().unwrap_or((StatusCode::CREATED, Vec::new()));
            let mut response = axum::response::Response::builder().status(status);
            for (name, value) in headers {
                response = response.header(name, value);
            }
            response.body(axum::body::Body::empty()).unwrap()
        }
        let answers = answers
            .iter()
            .map(|(status, headers)| (StatusCode::from_u16(*status).unwrap(), headers.to_vec()));
        let answers: Answers = Arc::new(Mutex::new(answers.collect()));
        let (sender, pushed) = unbounded_channel();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().fallback(answer).with_state((answers.clone(), sender));
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { url, answers, pushed, task }
    }

    fn endpoint(&self, name: &str) -> PushSubscribeParams {
        subscription(&format!("{}/{name}", self.url))
    }

    async fn next(&mut self) -> Pushed {
        let next = tokio::time::timeout(Duration::from_secs(10), self.pushed.recv());
        next.await.expect("a push comes in time").unwrap()
    }

    async fn quiet(&mut self) {
        let next = tokio::time::timeout(QUIET, self.pushed.recv()).await;
        assert!(next.is_err(), "pushed to {:?}", next.unwrap().map(|pushed| pushed.path));
    }
}

#[test]
fn subscriptions_and_the_key_outlive_the_daemon_in_a_private_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut push = open(dir.path(), PushEndpoints::Public);
    let empty = push.status("phone").unwrap();
    assert_eq!(empty.endpoint, None);
    let phone = subscription("https://push.example.com/phone");
    let told = push.subscribe("phone", phone.clone()).unwrap();
    push.subscribe("revoked", subscription("https://push.example.com/other")).unwrap();
    assert_eq!(told.endpoint.as_deref(), Some("https://push.example.com/phone"));
    assert_eq!(told.public_key, empty.public_key);

    let file = dir.path().join("push.json");
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    let private = push.stored.vapid_private_key.clone().unwrap();
    assert!(!serde_json::to_string(&told).unwrap().contains(&private));

    let mut push = open(dir.path(), PushEndpoints::Public);
    assert_eq!(push.status("phone").unwrap(), told);
    assert_eq!(push.status("revoked").unwrap().endpoint, None);

    // The same browser, paired again under another id.
    push.subscribe("again", phone).unwrap();
    assert_eq!(push.status("phone").unwrap().endpoint, None);
    push.unsubscribe("again").unwrap();
    let mut push = open(dir.path(), PushEndpoints::Public);
    assert_eq!(push.status("again").unwrap(), empty);
}

#[test]
fn a_subscription_that_leads_inside_or_has_no_keys_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut push = open(dir.path(), PushEndpoints::Public);
    let kept = subscription("https://push.example.com/phone");
    push.subscribe("phone", kept.clone()).unwrap();
    let bad_key = PushSubscribeParams { p256dh: "AAAA".into(), ..kept.clone() };
    for wrong in [
        subscription("http://push.example.com/phone"),
        subscription("https://192.168.1.1/admin"),
        subscription("https://localhost/"),
        bad_key,
    ] {
        let error = push.subscribe("phone", wrong).unwrap_err();
        assert_eq!(error.code, codes::INVALID_PARAMS);
    }
    assert_eq!(push.status("phone").unwrap().endpoint, Some(kept.endpoint));
}

#[tokio::test]
async fn a_push_has_the_headers_push_services_want() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = Service::start(&[]).await;
    let mut push = open(dir.path(), PushEndpoints::Anywhere);
    push.subscribe("phone", service.endpoint("phone")).unwrap();
    push.subscribe("tablet", service.endpoint("tablet")).unwrap();
    let id = thread("thr_0123456789abcdef0123456789abcdef");
    push.send("Title", "Body", Some(&id));

    let (one, other) = (service.next().await, service.next().await);
    let mut paths = [one.path.as_str(), other.path.as_str()];
    paths.sort_unstable();
    assert_eq!(paths, ["/phone", "/tablet"]);
    assert_eq!(one.header("content-encoding"), "aes128gcm");
    assert_eq!(one.header("urgency"), "high");
    let ttl: u64 = one.header("ttl").parse().unwrap();
    assert!((86_000..=86_400).contains(&ttl), "{ttl}");
    let topic = one.header("topic");
    assert_eq!(topic.len(), 32);
    assert!(!topic.contains("0123456789"), "the service does not learn the thread: {topic}");
    assert_eq!(topic, other.header("topic"));
    let public = push.status("phone").unwrap().public_key;
    let authorization = one.header(header::AUTHORIZATION.as_str());
    assert!(authorization.starts_with("vapid t="), "{authorization}");
    assert!(authorization.ends_with(&format!(", k={public}")), "{authorization}");

    push.send("About no thread", "", None);
    assert_eq!(service.next().await.header("topic"), "");
}

#[tokio::test]
async fn a_passing_failure_is_tried_again_and_a_lasting_one_is_given_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = Service::start(&[(503, &[]), (429, &[("retry-after", "0")])]).await;
    let mut push = open(dir.path(), PushEndpoints::Anywhere);
    push.subscribe("phone", service.endpoint("phone")).unwrap();
    push.send("Title", "Body", None);
    for _ in 0..3 {
        service.next().await;
    }
    service.quiet().await;

    // As many tries as there are pauses, and one.
    service.answers.lock().unwrap().extend((0..9).map(|_| (StatusCode::BAD_GATEWAY, vec![])));
    push.send("Title", "Body", None);
    for _ in 0..=PAUSES.len() {
        service.next().await;
    }
    service.quiet().await;

    service.answers.lock().unwrap().clear();
    service.answers.lock().unwrap().push_back((StatusCode::FORBIDDEN, vec![]));
    push.send("Title", "Body", None);
    service.next().await;
    service.quiet().await;
    assert!(push.status("phone").unwrap().endpoint.is_some());
}

#[tokio::test]
async fn a_newer_notification_about_a_thread_replaces_one_that_waits() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = Service::start(&[(503, &[("retry-after", "1")])]).await;
    let mut push = open(dir.path(), PushEndpoints::Anywhere);
    push.subscribe("phone", service.endpoint("phone")).unwrap();
    let (one, other) = (thread("thr_1"), thread("thr_2"));
    push.send("Waits", "", Some(&one));
    let first = service.next().await.header("topic").to_owned();
    push.send("Finished", "", Some(&one));
    push.send("Another", "", Some(&other));
    assert_eq!(service.next().await.header("topic"), first);
    assert_ne!(service.next().await.header("topic"), first);
    service.quiet().await;
}

#[tokio::test]
async fn a_subscription_the_service_ended_is_forgotten_but_not_the_one_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = Service::start(&[(410, &[]), (404, &[])]).await;
    let (tell, mut told) = unbounded_channel();
    let gone = move |device, endpoint| tell.send((device, endpoint)).unwrap();
    let mut push = open_with(dir.path(), PushEndpoints::Anywhere, Arc::new(gone));
    push.subscribe("phone", service.endpoint("old")).unwrap();
    push.send("Title", "Body", None);
    assert_eq!(service.next().await.path, "/old");
    let (device, old) = told.recv().await.unwrap();

    // The browser subscribed afresh before the core heard of it.
    push.subscribe("phone", service.endpoint("new")).unwrap();
    push.gone(&device, &old);
    push.send("Title", "Body", None);
    assert_eq!(service.next().await.path, "/new");
    let (device, new) = told.recv().await.unwrap();
    push.gone(&device, &new);
    assert_eq!(push.status("phone").unwrap().endpoint, None);
    push.send("Title", "Body", None);
    service.quiet().await;
    assert!(!std::fs::read_to_string(dir.path().join("push.json")).unwrap().contains("/new"));
}

#[tokio::test]
async fn a_message_that_waits_goes_to_the_subscription_the_browser_has_by_then() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = Service::start(&[(503, &[])]).await;
    let mut push = open(dir.path(), PushEndpoints::Anywhere);
    push.subscribe("phone", service.endpoint("old")).unwrap();
    push.send("Title", "Body", None);
    assert_eq!(service.next().await.path, "/old");
    push.subscribe("phone", service.endpoint("new")).unwrap();
    assert_eq!(service.next().await.path, "/new");
}

#[tokio::test]
async fn a_revoked_device_gets_nothing_that_still_waited() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = Service::start(&[(503, &[])]).await;
    let mut push = open(dir.path(), PushEndpoints::Anywhere);
    push.subscribe("phone", service.endpoint("phone")).unwrap();
    push.send("Title", "Body", None);
    service.next().await;
    push.forget("phone").unwrap();
    service.quiet().await;
}

#[tokio::test]
async fn a_redirect_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = Service::start(&[(307, &[("location", "/inside")])]).await;
    let mut push = open(dir.path(), PushEndpoints::Anywhere);
    push.subscribe("phone", service.endpoint("phone")).unwrap();
    push.send("Title", "Body", None);
    assert_eq!(service.next().await.path, "/phone");
    service.quiet().await;
}

#[tokio::test]
async fn an_endpoint_written_into_the_file_is_checked_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = Service::start(&[]).await;
    let mut push = open(dir.path(), PushEndpoints::Anywhere);
    push.subscribe("phone", service.endpoint("phone")).unwrap();
    let mut push = open(dir.path(), PushEndpoints::Public);
    push.send("Title", "Body", None);
    service.quiet().await;
}

#[test]
fn a_long_text_is_cut_to_what_a_push_may_hold() {
    let id = thread("thr_1");
    let read = |bytes: &[u8]| serde_json::from_slice::<serde_json::Value>(bytes).unwrap();
    let short = payload("Fix «the» form", "Finished: done", Some(&id));
    let expected =
        json!({ "title": "Fix «the» form", "body": "Finished: done", "thread": "thr_1" });
    assert_eq!(read(&short), expected);
    let long = payload(&"🚀".repeat(200), &"🚀".repeat(1000), None);
    assert!(long.len() <= MAX_PLAINTEXT, "{}", long.len());
    assert!(read(&long)["body"].as_str().unwrap().ends_with('…'));
}
