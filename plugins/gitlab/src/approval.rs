//! The user's approval of a merge request: how it stands, giving it and taking it back.
//!
//! Whether the user may approve is what GitLab says, not a guess from the author or the
//! role. An answer that did not come is made up for by reading how the approval stands,
//! never by asking for it again.

use qcc_plugin_sdk::http::Request;
use qcc_plugin_sdk::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::client;
use crate::errand::{Answer, Errand, Next, Place, is_lost, read};

#[derive(Deserialize)]
struct Mr {
    sha: Option<String>,
    #[serde(default)]
    state: String,
    #[serde(default)]
    merge_when_pipeline_succeeds: bool,
}

impl Mr {
    fn parse(body: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(body).map_err(|error| {
            format!("GitLab answered with something else than a merge request: {error}")
        })
    }

    /// GitLab lets people approve of closed merge requests, which is of no use to anyone.
    fn over(&self) -> Option<String> {
        let over = matches!(self.state.as_str(), "merged" | "closed");
        over.then(|| format!("The merge request is {}", self.state))
    }

    fn state(&self) -> ReviewState {
        match self.state.as_str() {
            "merged" => ReviewState::Merged,
            "closed" => ReviewState::Closed,
            _ => ReviewState::Open,
        }
    }
}

#[derive(Deserialize)]
struct Approvals {
    user_has_approved: bool,
    user_can_approve: Option<bool>,
    #[serde(default)]
    approved_by: Vec<serde_json::Value>,
    /// Free GitLab has no such number.
    approvals_required: Option<u32>,
}

impl Approvals {
    fn read(place: &Place, answer: Answer) -> Result<Self, String> {
        serde_json::from_slice(&read(place, answer)?.body)
            .map_err(|error| format!("GitLab did not say who approves: {error}"))
    }
}

/// How the approval stands.
pub enum Look {
    Mr,
    Approvals(Box<ReviewApproval>),
    /// What the token may do: GitLab says that the user can approve even if it only reads.
    Token(Box<ReviewApproval>),
}

impl Errand for Look {
    fn request(&self, place: &Place) -> Request {
        match self {
            Self::Mr => place.get(""),
            Self::Approvals(_) => place.get("/approvals"),
            Self::Token(_) => {
                let url = format!("{}/api/v4/personal_access_tokens/self", place.instance.url);
                place.request("GET", url, None)
            }
        }
    }

    fn on_answer(self: Box<Self>, place: &Place, answer: Answer) -> Result<Next, String> {
        match *self {
            Self::Mr => {
                let mr = Mr::parse(&read(place, answer)?.body)?;
                Ok(Next::ask(Self::Approvals(Box::new(ReviewApproval {
                    state: mr.state(),
                    blocked: mr.over(),
                    auto_merge: mr.merge_when_pipeline_succeeds,
                    head: mr.sha.ok_or("GitLab did not say what the latest commit is")?,
                    by_me: false,
                    given: 0,
                    required: None,
                }))))
            }
            Self::Approvals(mut approval) => {
                let approvals = Approvals::read(place, answer)?;
                approval.by_me = approvals.user_has_approved;
                approval.given = u32::try_from(approvals.approved_by.len()).unwrap_or(u32::MAX);
                approval.required = approvals.approvals_required.filter(|required| *required > 0);
                // It says no as well to those who already did.
                let refused =
                    !approvals.user_has_approved && approvals.user_can_approve == Some(false);
                if approval.blocked.is_none() && refused {
                    approval.blocked = Some(
                        "GitLab does not let you approve this merge request: it may be your \
                         own, or your role in the project is too low"
                            .into(),
                    );
                }
                if approval.blocked.is_some() {
                    return Ok(Next::done(Outcome::ReviewApproval(*approval)));
                }
                Ok(Next::ask(Self::Token(approval)))
            }
            Self::Token(mut approval) => {
                #[derive(Deserialize)]
                struct Token {
                    scopes: Vec<String>,
                }
                // Not every kind of token can tell. Then the approval itself will.
                let token = read(place, answer)
                    .ok()
                    .and_then(|reply| serde_json::from_slice::<Token>(&reply.body).ok());
                if token.is_some_and(|token| !token.scopes.iter().any(|scope| scope == "api")) {
                    approval.blocked = Some(format!(
                        "The token for {} only reads: approving needs the api scope",
                        place.instance.host
                    ));
                }
                Ok(Next::done(Outcome::ReviewApproval(*approval)))
            }
        }
    }
}

type Told = Box<dyn FnOnce(ApprovalOutcome) -> Outcome>;

/// Gives the approval of one commit, or takes the approval back. It never ends in an error.
pub struct Decide {
    /// `None`: taken back.
    head: Option<String>,
    step: Step,
    told: Told,
}

enum Step {
    Look,
    Ask,
    /// It was not taken as asked: how does it stand? With what is known of the reason.
    Check(String),
}

impl Decide {
    pub fn approve(head: String, told: impl FnOnce(ApprovalOutcome) -> Outcome + 'static) -> Self {
        Self { head: Some(head), step: Step::Look, told: Box::new(told) }
    }

    pub fn take_back() -> Self {
        Self { head: None, step: Step::Ask, told: Box::new(Outcome::ReviewApproved) }
    }

    fn end(self, outcome: ApprovalOutcome) -> Result<Next, String> {
        Ok(Next::done((self.told)(outcome)))
    }

    fn on_look(self, head: &str, mr: Result<Mr, String>) -> Result<Next, String> {
        match mr {
            Err(message) => self.end(ApprovalOutcome::Refused(message)),
            Ok(mr) => match mr.over() {
                Some(message) => self.end(ApprovalOutcome::Refused(message)),
                None if mr.sha.is_some_and(|sha| sha != head) => self.end(ApprovalOutcome::Behind),
                None => Ok(Next::ask(Self { step: Step::Ask, ..self })),
            },
        }
    }
}

impl Errand for Decide {
    fn request(&self, place: &Place) -> Request {
        match (&self.step, &self.head) {
            (Step::Look, _) => place.get(""),
            (Step::Check(_), _) => place.get("/approvals"),
            (Step::Ask, Some(head)) => place.post("/approve", json!({ "sha": head })),
            (Step::Ask, None) => place.post("/unapprove", json!({})),
        }
    }

    fn on_answer(mut self: Box<Self>, place: &Place, answer: Answer) -> Result<Next, String> {
        match std::mem::replace(&mut self.step, Step::Look) {
            Step::Look => {
                let mr = read(place, answer).and_then(|reply| Mr::parse(&reply.body));
                let head = self.head.clone().unwrap_or_default();
                self.on_look(&head, mr)
            }
            Step::Ask => {
                let lost = is_lost(&answer);
                let said = match answer {
                    Ok(reply) if (200..300).contains(&reply.status) => {
                        return self.end(ApprovalOutcome::Done);
                    }
                    Ok(reply) if reply.status == 409 && self.head.is_some() => {
                        return self.end(ApprovalOutcome::Behind);
                    }
                    Ok(reply) if lost => client::error_message(reply.status, &reply.body),
                    Ok(reply) => client::approval_error_message(reply.status, &reply.body),
                    Err(error) => place.no_answer(&error),
                };
                Ok(Next::ask(Self { step: Step::Check(said), ..*self }))
            }
            Step::Check(said) => {
                let wanted = self.head.is_some();
                self.end(match Approvals::read(place, answer) {
                    Ok(now) if now.user_has_approved == wanted => ApprovalOutcome::Done,
                    Ok(_) => ApprovalOutcome::Refused(said),
                    Err(_) => ApprovalOutcome::Unsure(said),
                })
            }
        }
    }
}
