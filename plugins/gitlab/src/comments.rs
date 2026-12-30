//! Comments the user sends to the author from the app's review of a merge request, and
//! the search for one whose fate nobody knows.
//!
//! The merge request is read first: a comment is about the commit the user looked at.
//! Until the comment itself went out, any trouble is an error, which says for certain
//! that nothing was sent; from then on no answer means that it may have arrived.

use qcc_forge::{Instance, tracker};
use qcc_plugin_sdk::http::Request;
use qcc_plugin_sdk::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::client;
use crate::errand::{Answer, Errand, Next, Place, is_lost, read};
use crate::inbox::{by_id, time};
use crate::merge_requests::api::user_url;
use crate::review::api::{self, Refs};

/// How far the clocks of the server and of the user's computer may be apart.
pub const CLOCKS_APART_MS: u64 = 60 * 60 * 1000;
/// Pages of 100 notes looked through, the newest first.
const MAX_PAGES: u32 = 10;

/// Where GitLab is to put a comment; `None`: on the merge request as a whole. `whole`: all
/// the lines are named, not the last one alone.
pub fn position(target: &CommentTarget, refs: &Refs, whole: bool) -> Option<Value> {
    let position = |kind: &str, path: &String, old_path: &Option<String>| {
        json!({
            "position_type": kind,
            "base_sha": refs.base,
            "start_sha": refs.start,
            "head_sha": refs.head,
            "old_path": old_path.as_ref().unwrap_or(path),
            "new_path": path,
        })
    };
    match target {
        CommentTarget::Change | CommentTarget::Discussion(_) => None,
        CommentTarget::File(file) => Some(position("file", &file.path, &file.old_path)),
        CommentTarget::Lines(lines) => {
            let mut position = position("text", &lines.path, &lines.old_path);
            number(&mut position, &lines.last);
            if whole {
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
            Some(position)
        }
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

pub fn is_several(target: &CommentTarget) -> bool {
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

/// GitLab trims what it keeps, and takes `\r` out.
pub fn same_text(note: &str, sent: &str) -> bool {
    let lines = |text: &str| -> Vec<String> {
        text.trim().lines().map(|line| line.trim_end().to_owned()).collect()
    };
    lines(note) == lines(sent)
}

/// Why nothing is said about a merge request any more.
pub enum Past {
    Behind,
    Over(ReviewState),
}

/// The refs a comment is placed by and the address of the merge request, if it still is at
/// `head`.
pub fn stands(head: &str, body: &[u8]) -> Result<Result<(Refs, String), Past>, String> {
    #[derive(Deserialize)]
    struct Latest {
        sha: Option<String>,
    }
    let request = api::parse_mr(body)?;
    match request.state.as_str() {
        "opened" => {}
        "merged" => return Ok(Err(Past::Over(ReviewState::Merged))),
        "closed" => return Ok(Err(Past::Over(ReviewState::Closed))),
        other => {
            return Err(format!("the merge request is {other} just now; try again in a moment"));
        }
    }
    let latest = serde_json::from_slice::<Latest>(body).ok().and_then(|latest| latest.sha);
    if latest.is_some_and(|latest| latest != head) {
        return Ok(Err(Past::Behind));
    }
    match request.refs {
        Some(refs) if refs.head == head => Ok(Ok((refs, request.web_url))),
        _ => {
            Err("GitLab is still working out what the merge request changes; try again in a moment"
                .into())
        }
    }
}

/// The address of the merge request, if it can still be answered in. An answer is about
/// what was said, not about a commit.
pub fn can_answer(body: &[u8]) -> Result<Result<String, Past>, String> {
    let request = api::parse_mr(body)?;
    Ok(match request.state.as_str() {
        "merged" => Err(Past::Over(ReviewState::Merged)),
        "closed" => Err(Past::Over(ReviewState::Closed)),
        _ => Ok(request.web_url),
    })
}

/// GitLab refused the place of a comment, not the comment.
pub fn is_misplaced(reply: &HttpReply, target: &CommentTarget) -> bool {
    let body = String::from_utf8_lossy(&reply.body);
    matches!(reply.status, 400 | 422)
        && matches!(target, CommentTarget::Lines(_) | CommentTarget::File(_))
        && ["line_code", "position", "line_range"].iter().any(|word| body.contains(word))
}

/// One comment on its way, published as it arrives.
pub struct Posting {
    pub text: String,
    pub target: CommentTarget,
    /// Not needed for an answer.
    pub refs: Option<Refs>,
    pub web_url: String,
    pub whole: bool,
}

/// What GitLab made of a [`Posting`].
pub enum Posted {
    Outcome(CommentOutcome),
    /// Not sent, and why.
    Refused(String),
    /// Not sent: an older server may want more of a range than its ends. The last line will
    /// do.
    Again(Posting),
}

impl Posting {
    pub fn new(text: String, target: CommentTarget, refs: Option<Refs>, web_url: String) -> Self {
        let whole = is_several(&target);
        Self { text, target, refs, web_url, whole }
    }

    fn body(&self) -> Value {
        let mut body = json!({ "body": inert(&self.text) });
        let refs = self.refs.as_ref();
        if let Some(position) = refs.and_then(|refs| position(&self.target, refs, self.whole)) {
            body["position"] = position;
        }
        body
    }

    pub fn request(&self, place: &Place) -> Request {
        let under = match &self.target {
            CommentTarget::Discussion(id) => format!("/discussions/{}/notes", client::encode(id)),
            _ => "/discussions".to_owned(),
        };
        place.post(&under, self.body())
    }

    pub fn read(self, place: &Place, answer: Answer) -> Posted {
        #[derive(Deserialize)]
        struct Note {
            id: u64,
        }
        #[derive(Deserialize)]
        struct Discussion {
            id: Option<String>,
            notes: Vec<Note>,
        }
        let lost = is_lost(&answer);
        let reply = match answer {
            Ok(reply) => reply,
            Err(error) => {
                return Posted::Outcome(CommentOutcome::Unsure(place.no_answer(&error)));
            }
        };
        let status = reply.status;
        if (200..300).contains(&status) {
            let made = if let CommentTarget::Discussion(id) = &self.target {
                let note = serde_json::from_slice::<Note>(&reply.body).ok();
                note.map(|note| (Some(id.clone()), note))
            } else {
                let discussion = serde_json::from_slice::<Discussion>(&reply.body).ok();
                discussion.and_then(|made| Some((made.id, made.notes.into_iter().next()?)))
            };
            return Posted::Outcome(match made {
                Some((discussion, Note { id })) => CommentOutcome::Posted(PostedComment {
                    discussion,
                    ..posted(&self.web_url, id)
                }),
                None => CommentOutcome::Unsure(format!(
                    "GitLab took the comment but did not say what it made of it ({status})"
                )),
            });
        }
        let said = client::write_error_message(status, &reply.body);
        if lost {
            Posted::Outcome(CommentOutcome::Unsure(said))
        } else if !is_misplaced(&reply, &self.target) {
            Posted::Refused(said)
        } else if self.whole {
            Posted::Again(Self { whole: false, ..self })
        } else {
            Posted::Outcome(CommentOutcome::Misplaced(said))
        }
    }
}

pub fn posted(web_url: &str, note: u64) -> PostedComment {
    let url = format!("{web_url}#note_{note}");
    PostedComment { id: note.to_string(), url, discussion: None }
}

pub fn web_url(place: &Place) -> String {
    format!("{}/{}/-/merge_requests/{}", place.instance.url, place.project, place.iid)
}

/// Lines of a file as a commit of the merge request has it. The project the request is made to
/// keeps every commit it ever had, also one of a fork or of before the branch was rebased.
pub fn lines_url(instances: &[Instance], lines: &ReviewLines) -> Option<String> {
    let (instance, project, _) = by_id(instances, &lines.id)?;
    let ReviewLines { commit, path, first, last, .. } = lines;
    let is_commit = commit.len() >= 7 && commit.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_commit || path.is_empty() {
        return None;
    }
    let path: Vec<String> = path.split('/').map(client::encode).collect();
    let end = if last > first { format!("-{last}") } else { String::new() };
    // `plain`: a document would be shown rendered, without its lines.
    Some(format!(
        "{}/{project}/-/blob/{commit}/{}?plain=1#L{first}{end}",
        instance.url,
        path.join("/")
    ))
}

/// One comment sent by itself.
pub enum Send {
    /// How the merge request stands before the comment is sent.
    Look(NewReviewComment),
    Post(Box<Posting>),
}

impl Errand for Send {
    fn request(&self, place: &Place) -> Request {
        match self {
            Self::Look(_) => place.get(""),
            Self::Post(posting) => posting.request(place),
        }
    }

    fn on_answer(self: Box<Self>, place: &Place, answer: Answer) -> Result<Next, String> {
        let outcome = match *self {
            Self::Look(comment) if matches!(comment.target, CommentTarget::Discussion(_)) => {
                match can_answer(&read(place, answer)?.body)? {
                    Ok(web_url) => {
                        let posting = Posting::new(comment.text, comment.target, None, web_url);
                        return Ok(Next::ask(Self::Post(Box::new(posting))));
                    }
                    Err(Past::Over(state)) => CommentOutcome::Over(state),
                    Err(Past::Behind) => CommentOutcome::Behind,
                }
            }
            Self::Look(comment) => match stands(&comment.head, &read(place, answer)?.body)? {
                Ok((refs, web_url)) => {
                    let posting = Posting::new(comment.text, comment.target, Some(refs), web_url);
                    return Ok(Next::ask(Self::Post(Box::new(posting))));
                }
                Err(Past::Behind) => CommentOutcome::Behind,
                Err(Past::Over(state)) => CommentOutcome::Over(state),
            },
            Self::Post(posting) => match posting.read(place, answer) {
                Posted::Outcome(outcome) => outcome,
                Posted::Refused(said) => return Err(said),
                Posted::Again(posting) => return Ok(Next::ask(Self::Post(Box::new(posting)))),
            },
        };
        Ok(Next::done(Outcome::ReviewComment(outcome)))
    }
}

/// Who the token is of.
pub fn parse_me(body: &[u8]) -> Result<String, String> {
    #[derive(Deserialize)]
    struct User {
        username: String,
    }
    let user: User = serde_json::from_slice(body)
        .map_err(|error| format!("GitLab did not say who the token is of: {error}"))?;
    Ok(user.username)
}

pub fn ask_me(place: &Place) -> Request {
    place.request("GET", user_url(&place.instance.url), None)
}

pub fn ask_notes(place: &Place, page: u32) -> Request {
    let url = api::notes_url(&place.instance.url, &place.project, place.iid, page);
    place.request("GET", url, None)
}

/// A page of the notes of a merge request, the newest first.
pub struct Notes {
    pub notes: Vec<api::PlainNote>,
    pub next: Older,
}

pub enum Older {
    Page(u32),
    /// Those left are all from before.
    None,
    TooMany,
}

/// The notes of `me` on this page, up to those from before `since`.
pub fn notes_by(reply: &HttpReply, me: &str, since: u64, page: u32) -> Result<Notes, String> {
    let mut notes = api::parse_notes(&reply.body)?;
    let earliest = since.saturating_sub(CLOCKS_APART_MS);
    let at = |note: &api::PlainNote| time(&note.created_at);
    let older = notes.last().and_then(at).is_some_and(|at| at < earliest);
    let next =
        tracker::header(&reply.headers, "x-next-page").and_then(|next| next.trim().parse().ok());
    notes.retain(|note| note.author == me && at(note).is_none_or(|at| at >= earliest));
    let next = match next {
        Some(next) if !older && page < MAX_PAGES => Older::Page(next),
        Some(_) if !older => Older::TooMany,
        _ => Older::None,
    };
    Ok(Notes { notes, next })
}

/// The search for a comment that may have arrived.
pub enum Find {
    Me(LostReviewComment),
    Notes { lost: LostReviewComment, me: String, page: u32 },
}

impl Errand for Find {
    fn request(&self, place: &Place) -> Request {
        match self {
            Self::Me(_) => ask_me(place),
            Self::Notes { page, .. } => ask_notes(place, *page),
        }
    }

    fn on_answer(self: Box<Self>, place: &Place, answer: Answer) -> Result<Next, String> {
        let reply = read(place, answer)?;
        let (lost, me, page) = match *self {
            Self::Me(lost) => {
                let me = parse_me(&reply.body)?;
                return Ok(Next::ask(Self::Notes { lost, me, page: 1 }));
            }
            Self::Notes { lost, me, page } => (lost, me, page),
        };
        let Notes { notes, next } = notes_by(&reply, &me, lost.since, page)?;
        let text = inert(&lost.text);
        let is_it = |note: &&api::PlainNote| {
            same_text(&note.body, &text) && !lost.known.contains(&note.id.to_string())
        };
        if let Some(note) = notes.iter().find(is_it) {
            let found = posted(&web_url(place), note.id);
            return Ok(Next::done(Outcome::ReviewCommentFound(Some(found))));
        }
        match next {
            Older::Page(page) => Ok(Next::ask(Self::Notes { lost, me, page })),
            Older::None => Ok(Next::done(Outcome::ReviewCommentFound(None))),
            Older::TooMany => Err("the merge request has too many comments to look through".into()),
        }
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

    #[test]
    fn a_text_is_the_same_as_gitlab_keeps_it() {
        assert!(same_text("a\nb", "a \r\nb\n\n"));
        assert!(!same_text("a\nb", "a\n b"));
    }

    fn line(old: Option<u32>, new: Option<u32>) -> DiffLine {
        DiffLine { old, new }
    }

    fn body(target: CommentTarget) -> Value {
        let refs = Refs { base: "b".into(), start: "s".into(), head: "h".into() };
        Posting::new("hm".into(), target, Some(refs), String::new()).body()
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
        assert_eq!(body(CommentTarget::Discussion("d".into())), json!({ "body": "hm" }));
    }
}
