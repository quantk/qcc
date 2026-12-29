//! Comments the user sends to the author from the app's review of a merge request, and
//! the search for one whose fate nobody knows.
//!
//! The merge request is read first: a comment is about the commit the user looked at.
//! Until the comment itself went out, any trouble is an error, which says for certain
//! that nothing was sent; from then on no answer means that it may have arrived.

use std::collections::HashMap;

use qcc_forge::{Instance, tracker};
use qcc_plugin_sdk::http::{self, Request};
use qcc_plugin_sdk::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::client;
use crate::inbox::{self, time};
use crate::merge_requests::api::user_url;
use crate::review::api::{self, Refs};

const REQUEST_TIMEOUT_MS: u64 = 25_000;
/// The list of reviews counts its own from 1.
const FIRST_TOKEN: u64 = 1 << 32;
/// How far the clocks of the server and of the user's computer may be apart.
const CLOCKS_APART_MS: u64 = 60 * 60 * 1000;
/// Pages of 100 notes looked through, the newest first.
const MAX_PAGES: u32 = 10;

#[derive(Default)]
pub struct Comments {
    started: u64,
    calls: HashMap<u64, Call>,
}

struct Call {
    token: u64,
    place: Place,
    step: Step,
}

/// The merge request on its server.
struct Place {
    instance: Instance,
    /// Never shown or logged.
    secret: String,
    project: String,
    iid: u64,
}

enum Step {
    /// How the merge request stands before the comment is sent.
    Look(NewReviewComment),
    Post(Box<Posting>),
    /// Who the token's user is.
    Me(LostReviewComment),
    Notes {
        lost: LostReviewComment,
        me: String,
        page: u32,
    },
}

struct Posting {
    comment: NewReviewComment,
    refs: Refs,
    web_url: String,
    /// All the lines are named, not the last one alone.
    whole: bool,
}

/// What an answer leads to.
enum Next {
    Ask(Step),
    Done(Box<Outcome>),
}

impl Place {
    fn of(instances: &[Instance], id: &str) -> Result<Self, String> {
        let (instance, project, iid) = inbox::by_id(instances, id)
            .ok_or("its GitLab is no longer among the instances in the settings")?;
        let secret = inbox::token_of(instance).map_err(|problem| problem.message)?;
        let (instance, project) = (instance.clone(), project.to_owned());
        Ok(Self { instance, secret, project, iid })
    }

    fn request(&self, step: &Step) -> Request {
        let (base, project, iid) = (&self.instance.url, &self.project, self.iid);
        let (url, body) = match step {
            Step::Look(_) => (api::detail_url(base, project, iid), None),
            Step::Post(posting) => {
                (api::post_discussion_url(base, project, iid), Some(posting.body()))
            }
            Step::Me(_) => (user_url(base), None),
            Step::Notes { page, .. } => (api::notes_url(base, project, iid, *page), None),
        };
        let mut headers = client::auth(&self.secret);
        headers.push(("Accept".into(), "application/json".into()));
        if body.is_some() {
            headers.push(("Content-Type".into(), "application/json".into()));
        }
        Request {
            method: if body.is_some() { "POST" } else { "GET" }.into(),
            url,
            headers,
            body: body.map(|body| body.to_string().into_bytes()),
            timeout_ms: Some(REQUEST_TIMEOUT_MS),
        }
    }
}

impl Posting {
    fn body(&self) -> Value {
        let mut body = json!({ "body": inert(&self.comment.text) });
        let position = |kind: &str, path: &String, old_path: &Option<String>| {
            json!({
                "position_type": kind,
                "base_sha": self.refs.base,
                "start_sha": self.refs.start,
                "head_sha": self.refs.head,
                "old_path": old_path.as_ref().unwrap_or(path),
                "new_path": path,
            })
        };
        match &self.comment.target {
            CommentTarget::Change => {}
            CommentTarget::File(file) => {
                body["position"] = position("file", &file.path, &file.old_path);
            }
            CommentTarget::Lines(lines) => {
                let mut position = position("text", &lines.path, &lines.old_path);
                number(&mut position, &lines.last);
                if self.whole {
                    let end = |line: &DiffLine| {
                        let kind = match (line.old, line.new) {
                            (Some(_), None) => Some("old"),
                            (None, Some(_)) => Some("new"),
                            _ => None,
                        };
                        let mut end = json!({ "type": kind });
                        number(&mut end, line);
                        end
                    };
                    position["line_range"] =
                        json!({ "start": end(&lines.first), "end": end(&lines.last) });
                }
                body["position"] = position;
            }
        }
        body
    }
}

fn number(place: &mut Value, line: &DiffLine) {
    if let Some(old) = line.old {
        place["old_line"] = old.into();
    }
    if let Some(new) = line.new {
        place["new_line"] = new.into();
    }
}

fn is_several(target: &CommentTarget) -> bool {
    let CommentTarget::Lines(lines) = target else { return false };
    (lines.first.old, lines.first.new) != (lines.last.old, lines.last.new)
}

/// GitLab takes a line that begins with `/close` for a command and runs it as the user.
/// With a backslash before it the line reads the same and is only text. Lines of a block
/// of code are left as they are where GitLab, too, is sure to see one: the block opens and
/// closes at the start of a line, by exactly three backticks.
pub fn inert(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut closes_at = None;
    for (at, line) in lines.iter().enumerate() {
        if closes_at.is_some_and(|end| at <= end) {
            out.push((*line).to_owned());
            continue;
        }
        let opens = line.strip_prefix("```").is_some_and(|rest| !rest.contains('`'));
        closes_at = opens
            .then(|| lines[at + 1..].iter().position(|line| *line == "```"))
            .flatten()
            .map(|after| at + 1 + after);
        let commands =
            line.strip_prefix('/').is_some_and(|rest| rest.starts_with(char::is_alphabetic));
        out.push(if commands { format!("\\{line}") } else { (*line).to_owned() });
    }
    out.join("\n")
}

/// GitLab trims what it keeps.
fn same_text(note: &str, sent: &str) -> bool {
    note.replace("\r\n", "\n").trim() == sent.trim()
}

fn no_answer(instance: &Instance, error: &str) -> String {
    format!("{} did not answer: {error}", instance.host)
}

/// The refs the comment is placed by, or why it is not sent.
fn stands(
    comment: &NewReviewComment,
    body: &[u8],
) -> Result<Result<(Refs, String), CommentOutcome>, String> {
    #[derive(Deserialize)]
    struct Latest {
        sha: Option<String>,
    }
    let request = api::parse_mr(body)?;
    match request.state.as_str() {
        "opened" => {}
        "merged" => return Ok(Err(CommentOutcome::Over(ReviewState::Merged))),
        "closed" => return Ok(Err(CommentOutcome::Over(ReviewState::Closed))),
        other => {
            return Err(format!("the merge request is {other} just now; try again in a moment"));
        }
    }
    let latest = serde_json::from_slice::<Latest>(body).ok().and_then(|latest| latest.sha);
    if latest.as_ref().is_some_and(|latest| *latest != comment.head) {
        return Ok(Err(CommentOutcome::Behind));
    }
    match request.refs {
        Some(refs) if refs.head == comment.head => Ok(Ok((refs, request.web_url))),
        _ => {
            Err("GitLab is still working out what the merge request changes; try again in a moment"
                .into())
        }
    }
}

/// What GitLab made of the comment.
fn posted(reply: &HttpReply, posting: Posting) -> Result<Next, String> {
    #[derive(Deserialize)]
    struct Note {
        id: u64,
    }
    #[derive(Deserialize)]
    struct Discussion {
        notes: Vec<Note>,
    }
    let done = |outcome| Ok(Next::Done(Box::new(Outcome::ReviewComment(outcome))));
    let status = reply.status;
    if (200..300).contains(&status) {
        let discussion = serde_json::from_slice::<Discussion>(&reply.body).ok();
        return done(match discussion.and_then(|discussion| discussion.notes.into_iter().next()) {
            Some(Note { id }) => CommentOutcome::Posted(PostedComment {
                id: id.to_string(),
                url: format!("{}#note_{id}", posting.web_url),
            }),
            None => CommentOutcome::Unsure(format!(
                "GitLab took the comment but did not say what it made of it ({status})"
            )),
        });
    }
    let said = client::write_error_message(status, &reply.body);
    if status == 408 || status >= 500 {
        return done(CommentOutcome::Unsure(said));
    }
    let body = String::from_utf8_lossy(&reply.body);
    let misplaced = matches!(status, 400 | 422)
        && !matches!(posting.comment.target, CommentTarget::Change)
        && ["line_code", "position", "line_range"].iter().any(|word| body.contains(word));
    if !misplaced {
        return Err(said);
    }
    // An older server may want more of a range than its ends; the last line will do.
    if posting.whole {
        return Ok(Next::Ask(Step::Post(Box::new(Posting { whole: false, ..posting }))));
    }
    done(CommentOutcome::Misplaced(said))
}

fn found_in(
    reply: &HttpReply,
    place: &Place,
    lost: LostReviewComment,
    me: String,
    page: u32,
) -> Result<Next, String> {
    let notes = api::parse_notes(&reply.body)?;
    let text = inert(&lost.text);
    let earliest = lost.since.saturating_sub(CLOCKS_APART_MS);
    let is_it = |note: &&api::PlainNote| {
        note.author == me
            && time(&note.created_at).is_none_or(|at| at >= earliest)
            && same_text(&note.body, &text)
            && !lost.known.contains(&note.id.to_string())
    };
    if let Some(note) = notes.iter().find(is_it) {
        let url = format!(
            "{}/{}/-/merge_requests/{}#note_{}",
            place.instance.url, place.project, place.iid, note.id
        );
        let found = PostedComment { id: note.id.to_string(), url };
        return Ok(Next::Done(Box::new(Outcome::ReviewCommentFound(Some(found)))));
    }
    let next =
        tracker::header(&reply.headers, "x-next-page").and_then(|next| next.trim().parse().ok());
    let older =
        notes.last().and_then(|note| time(&note.created_at)).is_some_and(|at| at < earliest);
    match next {
        Some(next) if !older && page < MAX_PAGES => {
            Ok(Next::Ask(Step::Notes { lost, me, page: next }))
        }
        Some(_) if !older => Err("the merge request has too many comments to look through".into()),
        _ => Ok(Next::Done(Box::new(Outcome::ReviewCommentFound(None)))),
    }
}

/// The next thing to do with an answer to `step`.
fn next(place: &Place, step: Step, answer: Result<HttpReply, String>) -> Result<Next, String> {
    let reply = match (answer, step) {
        (Err(error), Step::Post(_)) => {
            let message = no_answer(&place.instance, &error);
            return Ok(Next::Done(Box::new(Outcome::ReviewComment(CommentOutcome::Unsure(
                message,
            )))));
        }
        (Err(error), _) => return Err(no_answer(&place.instance, &error)),
        (Ok(reply), Step::Post(posting)) => return posted(&reply, *posting),
        (Ok(reply), _) if !(200..300).contains(&reply.status) => {
            return Err(client::error_message(reply.status, &reply.body));
        }
        (Ok(reply), step) => (reply, step),
    };
    match reply {
        (reply, Step::Look(comment)) => match stands(&comment, &reply.body)? {
            Err(outcome) => Ok(Next::Done(Box::new(Outcome::ReviewComment(outcome)))),
            Ok((refs, web_url)) => {
                let whole = is_several(&comment.target);
                Ok(Next::Ask(Step::Post(Box::new(Posting { comment, refs, web_url, whole }))))
            }
        },
        (reply, Step::Me(lost)) => {
            #[derive(Deserialize)]
            struct User {
                username: String,
            }
            let user: User = serde_json::from_slice(&reply.body)
                .map_err(|error| format!("GitLab did not say who the token is of: {error}"))?;
            Ok(Next::Ask(Step::Notes { lost, me: user.username, page: 1 }))
        }
        (reply, Step::Notes { lost, me, page }) => found_in(&reply, place, lost, me, page),
        (_, Step::Post(_)) => unreachable!("answered above"),
    }
}

impl Comments {
    pub fn send<T>(
        &mut self,
        instances: &[Instance],
        comment: NewReviewComment,
    ) -> Result<Reply<T>, String> {
        let place = Place::of(instances, &comment.id)?;
        self.begin(place, Step::Look(comment))
    }

    pub fn find<T>(
        &mut self,
        instances: &[Instance],
        lost: LostReviewComment,
    ) -> Result<Reply<T>, String> {
        let place = Place::of(instances, &lost.id)?;
        self.begin(place, Step::Me(lost))
    }

    fn begin<T>(&mut self, place: Place, step: Step) -> Result<Reply<T>, String> {
        let token = FIRST_TOKEN + self.started;
        self.started += 1;
        self.ask(token, place, step)?;
        Ok(Reply::Later(token))
    }

    fn ask(&mut self, token: u64, place: Place, step: Step) -> Result<(), String> {
        let id = http::send(&place.request(&step))?;
        self.calls.insert(id, Call { token, place, step });
        Ok(())
    }

    /// Gives an answer that is not its own back.
    pub fn on_http_response(&mut self, response: HttpResponse) -> Option<HttpResponse> {
        let Some(Call { token, place, step }) = self.calls.remove(&response.request) else {
            return Some(response);
        };
        let answer = match next(&place, step, response.answer) {
            Ok(Next::Ask(step)) => match self.ask(token, place, step) {
                Ok(()) => return None,
                Err(error) => Err(error),
            },
            Ok(Next::Done(outcome)) => Ok(*outcome),
            Err(error) => Err(error),
        };
        if let Err(error) = completions::complete(token, answer.as_ref().map_err(String::as_str)) {
            log::warn(format!("cannot say what became of a comment: {error}"));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_gitlab_would_run_becomes_text() {
        assert_eq!(inert("/close"), "\\/close");
        assert_eq!(inert("Fine.\r\n/approve\r\n/ merge"), "Fine.\n\\/approve\n/ merge");
        assert_eq!(inert("see /close, or `/close`\n  /close"), "see /close, or `/close`\n  /close");
        assert_eq!(inert("// a\n/* b */\n/etc/hosts"), "// a\n/* b */\n\\/etc/hosts");
    }

    #[test]
    fn code_keeps_its_lines_only_where_the_block_is_surely_one() {
        let code = "```sh\n/usr/bin/env\n```";
        assert_eq!(inert(code), code);
        assert_eq!(inert(&format!("{code}\n/close")), format!("{code}\n\\/close"));
        for open in ["```\n/close", "~~~\n/close\n~~~", "````\n/close\n````", " ```\n/close\n ```"]
        {
            assert!(inert(open).contains("\\/close"), "{open}");
        }
        // What looks like an opening is a line of code itself.
        assert_eq!(inert("```\n```\n/close\n```"), "```\n```\n\\/close\n```");
    }

    fn line(old: Option<u32>, new: Option<u32>) -> DiffLine {
        DiffLine { old, new }
    }

    fn body(target: CommentTarget) -> Value {
        let whole = is_several(&target);
        let comment = NewReviewComment {
            id: "https://g.example/a/b!3".into(),
            head: "h".into(),
            text: "hm".into(),
            target,
        };
        let refs = Refs { base: "b".into(), start: "s".into(), head: "h".into() };
        Posting { comment, refs, web_url: String::new(), whole }.body()
    }

    fn lines(first: DiffLine, last: DiffLine) -> CommentTarget {
        let (path, old_path) = ("new.rs".to_owned(), Some("old.rs".to_owned()));
        CommentTarget::Lines(CommentLines { path, old_path, first, last })
    }

    #[test]
    fn a_comment_stands_on_its_line_in_the_file_as_both_sides_name_it() {
        let (added, kept) = (line(None, Some(7)), line(Some(5), Some(6)));
        let one = body(lines(added, added));
        assert_eq!(
            one,
            json!({ "body": "hm", "position": {
                "position_type": "text", "base_sha": "b", "start_sha": "s", "head_sha": "h",
                "old_path": "old.rs", "new_path": "new.rs", "new_line": 7 } })
        );
        let several = body(lines(line(Some(4), None), kept));
        assert_eq!(
            several["position"]["line_range"],
            json!({ "start": { "type": "old", "old_line": 4 },
                    "end": { "type": null, "old_line": 5, "new_line": 6 } })
        );
        let (old, new) = (&several["position"]["old_line"], &several["position"]["new_line"]);
        assert_eq!((old, new), (&json!(5), &json!(6)));
    }

    #[test]
    fn a_file_is_named_and_a_whole_change_has_no_place() {
        let file = body(CommentTarget::File(CommentFile { path: "a.rs".into(), old_path: None }));
        assert_eq!(file["position"]["position_type"], "file");
        assert_eq!(file["position"]["old_path"], "a.rs");
        assert_eq!(body(CommentTarget::Change), json!({ "body": "hm" }));
    }
}
