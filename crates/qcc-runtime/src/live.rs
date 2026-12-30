//! What running commands and tool calls print while they run. Kept in memory only, and
//! only the end of it: the journal gets the output once, when the item completes.

use std::collections::BTreeMap;

use qcc_domain::{ItemId, LiveOutput};

/// How much of an item's output is kept. The same bound holds what waits to be sent.
const KEEP_BYTES: usize = 64 * 1024;
/// How far past that it may grow before the start is cut off, so that a chatty
/// command does not move the whole text on every line.
const SLACK_BYTES: usize = 32 * 1024;

/// What an item printed since its followers were last told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputUpdate {
    Append {
        item_id: ItemId,
        text: String,
    },
    /// More than is worth sending on: the kept end of it all replaces what was sent.
    Replace(LiveOutput),
}

#[derive(Default)]
struct Output {
    text: String,
    skipped_lines: u64,
    printed_at: u64,
    /// The end of `text` not sent yet, in bytes. `None`: it does not follow what was
    /// sent any more.
    unsent: Option<usize>,
}

#[derive(Default)]
pub(crate) struct LiveOutputs {
    items: BTreeMap<ItemId, Output>,
}

impl LiveOutputs {
    pub(crate) fn push(&mut self, item: &ItemId, text: String, now: u64) {
        if text.is_empty() {
            return;
        }
        let output = self
            .items
            .entry(item.clone())
            .or_insert_with(|| Output { unsent: Some(0), ..Default::default() });
        output.text.push_str(&text);
        output.printed_at = now;
        output.unsent = output.unsent.map(|unsent| unsent + text.len());
        if output.text.len() > KEEP_BYTES + SLACK_BYTES {
            output.trim();
        }
    }

    /// The kept end of what the item printed; it is not followed any more.
    pub(crate) fn remove(&mut self, item: &ItemId) -> Option<String> {
        let output = self.items.remove(item)?;
        Some(match output.skipped_lines {
            0 => output.text,
            lines => format!("[{lines} earlier lines were not kept]\n{}", output.text),
        })
    }

    pub(crate) fn has_updates(&self) -> bool {
        self.items.values().any(|output| output.unsent != Some(0))
    }

    pub(crate) fn take_updates(&mut self) -> Vec<OutputUpdate> {
        let changed = self.items.iter_mut().filter(|(_, output)| output.unsent != Some(0));
        changed
            .map(|(item, output)| match output.unsent.replace(0) {
                Some(unsent) => OutputUpdate::Append {
                    item_id: item.clone(),
                    text: output.text[output.text.len() - unsent..].to_owned(),
                },
                None => OutputUpdate::Replace(output.live(item)),
            })
            .collect()
    }

    pub(crate) fn snapshot(&self) -> Vec<LiveOutput> {
        self.items.iter().map(|(item, output)| output.live(item)).collect()
    }
}

impl Output {
    fn live(&self, item: &ItemId) -> LiveOutput {
        LiveOutput {
            item_id: item.clone(),
            text: self.text.clone(),
            skipped_lines: self.skipped_lines,
            at: self.printed_at,
        }
    }

    /// Keep the end, from the start of a line where there is one.
    fn trim(&mut self) {
        let from = (self.text.len() - KEEP_BYTES..self.text.len())
            .find(|at| self.text.is_char_boundary(*at))
            .unwrap_or(self.text.len());
        let cut = self.text[from..].find('\n').map_or(from, |newline| from + newline + 1);
        // One endless line: nothing whole to keep.
        let cut = if cut == self.text.len() { from } else { cut };
        self.skipped_lines += self.text[..cut].matches('\n').count() as u64;
        self.text.drain(..cut);
        self.unsent = self.unsent.filter(|unsent| *unsent <= self.text.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn append(id: &ItemId, text: &str) -> OutputUpdate {
        OutputUpdate::Append { item_id: id.clone(), text: text.into() }
    }

    #[test]
    fn chunks_between_two_looks_come_as_one() {
        let id = ItemId::new("i");
        let mut outputs = LiveOutputs::default();
        outputs.push(&id, "one\n".into(), 1);
        outputs.push(&id, "two\n".into(), 1);
        assert!(outputs.has_updates());
        assert_eq!(outputs.take_updates(), [append(&id, "one\ntwo\n")]);
        assert!(!outputs.has_updates());
        outputs.push(&id, "three\n".into(), 2);
        let kept = &outputs.snapshot()[0];
        assert_eq!((kept.text.as_str(), kept.at), ("one\ntwo\nthree\n", 2));
        assert_eq!(outputs.take_updates(), [append(&id, "three\n")]);
        outputs.remove(&id);
        assert!(outputs.snapshot().is_empty() && !outputs.has_updates());
    }

    #[test]
    fn only_the_end_of_a_long_output_is_kept() {
        let id = ItemId::new("i");
        let mut outputs = LiveOutputs::default();
        let lines = 40_000;
        for n in 0..lines {
            outputs.push(&id, format!("line {n}\n"), 1);
        }
        let [OutputUpdate::Replace(live)] = &outputs.take_updates()[..] else {
            panic!("what was not sent is longer than what is kept");
        };
        assert!(live.text.len() <= KEEP_BYTES + SLACK_BYTES);
        assert!(live.text.ends_with(&format!("line {}\n", lines - 1)));
        assert!(live.text.starts_with(&format!("line {}\n", live.skipped_lines)));
        // Followers have the end now: what comes next follows it.
        outputs.push(&id, "more\n".into(), 1);
        assert_eq!(outputs.take_updates(), [append(&id, "more\n")]);
    }

    #[test]
    fn a_line_without_an_end_is_cut_at_a_character() {
        let id = ItemId::new("i");
        let mut outputs = LiveOutputs::default();
        outputs.push(&id, "ы".repeat(KEEP_BYTES), 1);
        let live = outputs.snapshot().remove(0);
        assert_eq!((live.text.len(), live.skipped_lines), (KEEP_BYTES, 0));
    }
}
