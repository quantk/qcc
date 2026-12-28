//! Links by which the browser of a remote device plays a video or a sound. A `<video>`
//! cannot send the device's token, so the path it asks for is the permission: a random
//! name for one file, as one device may read it.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use qcc_domain::ThreadId;

use super::auth;

/// A link nobody has asked for this long is forgotten.
const UNUSED_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// The most links kept; the one unused the longest goes first.
const MAX_LINKS: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Link {
    pub(crate) device: String,
    pub(crate) thread_id: ThreadId,
    pub(crate) path: String,
}

#[derive(Debug)]
struct Kept {
    ticket: String,
    link: Link,
    used: Instant,
}

/// The links given out, the one used last at the end.
#[derive(Debug, Default)]
pub(crate) struct Links(Mutex<Vec<Kept>>);

impl Links {
    /// The ticket of `link`: the one it has, so that a player asking again keeps its address.
    pub(crate) fn give(&self, link: Link, now: Instant) -> String {
        let mut links = self.fresh(now);
        if let Some(at) = links.iter().position(|kept| kept.link == link) {
            let mut kept = links.remove(at);
            kept.used = now;
            let ticket = kept.ticket.clone();
            links.push(kept);
            return ticket;
        }
        if links.len() >= MAX_LINKS {
            links.remove(0);
        }
        let ticket = auth::new_token();
        links.push(Kept { ticket: ticket.clone(), link, used: now });
        ticket
    }

    pub(super) fn find(&self, ticket: &str, now: Instant) -> Option<Link> {
        let mut links = self.fresh(now);
        let at = links.iter().position(|kept| kept.ticket == ticket)?;
        let mut kept = links.remove(at);
        kept.used = now;
        let link = kept.link.clone();
        links.push(kept);
        Some(link)
    }

    pub(super) fn clear(&self) {
        self.0.lock().expect("the links are never poisoned").clear();
    }

    fn fresh(&self, now: Instant) -> std::sync::MutexGuard<'_, Vec<Kept>> {
        let mut links = self.0.lock().expect("the links are never poisoned");
        links.retain(|kept| now.saturating_duration_since(kept.used) < UNUSED_FOR);
        links
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(path: &str) -> Link {
        Link { device: "d".into(), thread_id: ThreadId::new("t"), path: path.into() }
    }

    #[test]
    fn a_link_is_kept_while_it_is_used() {
        let links = Links::default();
        let start = Instant::now();
        let ticket = links.give(link("a.mp4"), start);
        assert_eq!(links.give(link("a.mp4"), start), ticket);
        assert_ne!(links.give(link("b.mp4"), start), ticket);

        let later = start + UNUSED_FOR - Duration::from_secs(1);
        assert_eq!(links.find(&ticket, later), Some(link("a.mp4")));
        assert_eq!(
            links.find(&ticket, later + UNUSED_FOR - Duration::from_secs(1)),
            Some(link("a.mp4"))
        );
        assert_eq!(links.find(&ticket, later + UNUSED_FOR * 3), None);
        assert_eq!(links.find("nothing", start), None);
    }

    #[test]
    fn only_so_many_links_are_kept() {
        let links = Links::default();
        let start = Instant::now();
        let first = links.give(link("first"), start);
        for at in 0..MAX_LINKS {
            links.give(link(&format!("{at}.mp4")), start);
        }
        assert_eq!(links.find(&first, start), None);
    }
}
