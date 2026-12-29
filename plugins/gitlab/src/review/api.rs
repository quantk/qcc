//! The merge request API as the review needs it: the requests, the answers read
//! into [`Mr`], [`File`]s and [`Discussion`]s, and the bodies of what the review
//! writes.

use serde::Deserialize;
use serde_json::{Value, json};

use super::diff::{self, Row};
use crate::client::project_url;

/// Changed files asked for per page.
const FILES_PER_PAGE: u32 = 100;
/// Pages of files and of discussions followed, so a huge merge request does not
/// keep the panel busy for good.
pub const MAX_PAGES: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refs {
    pub base: String,
    pub start: String,
    pub head: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mr {
    pub iid: u64,
    pub title: String,
    pub web_url: String,
    pub state: String,
    pub source_branch: String,
    pub target_branch: String,
    pub author: String,
    /// `None` while GitLab is still working the diff out.
    pub refs: Option<Refs>,
}

impl Mr {
    pub fn head(&self) -> Option<&str> {
        self.refs.as_ref().map(|refs| refs.head.as_str())
    }

    pub fn is_open(&self) -> bool {
        self.state == "opened"
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub old_path: String,
    pub new_path: String,
    pub new_file: bool,
    pub deleted: bool,
    pub renamed: bool,
    pub rows: Vec<Row>,
    /// GitLab left the diff out (too large, collapsed, binary): nothing to comment on.
    pub withheld: bool,
    pub added: usize,
    pub removed: usize,
}

impl File {
    /// The name the file has now (the old one for a deleted file).
    pub fn path(&self) -> &str {
        if self.deleted { &self.old_path } else { &self.new_path }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: u64,
    pub author: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Where {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    /// The head the comment was made against.
    pub head: Option<String>,
}

impl Where {
    pub fn path(&self) -> Option<&str> {
        self.new_path.as_deref().or(self.old_path.as_deref())
    }

    pub fn line(&self) -> Option<u32> {
        self.new_line.or(self.old_line)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discussion {
    pub id: String,
    pub notes: Vec<Note>,
    /// A line of the diff, for a comment made on one.
    pub position: Option<Where>,
    pub resolvable: bool,
    pub resolved: bool,
}

impl Discussion {
    /// Needs resolving and is not.
    pub fn is_open(&self) -> bool {
        self.resolvable && !self.resolved
    }
}

#[derive(Deserialize)]
struct RawUser {
    #[serde(default)]
    username: String,
}

#[derive(Deserialize)]
struct RawRefs {
    base_sha: Option<String>,
    start_sha: Option<String>,
    head_sha: Option<String>,
}

#[derive(Deserialize)]
struct RawMr {
    iid: u64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    web_url: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    source_branch: String,
    #[serde(default)]
    target_branch: String,
    author: Option<RawUser>,
    diff_refs: Option<RawRefs>,
}

pub fn parse_mr(body: &[u8]) -> Result<Mr, String> {
    let raw: RawMr = serde_json::from_slice(body).map_err(|error| {
        format!("GitLab answered with something else than a merge request: {error}")
    })?;
    let refs = raw.diff_refs.and_then(|refs| {
        Some(Refs { base: refs.base_sha?, start: refs.start_sha?, head: refs.head_sha? })
    });
    Ok(Mr {
        iid: raw.iid,
        title: raw.title,
        web_url: raw.web_url,
        state: raw.state,
        source_branch: raw.source_branch,
        target_branch: raw.target_branch,
        author: raw.author.map(|user| user.username).unwrap_or_default(),
        refs,
    })
}

#[derive(Deserialize)]
struct RawFile {
    #[serde(default)]
    old_path: String,
    #[serde(default)]
    new_path: String,
    #[serde(default)]
    new_file: bool,
    #[serde(default)]
    deleted_file: bool,
    #[serde(default)]
    renamed_file: bool,
    #[serde(default)]
    diff: String,
    #[serde(default)]
    too_large: bool,
    #[serde(default)]
    collapsed: bool,
}

/// The answer to [`files_url`] (a list) or [`changes_url`] (an object with the list
/// in `changes`).
pub fn parse_files(body: &[u8]) -> Result<Vec<File>, String> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|error| format!("GitLab answered with something else than files: {error}"))?;
    let list = match value {
        Value::Array(_) => value,
        Value::Object(mut object) => object.remove("changes").unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let raw: Vec<RawFile> = serde_json::from_value(list)
        .map_err(|error| format!("GitLab answered with something else than files: {error}"))?;
    Ok(raw
        .into_iter()
        .map(|raw| {
            let rows = diff::parse(&raw.diff);
            let (mut added, mut removed) = (0, 0);
            for line in diff::lines(&rows) {
                match line.kind {
                    diff::Kind::Added => added += 1,
                    diff::Kind::Removed => removed += 1,
                    diff::Kind::Context => {}
                }
            }
            File {
                withheld: raw.too_large
                    || raw.collapsed
                    || (raw.diff.is_empty()
                        && !raw.renamed_file
                        && !raw.new_file
                        && !raw.deleted_file)
                    || (rows.is_empty() && !raw.diff.is_empty()),
                old_path: raw.old_path,
                new_path: raw.new_path,
                new_file: raw.new_file,
                deleted: raw.deleted_file,
                renamed: raw.renamed_file,
                rows,
                added,
                removed,
            }
        })
        .collect())
}

#[derive(Deserialize)]
struct RawPosition {
    old_path: Option<String>,
    new_path: Option<String>,
    old_line: Option<u32>,
    new_line: Option<u32>,
    head_sha: Option<String>,
}

#[derive(Deserialize)]
struct RawNote {
    id: u64,
    #[serde(default)]
    body: String,
    author: Option<RawUser>,
    #[serde(default)]
    system: bool,
    #[serde(default)]
    resolvable: bool,
    #[serde(default)]
    resolved: bool,
    position: Option<RawPosition>,
}

#[derive(Deserialize)]
struct RawDiscussion {
    id: String,
    #[serde(default)]
    notes: Vec<RawNote>,
}

/// The answer to [`discussions_url`]. Discussions made only of GitLab's own notes
/// ("added 1 commit") are left out.
pub fn parse_discussions(body: &[u8]) -> Result<Vec<Discussion>, String> {
    let raw: Vec<RawDiscussion> = serde_json::from_slice(body).map_err(|error| {
        format!("GitLab answered with something else than discussions: {error}")
    })?;
    Ok(raw
        .into_iter()
        .filter_map(|discussion| {
            let resolvable = discussion.notes.iter().any(|note| note.resolvable);
            let resolved = resolvable
                && discussion.notes.iter().filter(|note| note.resolvable).all(|note| note.resolved);
            let position =
                discussion.notes.iter().find_map(|note| note.position.as_ref()).map(|position| {
                    Where {
                        old_path: position.old_path.clone(),
                        new_path: position.new_path.clone(),
                        old_line: position.old_line,
                        new_line: position.new_line,
                        head: position.head_sha.clone(),
                    }
                });
            let notes: Vec<Note> = discussion
                .notes
                .into_iter()
                .filter(|note| !note.system)
                .map(|note| Note {
                    id: note.id,
                    author: note.author.map(|user| user.username).unwrap_or_default(),
                    body: note.body,
                })
                .collect();
            (!notes.is_empty()).then_some(Discussion {
                id: discussion.id,
                notes,
                position,
                resolvable,
                resolved,
            })
        })
        .collect())
}

/// One of the notes of a merge request, whichever discussion it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlainNote {
    pub id: u64,
    pub author: String,
    pub body: String,
    pub created_at: String,
}

/// The answer to [`notes_url`].
pub fn parse_notes(body: &[u8]) -> Result<Vec<PlainNote>, String> {
    #[derive(Deserialize)]
    struct Raw {
        id: u64,
        #[serde(default)]
        body: String,
        author: Option<RawUser>,
        #[serde(default)]
        created_at: String,
    }
    let raw: Vec<Raw> = serde_json::from_slice(body)
        .map_err(|error| format!("GitLab answered with something else than comments: {error}"))?;
    let plain = |note: Raw| PlainNote {
        id: note.id,
        author: note.author.map(|user| user.username).unwrap_or_default(),
        body: note.body,
        created_at: note.created_at,
    };
    Ok(raw.into_iter().map(plain).collect())
}

/// What `GET /personal_access_tokens/self` says: whether the token can write.
pub fn can_write(body: &[u8]) -> Option<bool> {
    #[derive(Deserialize)]
    struct Raw {
        scopes: Vec<String>,
    }
    let raw: Raw = serde_json::from_slice(body).ok()?;
    Some(raw.scopes.iter().any(|scope| scope == "api"))
}

fn mr_url(base: &str, project: &str, iid: u64) -> String {
    format!("{}/merge_requests/{iid}", project_url(base, project))
}

pub fn detail_url(base: &str, project: &str, iid: u64) -> String {
    mr_url(base, project, iid)
}

/// `/diffs` (GitLab 15.7 and later); older servers have [`changes_url`].
pub fn files_url(base: &str, project: &str, iid: u64, page: u32) -> String {
    format!("{}/diffs?per_page={FILES_PER_PAGE}&page={page}", mr_url(base, project, iid))
}

pub fn changes_url(base: &str, project: &str, iid: u64) -> String {
    format!("{}/changes", mr_url(base, project, iid))
}

pub fn discussions_url(base: &str, project: &str, iid: u64, page: u32) -> String {
    format!("{}/discussions?per_page=100&page={page}", mr_url(base, project, iid))
}

/// The newest first.
pub fn notes_url(base: &str, project: &str, iid: u64, page: u32) -> String {
    let order = "sort=desc&order_by=created_at";
    format!("{}/notes?{order}&per_page=100&page={page}", mr_url(base, project, iid))
}

pub fn token_url(base: &str) -> String {
    format!("{base}/api/v4/personal_access_tokens/self")
}

pub fn post_discussion_url(base: &str, project: &str, iid: u64) -> String {
    format!("{}/discussions", mr_url(base, project, iid))
}

pub fn post_reply_url(base: &str, project: &str, iid: u64, discussion: &str) -> String {
    format!(
        "{}/discussions/{}/notes",
        mr_url(base, project, iid),
        crate::client::encode(discussion)
    )
}

/// The body of a comment on a line.
pub fn line_body(text: &str, refs: &Refs, target: &super::draft::LineTarget) -> Value {
    let mut position = json!({
        "position_type": "text",
        "base_sha": refs.base,
        "start_sha": refs.start,
        "head_sha": refs.head,
        "old_path": target.old_path,
        "new_path": target.new_path,
    });
    if let Some(line) = target.old_line {
        position["old_line"] = line.into();
    }
    if let Some(line) = target.new_line {
        position["new_line"] = line.into();
    }
    json!({ "body": text, "position": position })
}

pub fn text_body(text: &str) -> Value {
    json!({ "body": text })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MR: &str = include_str!("../../tests/fixtures/review_mr.json");
    const FILES: &str = include_str!("../../tests/fixtures/review_diffs.json");
    const DISCUSSIONS: &str = include_str!("../../tests/fixtures/review_discussions.json");

    #[test]
    fn a_merge_request_with_its_refs() {
        let mr = parse_mr(MR.as_bytes()).unwrap();
        assert_eq!((mr.iid, mr.author.as_str()), (42, "alice"));
        assert_eq!(mr.source_branch, "feature/review");
        assert_eq!(mr.head(), Some("9a1b2c3d4e5f"));
        assert!(mr.is_open());
        assert!(parse_mr(b"[]").is_err());
    }

    #[test]
    fn files_with_counts_and_withheld_diffs() {
        let files = parse_files(FILES.as_bytes()).unwrap();
        let summary: Vec<_> = files
            .iter()
            .map(|f| (f.path(), f.added, f.removed, f.withheld, f.renamed, f.deleted))
            .collect();
        assert_eq!(
            summary,
            [
                ("src/cache.rs", 2, 1, false, false, false),
                ("src/old.rs", 0, 1, false, false, true),
                ("docs/new_name.md", 0, 0, false, true, false),
                ("big.lock", 0, 0, true, false, false),
            ]
        );
        // The old `/changes` answer has the list inside an object.
        let wrapped = format!("{{\"changes\": {FILES}}}");
        assert_eq!(parse_files(wrapped.as_bytes()).unwrap().len(), 4);
    }

    #[test]
    fn discussions_without_gitlabs_own_notes() {
        let list = parse_discussions(DISCUSSIONS.as_bytes()).unwrap();
        let ids: Vec<_> =
            list.iter().map(|d| (d.id.as_str(), d.is_open(), d.notes.len())).collect();
        assert_eq!(ids, [("d1", true, 2), ("d2", false, 1), ("d3", false, 1)]);
        let line = list[0].position.as_ref().unwrap();
        assert_eq!(
            (line.path(), line.line(), line.head.as_deref()),
            (Some("src/cache.rs"), Some(40), Some("0123abc"))
        );
        assert!(list[2].position.is_none() && !list[2].resolvable);
    }

    #[test]
    fn what_the_token_may_do() {
        assert_eq!(can_write(br#"{"scopes":["read_api"]}"#), Some(false));
        assert_eq!(can_write(br#"{"scopes":["api","read_user"]}"#), Some(true));
        assert_eq!(can_write(br#"{"message":"404 Not Found"}"#), None);
    }

    #[test]
    fn a_line_comment_is_a_position_in_the_diff() {
        use super::super::diff::Side;
        use super::super::draft::LineTarget;
        let refs = Refs { base: "b".into(), start: "s".into(), head: "h".into() };
        let target = LineTarget {
            old_path: "a.rs".into(),
            new_path: "a.rs".into(),
            side: Side::New,
            old_line: None,
            new_line: Some(7),
            quote: "x".into(),
        };
        assert_eq!(
            line_body("hm", &refs, &target),
            json!({ "body": "hm", "position": {
                "position_type": "text", "base_sha": "b", "start_sha": "s", "head_sha": "h",
                "old_path": "a.rs", "new_path": "a.rs", "new_line": 7 } })
        );
        assert_eq!(
            post_reply_url("https://g.example", "a/b", 3, "abc"),
            "https://g.example/api/v4/projects/a%2Fb/merge_requests/3/discussions/abc/notes"
        );
    }
}
