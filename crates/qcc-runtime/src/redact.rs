//! Secret values never reach the timeline: every event a thread emits passes here
//! before it is folded into the projection and handed to the caller.

use std::collections::HashMap;
use std::sync::Arc;

use qcc_domain::{EventPayload, ItemId, Redactor, StreamRedactor};

#[derive(Default)]
pub(crate) struct Redaction {
    redactor: Arc<Redactor>,
    /// Streamed text holding back what may be the start of a value, by item.
    streams: HashMap<ItemId, StreamRedactor>,
}

impl Redaction {
    pub(crate) fn set(&mut self, redactor: Arc<Redactor>) {
        self.redactor = redactor;
    }

    /// A chunk of what a running item printed. The same holding back as for streamed
    /// text; the item's text and its output never stream at once.
    pub(crate) fn output(&mut self, item: &ItemId, text: &str) -> String {
        if self.redactor.is_empty() && self.streams.is_empty() {
            return text.to_owned();
        }
        self.streams.entry(item.clone()).or_default().feed_text(&self.redactor, text)
    }

    pub(crate) fn payload(&mut self, payload: EventPayload) -> EventPayload {
        if self.redactor.is_empty() && self.streams.is_empty() {
            return payload;
        }
        match payload {
            // A value may be cut in two by the agent's chunks. The part held back
            // comes out with the item's next chunk; if none comes, the completed
            // item carries the whole text anyway.
            EventPayload::ItemTextDelta { item_id, text } => {
                let stream = self.streams.entry(item_id.clone()).or_default();
                let text = stream.feed_text(&self.redactor, &text);
                if !stream.is_holding() {
                    self.streams.remove(&item_id);
                }
                EventPayload::ItemTextDelta { item_id, text }
            }
            payload => {
                if let EventPayload::ItemCompleted { item, .. } = &payload {
                    self.streams.remove(&item.id);
                }
                if self.redactor.is_empty() {
                    return payload;
                }
                let Ok(mut value) = serde_json::to_value(&payload) else { return payload };
                if !self.redactor.redact_json(&mut value) {
                    return payload;
                }
                // Only a value equal to a word of the event's own shape (a tag, a
                // status) makes it unreadable; such a value is in every event anyway.
                serde_json::from_value(value).unwrap_or(payload)
            }
        }
    }
}
