//! Sending notifications to one device. Each has a task of its own, so neither the core
//! nor another device waits for a slow push service. Messages go one after another: a
//! later one about a thread must not arrive before an earlier one, and takes the place
//! of an earlier one that still waits to be tried again.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use qcc_domain::ThreadId;
use reqwest::StatusCode;
use reqwest::header::{AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE, HeaderMap, RETRY_AFTER};
use sha2::{Digest as _, Sha256};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;
use url::Url;

use super::crypto::{Recipient, VapidKey};
use super::endpoint::{PublicResolver, PushEndpoints};

/// How long the push service keeps a message for a device it cannot reach. Of a day ago
/// the thread list tells more than a notification.
const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// A signature is good for this long; push services refuse more than a day.
const SIGNED_FOR: Duration = Duration::from_secs(12 * 60 * 60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// The waits before each further try: a push service or a network that is back within
/// minutes. After the last one the message is dropped.
pub(super) const PAUSES: &[Duration] = &[
    Duration::from_secs(3),
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
];
/// The longest wait a push service may ask for.
const MAX_PAUSE: Duration = Duration::from_secs(600);
/// Whom a push service may write to about the sender, which Apple's requires. It names
/// the program, not its user.
const CONTACT: &str = env!("CARGO_PKG_REPOSITORY");

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Message {
    pub(super) thread: Option<ThreadId>,
    pub(super) payload: Vec<u8>,
    pub(super) made: Instant,
}

impl Message {
    /// What the push service replaces a waiting message by, at most 32 characters. It is
    /// a hash, as the service has no need to know the thread.
    fn topic(&self) -> Option<String> {
        let thread = self.thread.as_ref()?;
        let mut topic = URL_SAFE_NO_PAD.encode(Sha256::digest(thread.to_string()));
        topic.truncate(32);
        Some(topic)
    }
}

/// Where a device's messages go, checked.
#[derive(Clone)]
pub(super) struct Target {
    pub(super) endpoint: Url,
    pub(super) recipient: Recipient,
}

/// What every device's task sends with.
pub(super) struct Sender {
    pub(super) http: reqwest::Client,
    pub(super) vapid: Arc<VapidKey>,
    pub(super) pauses: &'static [Duration],
}

/// Redirects are not followed, as one could lead past the check of the endpoint, and no
/// proxy is used, as it would look the name up instead of [`PublicResolver`].
pub(super) fn http_client(endpoints: PushEndpoints) -> Result<reqwest::Client, String> {
    crate::mcp::install_crypto();
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("qcc/", env!("CARGO_PKG_VERSION")))
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy();
    if endpoints == PushEndpoints::Public {
        builder = builder.https_only(true).dns_resolver(Arc::new(PublicResolver));
    }
    builder.build().map_err(|error| error.to_string())
}

enum Failure {
    /// The subscription is over.
    Gone,
    /// Trying again may help, after this long if the service said so.
    Passing(String, Option<Duration>),
    Final(String),
}

impl Sender {
    async fn send(&self, target: &Target, message: &Message) -> Result<(), Failure> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let audience = target.endpoint.origin().ascii_serialization();
        let expires = (now + SIGNED_FOR).as_secs();
        let kept_for = KEPT_FOR.saturating_sub(message.made.elapsed());
        let mut request = self
            .http
            .post(target.endpoint.clone())
            .header(AUTHORIZATION, self.vapid.authorization(&audience, expires, CONTACT))
            .header("TTL", kept_for.as_secs())
            // Less than high waits until a phone that lies idle wakes up by itself.
            .header("Urgency", "high")
            .header(CONTENT_ENCODING, "aes128gcm")
            .header(CONTENT_TYPE, "application/octet-stream")
            .body(target.recipient.encrypt(&message.payload));
        if let Some(topic) = message.topic() {
            request = request.header("Topic", topic);
        }
        match request.send().await {
            Ok(response) => judge(response.status(), response.headers()),
            Err(error) => Err(Failure::Passing(describe(error), None)),
        }
    }
}

fn judge(status: StatusCode, headers: &HeaderMap) -> Result<(), Failure> {
    match status {
        status if status.is_success() => Ok(()),
        StatusCode::NOT_FOUND | StatusCode::GONE => Err(Failure::Gone),
        StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS => {
            Err(Failure::Passing(status.to_string(), retry_after(headers)))
        }
        status if status.is_server_error() => {
            Err(Failure::Passing(status.to_string(), retry_after(headers)))
        }
        // The body may repeat the endpoint, which is a secret: the status has to do.
        status => Err(Failure::Final(status.to_string())),
    }
}

fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let seconds = headers.get(RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()?;
    Some(Duration::from_secs(seconds).min(MAX_PAUSE))
}

/// The error with its causes and without the endpoint: whoever knows that can try to push.
fn describe(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut text = error.to_string();
    let mut cause = std::error::Error::source(&error);
    while let Some(next) = cause {
        text.push_str(&format!(": {next}"));
        cause = next.source();
    }
    text
}

struct Waiting {
    message: Message,
    tries: usize,
}

fn enqueue(queue: &mut VecDeque<Waiting>, message: Message) {
    if message.thread.is_some() {
        queue.retain(|waiting| waiting.message.thread != message.thread);
    }
    queue.push_back(Waiting { message, tries: 0 });
}

/// A device's task: over once its `messages` are closed. `gone` is told an endpoint whose
/// push service says that the subscription ended.
pub(super) async fn deliver(
    device: String,
    sender: Arc<Sender>,
    target: watch::Receiver<Target>,
    mut messages: UnboundedReceiver<Message>,
    gone: impl Fn(&Url) + Send,
) {
    let mut queue = VecDeque::new();
    loop {
        while let Ok(message) = messages.try_recv() {
            enqueue(&mut queue, message);
        }
        if messages.is_closed() {
            return;
        }
        let Some(next) = queue.front_mut() else {
            match messages.recv().await {
                Some(message) => enqueue(&mut queue, message),
                None => return,
            }
            continue;
        };
        let to = target.borrow().clone();
        let host = to.endpoint.host_str().unwrap_or_default();
        next.tries += 1;
        let tries = next.tries;
        let pause = match sender.send(&to, &next.message).await {
            Ok(()) => {
                tracing::debug!(
                    device,
                    host,
                    tries,
                    "a notification was handed to the push service"
                );
                None
            }
            // The browser may have replaced it while this was on its way.
            Err(Failure::Gone) if target.borrow().endpoint != to.endpoint => Some(Duration::ZERO),
            Err(Failure::Gone) => {
                gone(&to.endpoint);
                None
            }
            Err(Failure::Final(error)) => {
                tracing::warn!(device, host, error, "the push service refused a notification");
                None
            }
            Err(Failure::Passing(error, asked)) => match sender.pauses.get(tries - 1) {
                Some(pause) => {
                    let pause = asked.map_or(*pause, |asked| asked.max(*pause));
                    tracing::info!(
                        device,
                        host,
                        error,
                        ?pause,
                        "a notification was not sent; trying again"
                    );
                    Some(pause)
                }
                None => {
                    tracing::warn!(device, host, error, tries, "gave up on sending a notification");
                    None
                }
            },
        };
        let Some(pause) = pause else {
            queue.pop_front();
            continue;
        };
        let until = tokio::time::Instant::now() + pause;
        loop {
            match tokio::time::timeout_at(until, messages.recv()).await {
                Ok(Some(message)) => enqueue(&mut queue, message),
                Ok(None) => return,
                Err(_) => break,
            }
        }
    }
}
