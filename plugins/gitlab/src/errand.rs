//! What the user does to a merge request from the app's review of it: an errand is one
//! request to GitLab after another, each decided by the answer to the one before.
//!
//! An errand that fails says for certain that nothing of it was done. Where that is not
//! known, the outcome says so.

use std::collections::HashMap;

use qcc_forge::{Instance, Tracker};
use qcc_plugin_sdk::http::{self, Request};
use qcc_plugin_sdk::prelude::*;
use serde_json::Value;

use crate::client;
use crate::inbox;
use crate::merge_requests::MergeRequests;
use crate::review::api;

const REQUEST_TIMEOUT_MS: u64 = 25_000;
/// The list of reviews counts its own from 1.
const FIRST_TOKEN: u64 = 1 << 32;

/// The merge request on its server.
pub struct Place {
    pub instance: Instance,
    /// Never shown or logged.
    secret: String,
    pub project: String,
    pub iid: u64,
}

impl Place {
    fn of(instances: &[Instance], id: &str) -> Result<Self, String> {
        let (instance, project, iid) = inbox::by_id(instances, id)
            .ok_or("its GitLab is no longer among the instances in the settings")?;
        let secret = inbox::token_of(instance).map_err(|problem| problem.message)?;
        let (instance, project) = (instance.clone(), project.to_owned());
        Ok(Self { instance, secret, project, iid })
    }

    /// The merge request in the API, or what is under it.
    pub fn url(&self, under: &str) -> String {
        format!("{}{under}", api::detail_url(&self.instance.url, &self.project, self.iid))
    }

    pub fn request(&self, method: &str, url: String, body: Option<Value>) -> Request {
        let mut headers = client::auth(&self.secret);
        headers.push(("Accept".into(), "application/json".into()));
        if body.is_some() {
            headers.push(("Content-Type".into(), "application/json".into()));
        }
        Request {
            method: method.into(),
            url,
            headers,
            body: body.map(|body| body.to_string().into_bytes()),
            timeout_ms: Some(REQUEST_TIMEOUT_MS),
        }
    }

    pub fn get(&self, under: &str) -> Request {
        self.request("GET", self.url(under), None)
    }

    pub fn post(&self, under: &str, body: Value) -> Request {
        self.request("POST", self.url(under), Some(body))
    }

    pub fn graphql(&self, query: Value) -> Request {
        let mut request = self.request("POST", inbox::graphql_url(&self.instance.url), Some(query));
        // The way GraphQL documents, unlike REST.
        request.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("PRIVATE-TOKEN"));
        request.headers.push(("Authorization".into(), format!("Bearer {}", self.secret)));
        request
    }

    /// Tells one token of one server from another. As secret as the token.
    pub fn token_key(&self) -> String {
        format!("{} {}", self.instance.url, self.secret)
    }

    pub fn no_answer(&self, error: &str) -> String {
        format!("{} did not answer: {error}", self.instance.host)
    }

    fn is(&self, other: &Self) -> bool {
        (&self.instance.url, &self.project, self.iid)
            == (&other.instance.url, &other.project, other.iid)
    }
}

pub type Answer = Result<HttpReply, String>;

/// The answer to a request that only reads.
pub fn read(place: &Place, answer: Answer) -> Result<HttpReply, String> {
    let reply = answer.map_err(|error| place.no_answer(&error))?;
    if (200..300).contains(&reply.status) {
        Ok(reply)
    } else {
        Err(client::error_message(reply.status, &reply.body))
    }
}

/// The server may have done what it was asked although it says nothing or that it failed.
pub fn is_lost(answer: &Answer) -> bool {
    answer.as_ref().map_or(true, |reply| reply.status == 408 || reply.status >= 500)
}

pub trait Errand {
    fn request(&self, place: &Place) -> Request;

    fn on_answer(self: Box<Self>, place: &Place, answer: Answer) -> Result<Next, String>;

    /// It has drafts of its own on the server, which nobody else is to take away.
    fn uploads(&self) -> bool {
        false
    }
}

/// What an answer leads to.
pub enum Next {
    Ask(Box<dyn Errand>),
    Done(Box<Outcome>),
}

impl Next {
    pub fn ask(errand: impl Errand + 'static) -> Self {
        Self::Ask(Box::new(errand))
    }

    pub fn done(outcome: Outcome) -> Self {
        Self::Done(Box::new(outcome))
    }
}

#[derive(Default)]
pub struct Errands {
    started: u64,
    calls: HashMap<u64, Call>,
}

struct Call {
    token: u64,
    place: Place,
    errand: Box<dyn Errand>,
}

impl Errands {
    /// `first` is told whether comments are being uploaded to the same merge request.
    pub fn begin<T>(
        &mut self,
        instances: &[Instance],
        id: &str,
        first: impl FnOnce(&Place, bool) -> Result<Next, String>,
    ) -> Result<Reply<T>, String> {
        let place = Place::of(instances, id)?;
        let busy = self.calls.values().any(|call| call.errand.uploads() && call.place.is(&place));
        let token = FIRST_TOKEN + self.started;
        self.started += 1;
        match first(&place, busy)? {
            Next::Ask(errand) => self.ask(token, place, errand)?,
            Next::Done(_) => return Err("there is nothing to ask GitLab".into()),
        }
        Ok(Reply::Later(token))
    }

    fn ask(&mut self, token: u64, place: Place, errand: Box<dyn Errand>) -> Result<(), String> {
        let id = http::send(&errand.request(&place))?;
        self.calls.insert(id, Call { token, place, errand });
        Ok(())
    }

    /// Gives an answer that is not its own back.
    pub fn on_http_response(
        &mut self,
        panel: &mut Tracker<MergeRequests>,
        response: HttpResponse,
    ) -> Option<HttpResponse> {
        let Some(Call { token, place, errand }) = self.calls.remove(&response.request) else {
            return Some(response);
        };
        if response.answer.as_ref().is_ok_and(|reply| (200..300).contains(&reply.status)) {
            panel.refusals.forget(&place.instance.url, &place.secret);
        }
        let mut next = errand.on_answer(&place, response.answer);
        // A request that cannot be sent is one without an answer: the errand has to say
        // what that means for it.
        let answer = loop {
            match next {
                Ok(Next::Ask(errand)) => match http::send(&errand.request(&place)) {
                    Ok(id) => {
                        self.calls.insert(id, Call { token, place, errand });
                        return None;
                    }
                    Err(error) => next = errand.on_answer(&place, Err(error)),
                },
                Ok(Next::Done(outcome)) => break Ok(*outcome),
                Err(error) => break Err(error),
            }
        };
        if let Err(error) = completions::complete(token, answer.as_ref().map_err(String::as_str)) {
            log::warn(format!("cannot say what became of a comment or an approval: {error}"));
        }
        None
    }
}
