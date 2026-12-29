//! Comments the user sends to the author all at once: each is uploaded as a draft, and
//! GitLab publishes the drafts in one request. That one takes every draft the user has on
//! the merge request, so the list is read right before it: anything the user was not shown
//! stops it, and what was uploaded is taken away again.
//!
//! Up to the publishing an error says for certain that nothing was sent. After it there are
//! no errors, only what became of each comment. GitLab gets the texts of the comments and
//! nothing else: no summary and no verdict of a review.

use qcc_plugin_sdk::http::Request;
use qcc_plugin_sdk::prelude::*;
use serde_json::{Value, json};

use crate::approval::Decide;
use crate::client;
use crate::comments::{
    Notes, Older, Past, Posted, Posting, ask_me, ask_notes, inert, is_misplaced, is_several,
    notes_by, parse_me, position, posted, same_text, stands,
};
use crate::drafts::{Draft, Page, Reading, TakeAway, Then, Uploads, has_no_drafts, now_ms};
use crate::errand::{Answer, Errand, Next, Place, is_lost, read};
use crate::review::api::Refs;

/// The app gives up on an errand after 300 s. Nothing may go out after that, as the user
/// could be sending it again.
const PUBLISH_WITHIN_MS: u64 = 90_000;
const POST_WITHIN_MS: u64 = 200_000;

/// The comments on their way as drafts.
pub struct Batch {
    submission: ReviewSubmission,
    began: u64,
    /// What they are placed by and the address of the merge request.
    at: Option<(Refs, String)>,
    uploads: Uploads,
    /// The draft of each comment uploaded so far.
    drafts: Vec<u64>,
    sent: Vec<CommentOutcome>,
    begun_left: u32,
    step: Step,
}

enum Step {
    Look,
    Compare(Reading),
    /// The next comment; `whole`: with all of its lines.
    Upload {
        whole: bool,
    },
    LookAgain,
    CompareAgain(Reading),
    Publish,
    /// What is still a draft; with why, if GitLab said.
    Check(Reading, Vec<(u64, String)>),
    Me,
    /// Where the comments are that are not found yet.
    Addresses {
        me: String,
        page: u32,
        left: Vec<usize>,
    },
}

fn count<T>(items: &[T]) -> u32 {
    u32::try_from(items.len()).unwrap_or(u32::MAX)
}

fn submitted(
    comments: Vec<CommentOutcome>,
    begun_left: u32,
    approval: Option<ApprovalOutcome>,
) -> Outcome {
    Outcome::ReviewSubmitted(SubmissionOutcome::Sent(Submitted { comments, begun_left, approval }))
}

/// The discussion a comment is an answer in.
fn answered(target: &CommentTarget) -> Option<String> {
    match target {
        CommentTarget::Discussion(id) => Some(id.clone()),
        _ => None,
    }
}

fn past(past: Past) -> Outcome {
    Outcome::ReviewSubmitted(match past {
        Past::Behind => SubmissionOutcome::Behind,
        Past::Over(state) => SubmissionOutcome::Over(state),
    })
}

impl Batch {
    pub fn new(submission: ReviewSubmission) -> Self {
        Self {
            submission,
            began: now_ms(),
            at: None,
            uploads: Uploads::default(),
            drafts: Vec::new(),
            sent: Vec::new(),
            begun_left: 0,
            step: Step::Look,
        }
    }

    fn to(self, step: Step) -> Result<Next, String> {
        Ok(Next::ask(Self { step, ..self }))
    }

    /// Nothing is published: ours go, and the user hears `why`.
    fn stop(self, why: Result<Outcome, String>) -> Result<Next, String> {
        TakeAway::of(self.uploads, Then::End(why.map(Box::new)))
    }

    /// One comment is the reason why none is sent.
    fn stop_at(self, at: usize, outcome: CommentOutcome) -> Result<Next, String> {
        let mut comments = vec![CommentOutcome::Held; self.submission.comments.len()];
        comments[at] = outcome;
        let begun = count(&self.submission.begun);
        self.stop(Ok(submitted(comments, begun, None)))
    }

    fn singly(self) -> Singly {
        Singly { submission: self.submission, began: self.began, sent: Vec::new(), posting: None }
    }

    fn upload_next(mut self, place: &Place) -> Result<Next, String> {
        let Some(comment) = self.submission.comments.get(self.drafts.len()) else {
            return self.to(Step::LookAgain);
        };
        let whole = is_several(&comment.target);
        match self.uploads.uploading(place, inert(&comment.text)) {
            Ok(()) => self.to(Step::Upload { whole }),
            Err(error) => self.stop(Err(error)),
        }
    }

    fn uploaded(mut self, place: &Place, whole: bool, answer: Answer) -> Result<Next, String> {
        let at = self.drafts.len();
        if is_lost(&answer) {
            let said = match answer {
                Ok(reply) => client::error_message(reply.status, &reply.body),
                Err(error) => place.no_answer(&error),
            };
            return self.stop(Err(format!("Nothing was sent: {said}")));
        }
        let missing = has_no_drafts(&answer);
        let reply = answer?;
        let target = &self.submission.comments[at].target;
        if (200..300).contains(&reply.status) {
            let draft: Value = serde_json::from_slice(&reply.body).unwrap_or_default();
            let Some(id) = draft["id"].as_u64() else {
                return self.stop(Err("GitLab did not say what it made of a draft, so nothing \
                                      was sent"
                    .into()));
            };
            // GitLab takes a draft on a line it does not know, and never publishes it.
            let nowhere = matches!(target, CommentTarget::Lines(_))
                && draft.get("line_code") == Some(&Value::Null);
            self.uploads.uploaded(place, Some(id));
            self.drafts.push(id);
            if nowhere {
                let why = "the line is not in the changes as GitLab has them".to_owned();
                return self.stop_at(at, CommentOutcome::Misplaced(why));
            }
            return self.upload_next(place);
        }
        self.uploads.uploaded(place, None);
        if missing && at == 0 {
            return Ok(Next::ask(self.singly()));
        }
        let said = client::write_error_message(reply.status, &reply.body);
        if is_misplaced(&reply, target) {
            if whole {
                let text = inert(&self.submission.comments[at].text);
                return match self.uploads.uploading(place, text) {
                    Ok(()) => self.to(Step::Upload { whole: false }),
                    Err(error) => self.stop(Err(error)),
                };
            }
            return self.stop_at(at, CommentOutcome::Misplaced(said));
        }
        if matches!(reply.status, 400 | 413 | 422) {
            return self.stop_at(at, CommentOutcome::Refused(said));
        }
        self.stop(Err(said))
    }

    fn compare(mut self, place: &Place, drafts: &[Draft]) -> Result<Next, String> {
        let begun = &self.submission.begun;
        let seen = |draft: &Draft| begun.iter().any(|seen| draft.is(seen));
        if drafts.len() != begun.len() || !drafts.iter().all(seen) {
            return Ok(Next::done(Outcome::ReviewSubmitted(SubmissionOutcome::BegunChanged)));
        }
        self.uploads = Uploads::begin(place, drafts.iter().map(|draft| draft.id).collect());
        self.upload_next(place)
    }

    fn compare_again(self, drafts: &[Draft]) -> Result<Next, String> {
        let there = |id: &u64| drafts.iter().any(|draft| draft.id == *id);
        if !self.drafts.iter().all(there) {
            // The user published or removed them on the site while they were on their way.
            let outcome = |id: &u64| {
                if there(id) {
                    CommentOutcome::Held
                } else {
                    CommentOutcome::Unsure("its draft is gone from GitLab".into())
                }
            };
            let comments = self.drafts.iter().map(outcome).collect();
            let begun = &self.submission.begun;
            let left: Vec<_> =
                begun.iter().filter(|seen| drafts.iter().any(|d| d.is(seen))).collect();
            let outcome = submitted(comments, count(&left), None);
            return self.stop(Ok(outcome));
        }
        let begun = &self.submission.begun;
        let known = |draft: &Draft| {
            self.drafts.contains(&draft.id) || begun.iter().any(|seen| draft.is(seen))
        };
        if drafts.len() != begun.len() + self.drafts.len() || !drafts.iter().all(known) {
            return self.stop(Ok(Outcome::ReviewSubmitted(SubmissionOutcome::BegunChanged)));
        }
        if now_ms() > self.began.saturating_add(PUBLISH_WITHIN_MS) {
            return self.stop(Err("GitLab was too slow, so nothing was sent".into()));
        }
        self.to(Step::Publish)
    }

    fn published(self, place: &Place, answer: Answer) -> Result<Next, String> {
        if is_lost(&answer) {
            // The drafts are left alone: GitLab may be publishing them just now. They are
            // taken away before the comments are looked for.
            let said = match answer {
                Ok(reply) => client::error_message(reply.status, &reply.body),
                Err(error) => place.no_answer(&error),
            };
            return Ok(Next::done(self.all_unsure(said)));
        }
        if has_no_drafts(&answer) {
            let uploads = self.uploads.clone();
            return TakeAway::of(uploads, Then::go(self.singly(), true));
        }
        let reply = answer?;
        if !(200..300).contains(&reply.status) {
            return self.stop(Err(client::write_error_message(reply.status, &reply.body)));
        }
        self.to(Step::Check(Reading::default(), unpublished(&reply.body)))
    }

    fn all_unsure(&self, said: String) -> Outcome {
        let comments = vec![CommentOutcome::Unsure(said); self.submission.comments.len()];
        submitted(comments, 0, None)
    }

    fn check(
        mut self,
        place: &Place,
        drafts: &[Draft],
        why: &[(u64, String)],
    ) -> Result<Next, String> {
        let web_url = self.at.as_ref().map(|(_, web_url)| web_url.clone()).unwrap_or_default();
        let outcome = |id: &u64| {
            if !drafts.iter().any(|draft| draft.id == *id) {
                let id = format!("draft-{id}");
                let at = self.drafts.iter().position(|draft| format!("draft-{draft}") == id);
                let discussion = at.and_then(|at| answered(&self.submission.comments[at].target));
                let url = web_url.clone();
                return CommentOutcome::Posted(PostedComment { id, url, discussion });
            }
            let why = why.iter().find(|(draft, _)| draft == id).map(|(_, why)| why.clone());
            CommentOutcome::Refused(
                why.unwrap_or_else(|| "GitLab did not publish it and did not say why".into()),
            )
        };
        self.sent = self.drafts.iter().map(outcome).collect();
        let begun = &self.submission.begun;
        let left: Vec<_> = begun
            .iter()
            .filter(|seen| drafts.iter().any(|d| d.id.to_string() == seen.id))
            .collect();
        self.begun_left = count(&left);
        let uploads = std::mem::take(&mut self.uploads);
        let stayed = self.sent.iter().any(|sent| matches!(sent, CommentOutcome::Refused(_)));
        let looking = Self { step: Step::Me, ..self };
        if stayed {
            return TakeAway::of(uploads, Then::go(looking, false));
        }
        uploads.settle(place);
        Ok(Next::ask(looking))
    }

    /// GitLab publishes drafts in their order, so of equal texts the newest is the last.
    fn addresses(mut self, reply: &HttpReply, step: (String, u32, Vec<usize>)) -> Next {
        let (me, page, mut left) = step;
        let Ok(Notes { notes, next }) = notes_by(reply, &me, self.began, page) else {
            return self.finish();
        };
        let web_url = self.at.as_ref().map(|(_, web_url)| web_url.clone()).unwrap_or_default();
        for note in notes {
            let is_it =
                |at: &usize| same_text(&note.body, &inert(&self.submission.comments[*at].text));
            if let Some(found) = left.iter().rposition(is_it) {
                let at = left.remove(found);
                let discussion = answered(&self.submission.comments[at].target);
                let posted = PostedComment { discussion, ..posted(&web_url, note.id) };
                self.sent[at] = CommentOutcome::Posted(posted);
            }
        }
        match next {
            Older::Page(page) if !left.is_empty() => {
                Next::ask(Self { step: Step::Addresses { me, page, left }, ..self })
            }
            _ => self.finish(),
        }
    }

    fn finish(self) -> Next {
        approve_if_all_sent(self.submission, self.sent, self.begun_left)
    }
}

/// The user approves with all they have to say, so a comment that did not arrive holds the
/// approval back.
fn approve_if_all_sent(
    submission: ReviewSubmission,
    sent: Vec<CommentOutcome>,
    begun_left: u32,
) -> Next {
    let all = begun_left == 0 && sent.iter().all(|one| matches!(one, CommentOutcome::Posted(_)));
    if !submission.approve || !all {
        return Next::done(submitted(sent, begun_left, None));
    }
    Next::ask(Decide::approve(submission.head, move |approval| {
        submitted(sent, begun_left, Some(approval))
    }))
}

/// The drafts GitLab says it could not publish. The API documents no such field.
fn unpublished(body: &[u8]) -> Vec<(u64, String)> {
    let answer: Value = serde_json::from_slice(body).unwrap_or_default();
    let drafts = answer["unpublished_drafts"].as_array().cloned().unwrap_or_default();
    let read = |draft: Value| {
        let said = ["error", "message", "reason", "errors"]
            .iter()
            .find_map(|name| draft.get(name).filter(|said| !said.is_null()))?;
        let said = said.as_str().map_or_else(|| said.to_string(), str::to_owned);
        Some((draft["id"].as_u64()?, format!("GitLab did not publish it: {said}")))
    };
    drafts.into_iter().filter_map(read).collect()
}

impl Errand for Batch {
    fn request(&self, place: &Place) -> Request {
        match &self.step {
            Step::Look | Step::LookAgain => place.get(""),
            Step::Compare(reading) | Step::CompareAgain(reading) | Step::Check(reading, _) => {
                reading.request(place)
            }
            Step::Upload { whole } => {
                let comment = &self.submission.comments[self.drafts.len()];
                let mut body = json!({ "note": inert(&comment.text) });
                let refs = self.at.as_ref().map(|(refs, _)| refs);
                if let Some(at) = refs.and_then(|refs| position(&comment.target, refs, *whole)) {
                    body["position"] = at;
                }
                if let Some(discussion) = answered(&comment.target) {
                    body["in_reply_to_discussion_id"] = discussion.into();
                }
                place.post("/draft_notes", body)
            }
            Step::Publish => {
                // Servers before 19.7 take no `ids` and publish all there is, hence the
                // comparison right before.
                let begun = self.submission.begun.iter().filter_map(|seen| seen.id.parse().ok());
                let ids: Vec<u64> = begun.chain(self.drafts.iter().copied()).collect();
                place.post("/draft_notes/bulk_publish", json!({ "ids": ids }))
            }
            Step::Me => ask_me(place),
            Step::Addresses { page, .. } => ask_notes(place, *page),
        }
    }

    fn on_answer(mut self: Box<Self>, place: &Place, answer: Answer) -> Result<Next, String> {
        let this = &mut *self;
        match std::mem::replace(&mut this.step, Step::Look) {
            Step::Look => match stands(&this.submission.head, &read(place, answer)?.body)? {
                Ok(at) => {
                    this.at = Some(at);
                    self.to(Step::Compare(Reading::default()))
                }
                Err(why) => Ok(Next::done(past(why))),
            },
            Step::Compare(_) if has_no_drafts(&answer) => Ok(Next::ask(self.singly())),
            Step::Compare(reading) => match reading.on_answer(place, answer)? {
                Page::More(reading) => self.to(Step::Compare(reading)),
                Page::All(drafts) => self.compare(place, &drafts),
            },
            Step::Upload { whole } => self.uploaded(place, whole, answer),
            Step::LookAgain => {
                let stood = read(place, answer)
                    .and_then(|reply| stands(&this.submission.head, &reply.body));
                match stood {
                    Ok(Ok(_)) => self.to(Step::CompareAgain(Reading::default())),
                    Ok(Err(why)) => self.stop(Ok(past(why))),
                    Err(error) => self.stop(Err(error)),
                }
            }
            Step::CompareAgain(reading) => match reading.on_answer(place, answer) {
                Ok(Page::More(reading)) => self.to(Step::CompareAgain(reading)),
                Ok(Page::All(drafts)) => self.compare_again(&drafts),
                Err(error) => self.stop(Err(error)),
            },
            Step::Publish => self.published(place, answer),
            Step::Check(reading, why) => match reading.on_answer(place, answer) {
                Ok(Page::More(reading)) => self.to(Step::Check(reading, why)),
                Ok(Page::All(drafts)) => self.check(place, &drafts, &why),
                Err(error) => Ok(Next::done(self.all_unsure(error))),
            },
            Step::Me => {
                let me = read(place, answer).and_then(|reply| parse_me(&reply.body));
                let posted = |at: &usize| matches!(self.sent[*at], CommentOutcome::Posted(_));
                let left: Vec<usize> = (0..self.sent.len()).filter(posted).collect();
                match me {
                    Ok(me) if !left.is_empty() => self.to(Step::Addresses { me, page: 1, left }),
                    _ => Ok(self.finish()),
                }
            }
            Step::Addresses { me, page, left } => Ok(match read(place, answer) {
                Ok(reply) => self.addresses(&reply, (me, page, left)),
                Err(_) => self.finish(),
            }),
        }
    }

    fn uploads(&self) -> bool {
        true
    }
}

/// The comments one after another, each published as it arrives, for a server without
/// drafts in its API.
struct Singly {
    submission: ReviewSubmission,
    began: u64,
    sent: Vec<CommentOutcome>,
    /// `None`: the merge request is looked at before the next one.
    posting: Option<Posting>,
}

impl Singly {
    fn done(self, last: CommentOutcome) -> Next {
        let Self { submission, mut sent, began, .. } = self;
        let arrived = matches!(last, CommentOutcome::Posted(_));
        sent.push(last);
        let late = now_ms() > began.saturating_add(POST_WITHIN_MS);
        if arrived && !late && sent.len() < submission.comments.len() {
            return Next::ask(Self { submission, began, sent, posting: None });
        }
        sent.resize(submission.comments.len(), CommentOutcome::Held);
        let begun = count(&submission.begun);
        approve_if_all_sent(submission, sent, begun)
    }
}

impl Errand for Singly {
    fn request(&self, place: &Place) -> Request {
        match &self.posting {
            None => place.get(""),
            Some(posting) => posting.request(place),
        }
    }

    fn on_answer(mut self: Box<Self>, place: &Place, answer: Answer) -> Result<Next, String> {
        let outcome = match self.posting.take() {
            None => {
                let stood = read(place, answer)
                    .and_then(|reply| stands(&self.submission.head, &reply.body));
                match stood {
                    Ok(Ok((refs, web_url))) => {
                        let next = self.submission.comments[self.sent.len()].clone();
                        let posting = Posting::new(next.text, next.target, Some(refs), web_url);
                        return Ok(Next::ask(Self { posting: Some(posting), ..*self }));
                    }
                    Ok(Err(why)) if self.sent.is_empty() => return Ok(Next::done(past(why))),
                    Err(error) if self.sent.is_empty() => return Err(error),
                    Ok(Err(Past::Behind)) => CommentOutcome::Behind,
                    Ok(Err(Past::Over(state))) => CommentOutcome::Over(state),
                    Err(error) => CommentOutcome::Refused(error),
                }
            }
            Some(posting) => match posting.read(place, answer) {
                Posted::Outcome(outcome) => outcome,
                Posted::Refused(said) => CommentOutcome::Refused(said),
                Posted::Again(posting) => {
                    return Ok(Next::ask(Self { posting: Some(posting), ..*self }));
                }
            },
        };
        Ok(self.done(outcome))
    }

    fn uploads(&self) -> bool {
        true
    }
}
