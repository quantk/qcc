//! The discussions of a merge request, for the app's review of it: what people wrote,
//! resolved or not, and resolving one or opening it again.
//!
//! REST has the discussions and GraphQL what the user may do with them: GitLab lets the
//! author of a merge request and people with a role in the project resolve, and says so
//! nowhere else.

use std::cell::RefCell;
use std::collections::HashMap;

use qcc_forge::tracker;
use qcc_plugin_sdk::http::Request;
use qcc_plugin_sdk::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::client;
use crate::comments::{ask_me, parse_me, web_url};
use crate::errand::{Answer, Errand, Next, Place, is_lost, read};
use crate::inbox::time;
use crate::review::api::{MAX_PAGES, can_write, discussions_url, token_url};

/// Of the token, for as long as the plugin runs: neither changes.
#[derive(Debug, Clone, Default)]
struct Holder {
    name: String,
    /// It may write; `None` for a token that cannot tell.
    writes: Option<bool>,
}

thread_local! {
    static HOLDERS: RefCell<HashMap<String, Holder>> = RefCell::default();
}

fn holder(place: &Place) -> Option<Holder> {
    HOLDERS.with_borrow(|known| known.get(&place.token_key()).cloned())
}

fn know(place: &Place, holder: Holder) {
    HOLDERS.with_borrow_mut(|known| known.insert(place.token_key(), holder));
}

#[derive(Deserialize)]
struct RawUser {
    #[serde(default)]
    username: String,
}

#[derive(Deserialize, Clone, Copy, Default)]
struct RawLine {
    old_line: Option<u32>,
    new_line: Option<u32>,
}

impl RawLine {
    fn line(self) -> Option<DiffLine> {
        (self.old_line.is_some() || self.new_line.is_some())
            .then_some(DiffLine { old: self.old_line, new: self.new_line })
    }
}

#[derive(Deserialize)]
struct RawRange {
    start: Option<RawLine>,
    end: Option<RawLine>,
}

#[derive(Deserialize)]
struct RawPosition {
    old_path: Option<String>,
    new_path: Option<String>,
    #[serde(flatten)]
    line: RawLine,
    line_range: Option<RawRange>,
    head_sha: Option<String>,
}

#[derive(Deserialize)]
struct RawNote {
    id: u64,
    #[serde(default)]
    body: String,
    author: Option<RawUser>,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    system: bool,
    #[serde(default)]
    resolvable: bool,
    #[serde(default)]
    resolved: bool,
    resolved_by: Option<RawUser>,
    resolved_at: Option<String>,
    position: Option<RawPosition>,
}

#[derive(Deserialize)]
struct RawDiscussion {
    id: String,
    #[serde(default)]
    notes: Vec<RawNote>,
}

impl RawPosition {
    fn place(self) -> Option<DiscussionPlace> {
        let path = self.new_path.clone().or(self.old_path.clone())?;
        let end = |of: fn(&RawRange) -> Option<RawLine>| {
            self.line_range.as_ref().and_then(of).and_then(RawLine::line)
        };
        let last = self.line.line().or(end(|range| range.end));
        let first = end(|range| range.start).or(last);
        Some(DiscussionPlace {
            old_path: self.old_path.filter(|old| *old != path),
            path,
            lines: first.zip(last),
            head: self.head_sha,
        })
    }
}

/// What the user may do with the discussions of a merge request.
#[derive(Debug, Clone, Copy)]
struct May {
    resolve: bool,
    reply: bool,
}

impl RawDiscussion {
    /// `None` for one made only of what GitLab writes by itself.
    fn read(self, web_url: &str, me: &str, may: May) -> Option<ReviewDiscussion> {
        let mut notes = self.notes;
        notes.retain(|note| !note.system);
        let resolvable = || notes.iter().filter(|note| note.resolvable);
        let resolution = resolvable().next().is_some().then(|| {
            let resolved = resolvable().all(|note| note.resolved);
            let last = resolvable().rev().find(|note| note.resolved_at.is_some());
            let last = last.filter(|_| resolved);
            DiscussionResolution {
                resolved,
                by: last.and_then(|note| Some(note.resolved_by.as_ref()?.username.clone())),
                at: last.and_then(|note| time(note.resolved_at.as_deref()?)),
            }
        });
        let place = notes.iter_mut().find_map(|note| note.position.take());
        let note = |note: RawNote| {
            let author = note.author.map(|user| user.username).unwrap_or_default();
            DiscussionNote {
                id: note.id.to_string(),
                mine: author == me,
                author,
                text: note.body,
                at: time(&note.created_at).unwrap_or_default(),
                url: format!("{web_url}#note_{}", note.id),
            }
        };
        let notes: Vec<DiscussionNote> = notes.into_iter().map(note).collect();
        (!notes.is_empty()).then_some(ReviewDiscussion {
            id: self.id,
            notes,
            place: place.and_then(RawPosition::place),
            may_resolve: may.resolve && resolution.is_some(),
            may_reply: may.reply,
            resolution,
        })
    }
}

fn unexpected(error: impl std::fmt::Display) -> String {
    format!("GitLab answered with something else than discussions: {error}")
}

/// What REST does not say: who asks, what they may do and what the latest commit is.
fn rights_query(place: &Place) -> Value {
    // A GraphQL string takes the escapes of a JSON one.
    let (project, iid) = (Value::from(place.project.as_str()), place.iid);
    json!({ "query": format!(
        "query {{ currentUser {{ username }} project(fullPath: {project}) {{ \
         mergeRequest(iid: \"{iid}\") {{ diffHeadSha userPermissions {{ createNote }} \
         discussions(first: 100) {{ nodes {{ resolvable userPermissions {{ resolveNote }} }} }} \
         }} }} }}"
    ) })
}

#[derive(Debug, Clone, Default)]
struct Rights {
    me: Option<String>,
    head: Option<String>,
    resolve: Option<bool>,
    reply: Option<bool>,
}

fn rights(answer: Answer) -> Rights {
    let body = answer.ok().filter(|reply| reply.status == 200).map(|reply| reply.body);
    let body: Value = serde_json::from_slice(&body.unwrap_or_default()).unwrap_or_default();
    let of = |path: &str| body.pointer(&format!("/data/project/mergeRequest{path}"));
    let text = |value: Option<&Value>| value?.as_str().map(str::to_owned);
    // The same for all that can be resolved: it is the role or the authorship that counts.
    let discussions = of("/discussions/nodes").and_then(Value::as_array);
    let resolvable = discussions.into_iter().flatten().find(|one| one["resolvable"] == true);
    Rights {
        me: text(body.pointer("/data/currentUser/username")),
        head: text(of("/diffHeadSha")),
        resolve: resolvable.and_then(|one| one["userPermissions"]["resolveNote"].as_bool()),
        reply: of("/userPermissions/createNote").and_then(Value::as_bool),
    }
}

/// Reads all the discussions.
#[derive(Default)]
pub struct Reading {
    rights: Rights,
    writes: Option<bool>,
    page: u32,
    found: Vec<RawDiscussion>,
    step: ReadingStep,
}

#[derive(Default, Clone, Copy)]
enum ReadingStep {
    #[default]
    Rights,
    /// A server that keeps GraphQL off.
    Me,
    Token,
    Page,
}

impl Reading {
    fn to(self, step: ReadingStep) -> Next {
        Next::ask(Self { step, ..self })
    }

    fn known(mut self, place: &Place) -> Next {
        match holder(place) {
            Some(holder) => {
                self.writes = holder.writes;
                self.rights.me = Some(holder.name);
                self.to(ReadingStep::Page)
            }
            None if self.rights.me.is_none() => self.to(ReadingStep::Me),
            None => self.to(ReadingStep::Token),
        }
    }

    fn done(self, place: &Place, cut: bool) -> Next {
        let Rights { me, head, resolve, reply } = self.rights;
        let writes = self.writes != Some(false);
        let comments_blocked = if !writes {
            let host = &place.instance.host;
            Some(format!("The token for {host} only reads: commenting needs the api scope"))
        } else if reply == Some(false) {
            Some(
                "GitLab does not let you comment on this merge request: its discussion may be \
                 locked, or your role in the project too low"
                    .into(),
            )
        } else {
            None
        };
        let may = May {
            resolve: writes && resolve != Some(false),
            reply: writes && reply != Some(false),
        };
        let (me, web_url) = (me.unwrap_or_default(), web_url(place));
        let read = |discussion: RawDiscussion| discussion.read(&web_url, &me, may);
        let discussions = self.found.into_iter().filter_map(read).collect();
        let read = ReviewDiscussions { head, discussions, cut, comments_blocked };
        Next::done(Outcome::ReviewDiscussions(read))
    }
}

impl Errand for Reading {
    fn request(&self, place: &Place) -> Request {
        match self.step {
            ReadingStep::Rights => place.graphql(rights_query(place)),
            ReadingStep::Me => ask_me(place),
            ReadingStep::Token => place.request("GET", token_url(&place.instance.url), None),
            ReadingStep::Page => {
                let base = &place.instance.url;
                let url = discussions_url(base, &place.project, place.iid, self.page + 1);
                place.request("GET", url, None)
            }
        }
    }

    fn on_answer(mut self: Box<Self>, place: &Place, answer: Answer) -> Result<Next, String> {
        match self.step {
            ReadingStep::Rights => {
                self.rights = rights(answer);
                Ok(self.known(place))
            }
            ReadingStep::Me => {
                self.rights.me = Some(parse_me(&read(place, answer)?.body)?);
                Ok(self.to(ReadingStep::Token))
            }
            ReadingStep::Token => {
                // One that did not come may come the next time.
                let reply = read(place, answer).ok();
                self.writes = reply.as_ref().and_then(|reply| can_write(&reply.body));
                if reply.is_some() {
                    let name = self.rights.me.clone().unwrap_or_default();
                    know(place, Holder { name, writes: self.writes });
                }
                Ok(self.to(ReadingStep::Page))
            }
            ReadingStep::Page => {
                let reply = read(place, answer)?;
                let page: Vec<RawDiscussion> =
                    serde_json::from_slice(&reply.body).map_err(unexpected)?;
                self.found.extend(page);
                self.page += 1;
                let next = tracker::header(&reply.headers, "x-next-page");
                let more = next.is_some_and(|next| !next.trim().is_empty());
                if more && self.page < MAX_PAGES {
                    return Ok(self.to(ReadingStep::Page));
                }
                Ok(self.done(place, more))
            }
        }
    }
}

/// Resolves a discussion or opens it again.
pub struct Resolve {
    discussion: String,
    resolved: bool,
    step: ResolveStep,
}

enum ResolveStep {
    Ask,
    /// The answer was lost: how does it stand? With what is known of the reason.
    Look(String),
    Me(RawDiscussion),
}

impl Resolve {
    pub fn new(asked: ResolveDiscussion) -> Self {
        let ResolveDiscussion { discussion, resolved, .. } = asked;
        Self { discussion, resolved, step: ResolveStep::Ask }
    }

    fn under(&self) -> String {
        format!("/discussions/{}", client::encode(&self.discussion))
    }

    fn told(self, place: &Place, body: &[u8]) -> Result<Next, String> {
        let discussion: RawDiscussion = serde_json::from_slice(body).map_err(unexpected)?;
        match holder(place) {
            Some(holder) => as_it_is(discussion, place, &holder.name),
            None => Ok(Next::ask(Self { step: ResolveStep::Me(discussion), ..self })),
        }
    }
}

fn as_it_is(discussion: RawDiscussion, place: &Place, me: &str) -> Result<Next, String> {
    let may = May { resolve: true, reply: true };
    let discussion = discussion.read(&web_url(place), me, may);
    let discussion = discussion.ok_or("GitLab has nothing left of the discussion")?;
    Ok(Next::done(Outcome::ReviewDiscussion(discussion)))
}

impl Errand for Resolve {
    fn request(&self, place: &Place) -> Request {
        match &self.step {
            ResolveStep::Ask => {
                let url = place.url(&self.under());
                place.request("PUT", url, Some(json!({ "resolved": self.resolved })))
            }
            ResolveStep::Look(_) => place.get(&self.under()),
            ResolveStep::Me(_) => ask_me(place),
        }
    }

    fn on_answer(mut self: Box<Self>, place: &Place, answer: Answer) -> Result<Next, String> {
        match std::mem::replace(&mut self.step, ResolveStep::Ask) {
            ResolveStep::Ask => {
                let lost = is_lost(&answer);
                match answer {
                    Ok(reply) if (200..300).contains(&reply.status) => {
                        self.told(place, &reply.body)
                    }
                    Ok(reply) if !lost => {
                        Err(client::resolve_error_message(reply.status, &reply.body))
                    }
                    Ok(reply) => {
                        let said = client::error_message(reply.status, &reply.body);
                        Ok(Next::ask(Self { step: ResolveStep::Look(said), ..*self }))
                    }
                    Err(error) => {
                        let said = place.no_answer(&error);
                        Ok(Next::ask(Self { step: ResolveStep::Look(said), ..*self }))
                    }
                }
            }
            ResolveStep::Look(said) => match read(place, answer) {
                Ok(reply) => self.told(place, &reply.body),
                Err(_) => Err(said),
            },
            ResolveStep::Me(discussion) => {
                let me = parse_me(&read(place, answer)?.body)?;
                as_it_is(discussion, place, &me)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISCUSSIONS: &str = r#"[
      {"id": "s", "notes": [{"id": 1, "body": "added 1 commit", "system": true}]},
      {"id": "a", "individual_note": false, "notes": [
        {"id": 2, "body": "Why?", "author": {"username": "priya"}, "resolvable": true,
         "resolved": true, "resolved_by": {"username": "mara"},
         "resolved_at": "2026-12-29T09:18:09.129Z", "created_at": "2026-12-29T09:18:08.066Z",
         "position": {"position_type": "text", "old_path": "a.py", "new_path": "b.py",
           "old_line": null, "new_line": 9, "head_sha": "h",
           "line_range": {"start": {"old_line": 7, "new_line": null}, "end": {"new_line": 9}}}},
        {"id": 3, "body": "So.", "author": {"username": "me"}, "resolvable": true,
         "resolved": true, "created_at": "2026-12-29T09:18:08.166Z"}]},
      {"id": "b", "notes": [{"id": 4, "body": "Hi", "author": {"username": "ivan"},
         "position": {"position_type": "file", "old_path": "c.py", "new_path": "c.py"}}]}
    ]"#;

    fn read_all(may: May) -> Vec<ReviewDiscussion> {
        let raw: Vec<RawDiscussion> = serde_json::from_str(DISCUSSIONS).unwrap();
        raw.into_iter()
            .filter_map(|one| one.read("https://git/x/-/merge_requests/1", "me", may))
            .collect()
    }

    #[test]
    fn discussions_are_read_with_their_place_and_how_they_stand() {
        let found = read_all(May { resolve: true, reply: true });
        assert_eq!(found.len(), 2, "what GitLab writes by itself is left out");
        let place = found[0].place.as_ref().unwrap();
        assert_eq!((place.path.as_str(), place.old_path.as_deref()), ("b.py", Some("a.py")));
        let (first, last) = place.lines.unwrap();
        assert_eq!((first.old, first.new, last.old, last.new), (Some(7), None, None, Some(9)));
        let resolution = found[0].resolution.as_ref().unwrap();
        assert!(resolution.resolved && resolution.by.as_deref() == Some("mara"));
        assert_eq!(resolution.at, time("2026-12-29T09:18:09.129Z"));
        assert_eq!(found[0].notes.iter().map(|note| note.mine).collect::<Vec<_>>(), [false, true]);
        assert_eq!(found[0].notes[0].url, "https://git/x/-/merge_requests/1#note_2");
        assert!(found[1].resolution.is_none() && !found[1].may_resolve);
        assert!(found[1].place.as_ref().unwrap().lines.is_none());
    }

    #[test]
    fn what_the_user_may_do_is_what_gitlab_says() {
        let answer = |body: &str| {
            Ok(HttpReply { status: 200, headers: Vec::new(), body: body.as_bytes().to_vec() })
        };
        let said = rights(answer(
            r#"{"data": {"currentUser": {"username": "me"}, "project": {"mergeRequest": {
              "diffHeadSha": "h", "userPermissions": {"createNote": true}, "discussions": {"nodes": [
                {"resolvable": false, "userPermissions": {"resolveNote": false}},
                {"resolvable": true, "userPermissions": {"resolveNote": true}}]}}}}}"#,
        ));
        assert_eq!((said.resolve, said.reply), (Some(true), Some(true)));
        assert_eq!((said.me.as_deref(), said.head.as_deref()), (Some("me"), Some("h")));
        let silent = rights(Err("no".into()));
        assert!(silent.me.is_none() && silent.resolve.is_none());
    }
}
