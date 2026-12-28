//! Web Push: notifications to the browsers of paired devices, which show them with the
//! app closed. A plugin decides what is worth one (`notifications` import); here it is
//! encrypted for each device that subscribed and handed to its browser's push service.
//!
//! The state is the core's (`push.*` methods); sending runs in a task per device.

mod crypto;
mod delivery;
mod endpoint;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use qcc_domain::ThreadId;
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{PushStatusResult, PushSubscribeParams};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use url::Url;

use crate::user_file::UserFile;
use crypto::{MAX_PLAINTEXT, Recipient, VapidKey};
use delivery::{Message, Sender, Target};
pub use endpoint::PushEndpoints;

/// The contents of `push.json`.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Stored {
    /// Made when the first device asks. Subscriptions made with another key are void.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vapid_private_key: Option<String>,
    /// By device id.
    #[serde(default)]
    subscriptions: BTreeMap<String, PushSubscribeParams>,
}

/// Called, off the core, with a device and the endpoint its push service says is gone.
type Gone = Arc<dyn Fn(String, Url) + Send + Sync>;

/// A running task that sends to one device.
struct Outbox {
    messages: UnboundedSender<Message>,
    target: watch::Sender<Target>,
}

pub(crate) struct Push {
    file: UserFile<Stored>,
    stored: Stored,
    endpoints: PushEndpoints,
    pauses: &'static [Duration],
    /// Made with the first message.
    sender: Option<Arc<Sender>>,
    outboxes: HashMap<String, Outbox>,
    gone: Gone,
}

fn internal(message: String) -> RpcError {
    RpcError::new(codes::INTERNAL_ERROR, message)
}

fn target(endpoints: PushEndpoints, subscription: &PushSubscribeParams) -> Result<Target, String> {
    Ok(Target {
        endpoint: endpoints.check(&subscription.endpoint)?,
        recipient: Recipient::parse(&subscription.p256dh, &subscription.auth)?,
    })
}

/// What the service worker gets, cut to what a push may hold.
fn payload(title: &str, body: &str, thread: Option<&ThreadId>) -> Vec<u8> {
    let mut body = body.to_owned();
    loop {
        let message = json!({ "title": title, "body": body, "thread": thread });
        let bytes = message.to_string().into_bytes();
        if bytes.len() <= MAX_PLAINTEXT || body.is_empty() {
            return bytes;
        }
        let kept = body.chars().count() * 3 / 4;
        body = if kept == 0 { String::new() } else { crate::core::clip(body, kept) };
    }
}

impl Push {
    /// Subscriptions of devices that `paired` does not know are dropped: their device was
    /// revoked, and what it subscribed goes with it.
    pub(crate) fn open(
        file: PathBuf,
        endpoints: PushEndpoints,
        paired: impl Fn(&str) -> bool,
        gone: Gone,
    ) -> Self {
        let (file, mut stored) = UserFile::open(file, |text| serde_json::from_str::<Stored>(text));
        stored.subscriptions.retain(|device, _| paired(device));
        Self {
            file,
            stored,
            endpoints,
            pauses: delivery::PAUSES,
            sender: None,
            outboxes: HashMap::new(),
            gone,
        }
    }

    pub(crate) fn status(&mut self, device: &str) -> Result<PushStatusResult, RpcError> {
        let public_key = self.key()?.public().to_owned();
        let endpoint = self.stored.subscriptions.get(device).map(|each| each.endpoint.clone());
        Ok(PushStatusResult { public_key, endpoint })
    }

    /// The daemon's key, made if there is none.
    fn key(&mut self) -> Result<VapidKey, RpcError> {
        if let Some(key) = self.stored.vapid_private_key.as_deref().and_then(VapidKey::parse) {
            return Ok(key);
        }
        let key = VapidKey::generate();
        // What was subscribed with the old key, if there was one, is lost with it.
        let stored =
            Stored { vapid_private_key: Some(key.to_stored()), subscriptions: BTreeMap::new() };
        self.save(stored)?;
        self.outboxes.clear();
        self.sender = None;
        Ok(key)
    }

    pub(crate) fn subscribe(
        &mut self,
        device: &str,
        subscription: PushSubscribeParams,
    ) -> Result<PushStatusResult, RpcError> {
        let target = target(self.endpoints, &subscription)
            .map_err(|message| RpcError::new(codes::INVALID_PARAMS, message))?;
        self.key()?;
        if self.stored.subscriptions.get(device) != Some(&subscription) {
            let mut stored = self.stored.clone();
            // A browser paired again under another id would be told everything twice.
            let same = |other: &PushSubscribeParams| other.endpoint == subscription.endpoint;
            stored.subscriptions.retain(|_, other| !same(other));
            stored.subscriptions.insert(device.to_owned(), subscription);
            self.save(stored)?;
            let subscriptions = &self.stored.subscriptions;
            self.outboxes.retain(|device, _| subscriptions.contains_key(device));
            if let Some(outbox) = self.outboxes.get(device) {
                outbox.target.send_replace(target);
            }
            tracing::info!(device, "a device subscribed to notifications");
        }
        self.status(device)
    }

    pub(crate) fn unsubscribe(&mut self, device: &str) -> Result<PushStatusResult, RpcError> {
        self.forget(device)?;
        self.status(device)
    }

    pub(crate) fn forget(&mut self, device: &str) -> Result<(), RpcError> {
        self.outboxes.remove(device);
        if self.stored.subscriptions.contains_key(device) {
            let mut stored = self.stored.clone();
            stored.subscriptions.remove(device);
            // Gone from memory even if the disk refuses: a revoked device hears no more.
            let saved = self.save(stored.clone());
            self.stored = stored;
            saved?;
            tracing::info!(device, "a device's subscription to notifications was removed");
        }
        Ok(())
    }

    /// The push service said that this subscription ended, unless the device has another
    /// one by now.
    pub(crate) fn gone(&mut self, device: &str, endpoint: &Url) {
        let current = self.stored.subscriptions.get(device);
        let current = current.and_then(|current| Url::parse(&current.endpoint).ok());
        if current.as_ref() != Some(endpoint) {
            return;
        }
        tracing::info!(device, "the push service ended a device's subscription");
        if let Err(error) = self.forget(device) {
            tracing::warn!(device, error = error.message, "cannot save that a subscription ended");
        }
    }

    /// Returns at once; how it went is in the log.
    pub(crate) fn send(&mut self, title: &str, body: &str, thread: Option<&ThreadId>) {
        if self.stored.subscriptions.is_empty() {
            return;
        }
        let sender = match self.sender() {
            Ok(sender) => sender,
            Err(error) => return tracing::error!(error, "cannot send notifications to devices"),
        };
        let message = Message {
            thread: thread.cloned(),
            payload: payload(title, body, thread),
            made: Instant::now(),
        };
        for (device, subscription) in &self.stored.subscriptions {
            if !self.outboxes.contains_key(device) {
                // It was checked when it came; the file may have been edited since.
                let target = match target(self.endpoints, subscription) {
                    Ok(target) => target,
                    Err(error) => {
                        tracing::warn!(device, error, "cannot use a device's subscription");
                        continue;
                    }
                };
                self.outboxes.insert(device.clone(), self.start(device, sender.clone(), target));
            }
            let _ = self.outboxes[device].messages.send(message.clone());
        }
    }

    fn sender(&mut self) -> Result<Arc<Sender>, String> {
        if let Some(sender) = &self.sender {
            return Ok(sender.clone());
        }
        let vapid = Arc::new(self.key().map_err(|error| error.message)?);
        let http = delivery::http_client(self.endpoints)?;
        let sender = Arc::new(Sender { http, vapid, pauses: self.pauses });
        self.sender = Some(sender.clone());
        Ok(sender)
    }

    fn start(&self, device: &str, sender: Arc<Sender>, target: Target) -> Outbox {
        let (messages, received) = unbounded_channel();
        let (target, targets) = watch::channel(target);
        let (tell, id) = (self.gone.clone(), device.to_owned());
        let gone = move |endpoint: &Url| tell(id.clone(), endpoint.clone());
        tokio::spawn(delivery::deliver(device.to_owned(), sender, targets, received, gone));
        Outbox { messages, target }
    }

    fn save(&mut self, stored: Stored) -> Result<(), RpcError> {
        self.file.save(&stored).map_err(|error| {
            internal(format!("cannot write {}: {error}", self.file.path().display()))
        })?;
        self.stored = stored;
        Ok(())
    }
}
