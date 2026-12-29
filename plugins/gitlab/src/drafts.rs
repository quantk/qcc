//! Drafts of the user's on a merge request. GitLab publishes all of them at once, those
//! the user began on its site and those uploaded from here, so which is whose matters: a
//! draft of ours that an errand cut short left there is taken away, or it would come out
//! with the next ones although the user sends it again.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use qcc_forge::tracker;
use qcc_plugin_sdk::http::Request;
use qcc_plugin_sdk::prelude::*;
use serde::{Deserialize, Serialize};

use crate::comments::{inert, same_text};
use crate::errand::{Answer, Errand, Next, Place, read};

const MAX_PAGES: u32 = 10;
/// A server may still be at an upload it did not answer.
const LATE_MS: u64 = 10 * 60 * 1000;

#[derive(Debug, Clone, Deserialize)]
pub struct Draft {
    pub id: u64,
    #[serde(default)]
    pub note: String,
    discussion_id: Option<String>,
    #[serde(default)]
    resolve_discussion: bool,
    position: Option<Position>,
}

#[derive(Debug, Clone, Deserialize)]
struct Position {
    new_path: Option<String>,
    old_path: Option<String>,
    new_line: Option<u32>,
    old_line: Option<u32>,
}

impl Draft {
    pub fn is(&self, seen: &BegunComment) -> bool {
        self.id.to_string() == seen.id && self.note == seen.text
    }
}

impl From<Draft> for BegunComment {
    fn from(draft: Draft) -> Self {
        let mut notes = Vec::new();
        if draft.discussion_id.is_some() {
            notes.push("a reply in a discussion");
        }
        if draft.resolve_discussion {
            notes.push("resolves the discussion");
        }
        if inert(&draft.note) != draft.note.replace("\r\n", "\n") {
            notes.push("GitLab runs its lines that begin with /");
        }
        let position = draft.position;
        let line = position.as_ref().and_then(|at| at.new_line.or(at.old_line));
        Self {
            id: draft.id.to_string(),
            text: draft.note,
            path: position.and_then(|at| at.new_path.or(at.old_path)),
            line,
            note: (!notes.is_empty()).then(|| notes.join(", ")),
        }
    }
}

/// The drafts as they are read, page by page.
#[derive(Default)]
pub struct Reading {
    page: u32,
    found: Vec<Draft>,
}

pub enum Page {
    More(Reading),
    All(Vec<Draft>),
}

impl Reading {
    pub fn request(&self, place: &Place) -> Request {
        place.get(&format!("/draft_notes?per_page=100&page={}", self.page + 1))
    }

    pub fn on_answer(mut self, place: &Place, answer: Answer) -> Result<Page, String> {
        let reply = read(place, answer)?;
        let drafts: Vec<Draft> = serde_json::from_slice(&reply.body)
            .map_err(|error| format!("GitLab answered with something else than drafts: {error}"))?;
        self.found.extend(drafts);
        self.page += 1;
        let next = tracker::header(&reply.headers, "x-next-page");
        if next.is_none_or(|next| next.trim().is_empty()) {
            return Ok(Page::All(self.found));
        }
        if self.page >= MAX_PAGES {
            return Err("the merge request has too many drafts of yours".into());
        }
        Ok(Page::More(self))
    }
}

/// An older GitLab has no drafts in its API.
pub fn has_no_drafts(answer: &Answer) -> bool {
    answer.as_ref().is_ok_and(|reply| matches!(reply.status, 404 | 405))
}

/// What was uploaded to a merge request and not yet published, kept so that it is known
/// after a restart.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Uploads {
    /// When the latest upload was begun.
    at: u64,
    /// Drafts that were there before: the user's own.
    before: Vec<u64>,
    /// Ours, by the ids GitLab gave them.
    pub ids: Vec<u64>,
    /// Texts whose upload was not answered.
    unanswered: Vec<String>,
}

pub fn now_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// Of all merge requests, by their addresses: too long for a key each.
const KEPT: &str = "uploads";

type Kept = BTreeMap<String, Uploads>;

fn name(place: &Place) -> String {
    format!("{}/{}!{}", place.instance.url, place.project, place.iid)
}

fn kept() -> Kept {
    let kept = kv::get(KEPT).ok().flatten();
    kept.and_then(|kept| serde_json::from_slice(&kept).ok()).unwrap_or_default()
}

fn keep(kept: &Kept) -> Result<(), String> {
    if kept.is_empty() {
        return kv::remove(KEPT);
    }
    kv::put(KEPT, &serde_json::to_vec(kept).map_err(|error| error.to_string())?)
}

impl Uploads {
    pub fn load(place: &Place) -> Option<Self> {
        kept().remove(&name(place))
    }

    /// Those of an errand that is about to begin.
    pub fn begin(place: &Place, before: Vec<u64>) -> Self {
        let unanswered = Self::load(place).map(|left| left.unanswered).unwrap_or_default();
        Self { at: 0, before, ids: Vec::new(), unanswered }
    }

    /// Nothing is uploaded that could not be told from the user's own drafts later.
    fn save(&self, place: &Place) -> Result<(), String> {
        let mut kept = kept();
        kept.insert(name(place), self.clone());
        keep(&kept)
            .map_err(|error| format!("cannot keep what is uploaded, so nothing was sent: {error}"))
    }

    pub fn uploading(&mut self, place: &Place, text: String) -> Result<(), String> {
        self.at = now_ms();
        self.unanswered.push(text);
        self.save(place)
    }

    /// `id` of the draft, or `None` when GitLab refused it.
    pub fn uploaded(&mut self, place: &Place, id: Option<u64>) {
        self.unanswered.pop();
        self.ids.extend(id);
        if let Err(error) = self.save(place) {
            log::warn(error);
        }
    }

    pub fn has(&self, draft: &Draft) -> bool {
        self.ids.contains(&draft.id)
            || (!self.before.contains(&draft.id)
                && self.unanswered.iter().any(|text| same_text(&draft.note, text)))
    }

    /// All of `ids` are published or taken away.
    pub fn settle(mut self, place: &Place) {
        self.ids.clear();
        if now_ms() > self.at.saturating_add(LATE_MS) {
            self.unanswered.clear();
        }
        let mut kept = kept();
        if self.unanswered.is_empty() {
            kept.remove(&name(place));
        } else {
            kept.insert(name(place), self);
        }
        if let Err(error) = keep(&kept) {
            log::warn(error);
        }
    }
}

/// What follows once our drafts are gone.
pub enum Then {
    /// `alone`: it must not run beside a draft of ours that would not go.
    Go {
        errand: Box<dyn Errand>,
        alone: bool,
    },
    End(Result<Box<Outcome>, String>),
}

impl Then {
    pub fn go(errand: impl Errand + 'static, alone: bool) -> Self {
        Self::Go { errand: Box::new(errand), alone }
    }

    fn next(self, stayed: bool) -> Result<Next, String> {
        const STAYED: &str =
            "Drafts that qcc uploaded stay on GitLab: it takes them away next time";
        match self {
            Self::Go { alone: true, .. } if stayed => Err(format!("Nothing was sent. {STAYED}")),
            Self::Go { errand, .. } => Ok(Next::Ask(errand)),
            Self::End(Ok(outcome)) => Ok(Next::Done(outcome)),
            Self::End(Err(error)) if stayed => Err(format!("{error}. {STAYED}")),
            Self::End(Err(error)) => Err(error),
        }
    }
}

/// Takes away what we uploaded and did not publish.
pub struct TakeAway {
    uploads: Uploads,
    step: Step,
    then: Then,
}

enum Step {
    List(Reading),
    Delete { left: Vec<u64>, stayed: bool },
}

impl TakeAway {
    /// Goes on at once if there is nothing of ours.
    pub fn before(place: &Place, then: Then) -> Result<Next, String> {
        match Uploads::load(place) {
            Some(uploads) => Self::of(uploads, then),
            None => then.next(false),
        }
    }

    pub fn of(uploads: Uploads, then: Then) -> Result<Next, String> {
        Ok(Next::ask(Self { uploads, step: Step::List(Reading::default()), then }))
    }

    fn delete(self, place: &Place, left: Vec<u64>, stayed: bool) -> Result<Next, String> {
        if !left.is_empty() {
            return Ok(Next::ask(Self { step: Step::Delete { left, stayed }, ..self }));
        }
        if !stayed {
            self.uploads.settle(place);
        }
        self.then.next(stayed)
    }
}

impl Errand for TakeAway {
    fn request(&self, place: &Place) -> Request {
        match &self.step {
            Step::List(reading) => reading.request(place),
            Step::Delete { left, .. } => {
                let id = left.last().copied().unwrap_or_default();
                place.request("DELETE", place.url(&format!("/draft_notes/{id}")), None)
            }
        }
    }

    fn on_answer(mut self: Box<Self>, place: &Place, answer: Answer) -> Result<Next, String> {
        let step = std::mem::replace(&mut self.step, Step::List(Reading::default()));
        match step {
            Step::List(_) if has_no_drafts(&answer) => self.delete(place, Vec::new(), false),
            Step::List(reading) => match reading.on_answer(place, answer) {
                Ok(Page::More(reading)) => {
                    Ok(Next::ask(Self { step: Step::List(reading), ..*self }))
                }
                Ok(Page::All(drafts)) => {
                    let ours = drafts.iter().filter(|draft| self.uploads.has(draft));
                    let left = ours.map(|draft| draft.id).collect();
                    self.delete(place, left, false)
                }
                // Those with a known id can go all the same; there may be others.
                Err(_) => {
                    let left = self.uploads.ids.clone();
                    let stayed = left.is_empty() || !self.uploads.unanswered.is_empty();
                    self.delete(place, left, stayed)
                }
            },
            Step::Delete { mut left, stayed } => {
                left.pop();
                let gone = answer
                    .is_ok_and(|reply| (200..300).contains(&reply.status) || reply.status == 404);
                self.delete(place, left, stayed || !gone)
            }
        }
    }

    fn uploads(&self) -> bool {
        true
    }
}

/// What the user began on the site.
#[derive(Default)]
pub struct Begun(Reading);

impl Errand for Begun {
    fn request(&self, place: &Place) -> Request {
        self.0.request(place)
    }

    fn on_answer(self: Box<Self>, place: &Place, answer: Answer) -> Result<Next, String> {
        if has_no_drafts(&answer) {
            return Ok(Next::done(Outcome::ReviewBegun(Vec::new())));
        }
        let mut drafts = match self.0.on_answer(place, answer)? {
            Page::More(reading) => return Ok(Next::ask(Self(reading))),
            Page::All(drafts) => drafts,
        };
        if let Some(ours) = Uploads::load(place) {
            drafts.retain(|draft| !ours.has(draft));
        }
        let begun = drafts.into_iter().map(BegunComment::from).collect();
        Ok(Next::done(Outcome::ReviewBegun(begun)))
    }
}
