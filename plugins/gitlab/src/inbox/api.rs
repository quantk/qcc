//! What the list of reviews asks GitLab, and the answers read into what it needs.

use qcc_plugin_sdk::home;
use qcc_plugin_sdk::types::{ReviewChecks, ReviewState};
use serde::Deserialize;
use serde_json::{Value, json};

use super::standing::{Attention, Discussion, Note};
use crate::client::project_url;
use crate::merge_requests::api::Approvals;

/// The most GitLab gives in one page.
pub const PER_PAGE: usize = 100;

/// Milliseconds since the Unix epoch. A server may be set to answer in its own time
/// zone: `2026-12-03T21:24:40.100+03:00`.
pub fn time(text: &str) -> Option<u64> {
    let (date, clock) = text.split_once('T')?;
    let Some(at) = clock.find(['+', '-']) else {
        return home::timestamp(text);
    };
    let local = home::timestamp(&format!("{date}T{}", &clock[..at]))?;
    let (hours, minutes) = clock[at + 1..].split_once(':')?;
    let offset = (hours.parse::<u64>().ok()? * 60 + minutes.parse::<u64>().ok()?) * 60_000;
    if clock[at..].starts_with('+') { local.checked_sub(offset) } else { local.checked_add(offset) }
}

#[derive(Deserialize, Default)]
struct RawUser {
    #[serde(default)]
    username: String,
}

/// A merge request as a list has it, and the request for one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeRequest {
    pub iid: u64,
    /// `group/project`, as GitLab writes it.
    pub project: String,
    pub title: String,
    pub description: String,
    pub url: String,
    pub author: String,
    pub draft: bool,
    pub state: ReviewState,
    /// Usernames.
    pub reviewers: Vec<String>,
    pub updated_at: u64,
    pub source_branch: String,
    pub target_branch: String,
    pub head: Option<String>,
    /// `None` while GitLab has not worked it out.
    pub conflicts: Option<bool>,
    /// Only the request for one says.
    pub checks: Option<ReviewChecks>,
}

#[derive(Deserialize)]
struct RawMergeRequest {
    iid: u64,
    #[serde(default)]
    title: String,
    description: Option<String>,
    #[serde(default)]
    web_url: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    work_in_progress: bool,
    #[serde(default)]
    source_branch: String,
    #[serde(default)]
    target_branch: String,
    author: Option<RawUser>,
    #[serde(default)]
    reviewers: Vec<RawUser>,
    #[serde(default)]
    updated_at: String,
    sha: Option<String>,
    references: Option<RawReferences>,
    #[serde(default)]
    has_conflicts: bool,
    merge_status: Option<String>,
    head_pipeline: Option<RawPipeline>,
}

#[derive(Deserialize)]
struct RawReferences {
    #[serde(default)]
    full: String,
}

#[derive(Deserialize)]
struct RawPipeline {
    status: String,
}

impl RawMergeRequest {
    /// `known` is the project asked about, for a server that leaves the full reference
    /// out.
    fn read(self, known: Option<&str>) -> Option<MergeRequest> {
        let full = self.references.as_ref().and_then(|references| references.full.split_once('!'));
        let project = full.map(|(project, _)| project).filter(|project| !project.is_empty());
        Some(MergeRequest {
            iid: self.iid,
            project: project.or(known)?.to_owned(),
            title: self.title,
            description: self.description.unwrap_or_default(),
            url: self.web_url,
            author: self.author.unwrap_or_default().username,
            draft: self.draft || self.work_in_progress,
            state: match self.state.as_str() {
                "merged" => ReviewState::Merged,
                "closed" => ReviewState::Closed,
                _ => ReviewState::Open,
            },
            reviewers: self.reviewers.into_iter().map(|user| user.username).collect(),
            updated_at: time(&self.updated_at).unwrap_or_default(),
            source_branch: self.source_branch,
            target_branch: self.target_branch,
            head: self.sha.filter(|sha| !sha.is_empty()),
            conflicts: match self.merge_status.as_deref() {
                _ if self.has_conflicts => Some(true),
                Some("unchecked" | "checking" | "cannot_be_merged_recheck" | "preparing") => None,
                _ => Some(false),
            },
            checks: self.head_pipeline.map(|pipeline| checks(&pipeline.status)),
        })
    }
}

/// A pipeline's status; GraphQL writes it in capitals.
pub fn checks(status: &str) -> ReviewChecks {
    match status.to_ascii_lowercase().as_str() {
        "success" => ReviewChecks::Passed,
        "failed" => ReviewChecks::Failed,
        "canceled" | "canceling" | "skipped" | "manual" => ReviewChecks::Stopped,
        _ => ReviewChecks::Running,
    }
}

fn unexpected(what: &str, error: impl std::fmt::Display) -> String {
    format!("GitLab answered with something else than {what}: {error}")
}

pub fn parse_list(body: &[u8], project: Option<&str>) -> Result<Vec<MergeRequest>, String> {
    let raw: Vec<RawMergeRequest> =
        serde_json::from_slice(body).map_err(|error| unexpected("merge requests", error))?;
    Ok(raw.into_iter().filter_map(|raw| raw.read(project)).collect())
}

pub fn parse_one(body: &[u8], project: &str) -> Result<MergeRequest, String> {
    let raw: RawMergeRequest =
        serde_json::from_slice(body).map_err(|error| unexpected("a merge request", error))?;
    raw.read(Some(project)).ok_or_else(|| unexpected("a merge request", "it names no project"))
}

/// Where a project is cloned from, ssh first.
pub fn parse_addresses(body: &[u8]) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    struct Raw {
        ssh_url_to_repo: Option<String>,
        http_url_to_repo: Option<String>,
    }
    let raw: Raw = serde_json::from_slice(body).map_err(|error| unexpected("a project", error))?;
    let told = [raw.ssh_url_to_repo, raw.http_url_to_repo].into_iter().flatten();
    Ok(told.filter(|address| !address.is_empty()).collect())
}

/// What GitLab keeps of the reviewer `me`: when they were asked and where they stand.
/// `None` when they are not among the reviewers.
pub fn parse_reviewer(body: &[u8], me: &str) -> Result<Option<Attention>, String> {
    #[derive(Deserialize)]
    struct Raw {
        user: RawUser,
        #[serde(default)]
        state: String,
        #[serde(default)]
        created_at: String,
    }
    let raw: Vec<Raw> =
        serde_json::from_slice(body).map_err(|error| unexpected("reviewers", error))?;
    Ok(raw
        .into_iter()
        .find(|reviewer| reviewer.user.username == me)
        .map(|reviewer| Attention { state: reviewer.state, asked_at: time(&reviewer.created_at) }))
}

/// One page of discussions, GitLab's own notes included: they tell of commits pushed and
/// of approvals.
pub fn parse_discussions(body: &[u8]) -> Result<Vec<Discussion>, String> {
    #[derive(Deserialize)]
    struct Raw {
        #[serde(default)]
        notes: Vec<RawNote>,
    }
    #[derive(Deserialize)]
    struct RawNote {
        author: Option<RawUser>,
        #[serde(default)]
        body: String,
        #[serde(default)]
        created_at: String,
        #[serde(default)]
        system: bool,
        #[serde(default)]
        resolvable: bool,
        #[serde(default)]
        resolved: bool,
        resolved_by: Option<RawUser>,
        #[serde(default)]
        resolved_at: Option<String>,
    }
    let raw: Vec<Raw> =
        serde_json::from_slice(body).map_err(|error| unexpected("discussions", error))?;
    Ok(raw
        .into_iter()
        .map(|discussion| {
            let resolvable = discussion.notes.iter().any(|note| note.resolvable);
            let resolved =
                discussion.notes.iter().filter(|note| note.resolvable).all(|note| note.resolved);
            let resolved = (resolvable && resolved)
                .then(|| {
                    discussion.notes.iter().rev().find_map(|note| {
                        let by = note.resolved_by.as_ref()?.username.clone();
                        Some((by, note.resolved_at.as_deref().and_then(time).unwrap_or_default()))
                    })
                })
                .flatten()
                .or_else(|| (resolvable && resolved).then(Default::default));
            Discussion {
                resolvable,
                resolved,
                notes: discussion
                    .notes
                    .into_iter()
                    .map(|note| Note {
                        author: note.author.unwrap_or_default().username,
                        at: time(&note.created_at).unwrap_or_default(),
                        body: note.body,
                        system: note.system,
                    })
                    .collect(),
            }
        })
        .collect())
}

/// What the REST API leaves out or tells wrong.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extras {
    /// Of the latest commit. The `head_pipeline` of the REST API stays that of an older
    /// one after a push that started no pipeline.
    pub checks: Option<ReviewChecks>,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
    pub approvals: Option<Approvals>,
    pub talk: Talk,
}

/// How far the discussions have come: a comment or a resolved discussion does not always
/// change when the merge request was updated.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Talk {
    notes: Option<u32>,
    resolved: Option<u32>,
}

/// Merge requests whose [`Extras`] are asked for at once. GitLab refuses a query whose
/// complexity is over 250, and one merge request takes about 15 of it.
pub const EXTRAS_AT_ONCE: usize = 10;

/// What [`extras_query`] asks of a merge request, by the name of the field. GitLab refuses
/// a query with a field it does not know: the free edition has no numbers of approvals, an
/// old server may lack others.
const EXTRA_FIELDS: [(&str, &str); 7] = [
    ("diffStatsSummary", "diffStatsSummary { additions deletions }"),
    ("headPipeline", "headPipeline { status }"),
    ("userNotesCount", "userNotesCount"),
    ("resolvedDiscussionsCount", "resolvedDiscussionsCount"),
    ("approvedBy", "approvedBy { nodes { username } }"),
    ("approvalsRequired", "approvalsRequired"),
    ("approvalsLeft", "approvalsLeft"),
];

pub fn graphql_url(base: &str) -> String {
    format!("{base}/api/graphql")
}

/// One query for the [`Extras`] of many merge requests, which the REST API gives only one
/// by one. The fields the server is known to be `lacking` are left out.
pub fn extras_query<'a>(
    of: impl IntoIterator<Item = (&'a str, u64)>,
    lacking: &[&'static str],
) -> Value {
    let fields = EXTRA_FIELDS.iter().filter(|(name, _)| !lacking.contains(name));
    let fields = fields.map(|(_, field)| *field).collect::<Vec<_>>().join(" ");
    let mut query = String::from("query {");
    for (at, (project, iid)) in of.into_iter().enumerate() {
        // A GraphQL string takes the escapes of a JSON one.
        let project = Value::from(project);
        query.push_str(&format!(
            " m{at}: project(fullPath: {project}) {{ mergeRequest(iid: \"{iid}\") {{ \
             {fields} }} }}"
        ));
    }
    query.push_str(" }");
    json!({ "query": query })
}

/// The fields of [`extras_query`] the server refused the whole query for.
pub fn unknown_fields(body: &[u8]) -> Vec<&'static str> {
    let answer: Value = serde_json::from_slice(body).unwrap_or_default();
    let errors = answer.get("errors").and_then(Value::as_array).into_iter().flatten();
    let refused: Vec<&str> = errors
        .filter_map(|error| error.get("extensions"))
        .filter(|details| details["code"] == "undefinedField")
        .filter(|details| details["typeName"] == "MergeRequest")
        .filter_map(|details| details["fieldName"].as_str())
        .collect();
    EXTRA_FIELDS.iter().map(|(name, _)| *name).filter(|name| refused.contains(name)).collect()
}

/// `None` when the server does not say who approved: that is not the same as nobody.
fn approvals(found: &Value) -> Option<Approvals> {
    let by = found.pointer("/approvedBy/nodes")?.as_array()?;
    let number = |name: &str| found.get(name)?.as_u64().and_then(|n| u32::try_from(n).ok());
    Some(Approvals {
        approved_by: by
            .iter()
            .map(|user| user["username"].as_str().unwrap_or_default().to_owned())
            .collect(),
        required: number("approvalsRequired"),
        left: number("approvalsLeft"),
    })
}

/// The answer to [`extras_query`], in the order asked; `None` for one it does not have.
pub fn parse_extras(body: &[u8], count: usize) -> Result<Vec<Option<Extras>>, String> {
    let answer: Value =
        serde_json::from_slice(body).map_err(|error| unexpected("GraphQL data", error))?;
    let data = answer.get("data").filter(|data| data.is_object()).ok_or_else(|| {
        let said = answer.pointer("/errors/0/message").and_then(Value::as_str);
        unexpected("GraphQL data", said.unwrap_or("no data"))
    })?;
    let number = |value: Option<&Value>| value?.as_u64().and_then(|n| u32::try_from(n).ok());
    Ok((0..count)
        .map(|at| {
            let found = data.pointer(&format!("/m{at}/mergeRequest"))?;
            found.is_object().then(|| Extras {
                checks: found.pointer("/headPipeline/status").and_then(Value::as_str).map(checks),
                additions: number(found.pointer("/diffStatsSummary/additions")),
                deletions: number(found.pointer("/diffStatsSummary/deletions")),
                approvals: approvals(found),
                talk: Talk {
                    notes: number(found.get("userNotesCount")),
                    resolved: number(found.get("resolvedDiscussionsCount")),
                },
            })
        })
        .collect())
}

/// Open merge requests `filter` names, the latest changed first.
fn open_url(prefix: &str, filter: &str) -> String {
    format!(
        "{prefix}/merge_requests?state=opened&scope=all&{filter}order_by=updated_at&sort=desc\
         &per_page={PER_PAGE}"
    )
}

pub fn to_review_url(base: &str, me: &str) -> String {
    let me = crate::client::encode(me);
    open_url(&format!("{base}/api/v4"), &format!("reviewer_username={me}&"))
}

pub fn authored_url(base: &str, me: &str) -> String {
    let me = crate::client::encode(me);
    open_url(&format!("{base}/api/v4"), &format!("author_username={me}&"))
}

pub fn in_project_url(base: &str, project: &str) -> String {
    open_url(&project_url(base, project), "")
}

/// Merge requests asked about by one request, so that its address stays short enough.
pub const STATES_AT_ONCE: usize = 50;

/// These merge requests of a project, whatever their state.
pub fn states_url(base: &str, project: &str, iids: &[u64]) -> String {
    let iids: String = iids.iter().map(|iid| format!("iids[]={iid}&")).collect();
    let prefix = project_url(base, project);
    format!("{prefix}/merge_requests?{iids}state=all&scope=all&per_page={PER_PAGE}")
}

pub fn reviewers_url(base: &str, project: &str, iid: u64) -> String {
    format!("{}/merge_requests/{iid}/reviewers", project_url(base, project))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = include_str!("../../tests/fixtures/inbox_to_review.json");
    const ONE: &str = include_str!("../../tests/fixtures/inbox_mr.json");
    const REVIEWERS: &str = include_str!("../../tests/fixtures/inbox_reviewers.json");
    const DISCUSSIONS: &str = include_str!("../../tests/fixtures/inbox_discussions.json");

    #[test]
    fn times_are_read_in_any_zone() {
        let utc = time("2026-12-03T18:24:40.100Z");
        assert!(utc.is_some());
        assert_eq!(time("2026-12-03T21:24:40.100+03:00"), utc);
        assert_eq!(time("2026-12-03T13:54:40.100-04:30"), utc);
        assert_eq!(time("soon"), None);
        assert_eq!(time(""), None);
    }

    #[test]
    fn a_list_and_the_whole_of_one() {
        let list = parse_list(LIST.as_bytes(), None).unwrap();
        let brief: Vec<_> =
            list.iter().map(|mr| (mr.project.as_str(), mr.iid, mr.draft, mr.checks)).collect();
        assert_eq!(
            brief,
            [("shop/shop-api", 128, false, None), ("shop/web/storefront", 90, true, None)]
        );
        assert_eq!(list[0].reviewers, ["me", "carol"]);
        assert_eq!(list[0].conflicts, Some(false));
        assert_eq!(list[1].conflicts, None, "GitLab is still checking");

        let one = parse_one(ONE.as_bytes(), "asked/for").unwrap();
        assert_eq!(one.project, "shop/shop-api");
        assert_eq!(one.checks, Some(ReviewChecks::Passed));
        assert_eq!(one.head.as_deref(), Some("9a1b2c3d4e5f60718293a4b5c6d7e8f901234567"));
        assert_eq!(one.state, ReviewState::Open);
        assert!(one.description.starts_with("Retries"));

        // An old server has no full reference; without a project there is no telling which.
        let bare = br#"[{"iid": 1}]"#;
        assert_eq!(parse_list(bare, Some("a/b")).unwrap()[0].project, "a/b");
        assert_eq!(parse_list(bare, None).unwrap(), []);
        assert!(parse_list(br#"{"message":"401"}"#, None).is_err());
    }

    #[test]
    fn the_reviewer_is_found_by_name() {
        let me = parse_reviewer(REVIEWERS.as_bytes(), "me").unwrap().unwrap();
        assert_eq!((me.state.as_str(), me.asked_at), ("unreviewed", time("2026-12-03T10:00:00Z")));
        assert_eq!(parse_reviewer(REVIEWERS.as_bytes(), "nobody").unwrap(), None);
    }

    #[test]
    fn discussions_keep_who_resolved_them() {
        let list = parse_discussions(DISCUSSIONS.as_bytes()).unwrap();
        let brief: Vec<_> = list
            .iter()
            .map(|d| (d.notes.len(), d.resolvable, d.resolved.as_ref().map(|r| r.0.as_str())))
            .collect();
        assert_eq!(
            brief,
            [(1, true, Some("alice")), (2, true, None), (1, true, None), (1, false, None)]
        );
        assert!(list[3].notes[0].system);
    }

    #[test]
    fn extras_are_asked_for_together_and_missing_ones_stay_unknown() {
        let query = extras_query([("a/b", 1), ("c\"d", 2)], &[]);
        let text = query["query"].as_str().unwrap();
        assert!(
            text.contains(r#"m0: project(fullPath: "a/b") { mergeRequest(iid: "1")"#),
            "{text}"
        );
        assert!(text.contains(r#"m1: project(fullPath: "c\"d")"#), "{text}");
        let answer = br#"{"data": {
            "m0": {"mergeRequest": {"diffStatsSummary": {"additions": 64, "deletions": 31},
                                    "headPipeline": {"status": "WAITING_FOR_RESOURCE"},
                                    "userNotesCount": 5, "resolvedDiscussionsCount": 2,
                                    "approvedBy": {"nodes": [{"username": "alice"}]},
                                    "approvalsRequired": 2, "approvalsLeft": 1}},
            "m1": null}}"#;
        let some = Extras {
            checks: Some(ReviewChecks::Running),
            additions: Some(64),
            deletions: Some(31),
            approvals: Some(Approvals {
                approved_by: vec!["alice".into()],
                required: Some(2),
                left: Some(1),
            }),
            talk: Talk { notes: Some(5), resolved: Some(2) },
        };
        assert_eq!(parse_extras(answer, 2).unwrap(), [Some(some), None]);
        let refused = parse_extras(br#"{"errors": [{"message": "too complex"}]}"#, 1);
        assert!(refused.unwrap_err().contains("too complex"));
    }

    #[test]
    fn a_field_the_server_does_not_know_is_left_out_of_the_next_query() {
        // What GitLab CE 19.6 answers.
        let refused = br#"{"errors": [
            {"message": "Field 'approvalsRequired' doesn't exist on type 'MergeRequest'",
             "path": ["query", "m0", "mergeRequest", "approvalsRequired"],
             "extensions": {"code": "undefinedField", "typeName": "MergeRequest",
                            "fieldName": "approvalsRequired"}},
            {"message": "Field 'approvalsLeft' doesn't exist on type 'MergeRequest'",
             "extensions": {"code": "undefinedField", "typeName": "MergeRequest",
                            "fieldName": "approvalsLeft"}}]}"#;
        let lacking = unknown_fields(refused);
        assert_eq!(lacking, ["approvalsRequired", "approvalsLeft"]);
        let query = extras_query([("a/b", 1)], &lacking).to_string();
        assert!(!query.contains("approvalsRequired") && !query.contains("approvalsLeft"));
        assert!(query.contains("approvedBy { nodes { username } }"), "{query}");

        assert!(unknown_fields(br#"{"errors": [{"message": "too complex"}]}"#).is_empty());
        assert!(unknown_fields(br#"{"data": {"m0": null}}"#).is_empty());
        assert!(unknown_fields(b"<html>").is_empty());
    }

    #[test]
    fn who_approved_is_unknown_unless_the_server_says() {
        let of = |merge_request: Value| {
            let body = json!({ "data": { "m0": { "mergeRequest": merge_request } } }).to_string();
            parse_extras(body.as_bytes(), 1).unwrap().remove(0).unwrap().approvals
        };
        assert_eq!(of(json!({ "userNotesCount": 1 })), None);
        assert_eq!(of(json!({ "approvedBy": null })), None);
        let nobody = Approvals { approved_by: Vec::new(), required: None, left: None };
        assert_eq!(of(json!({ "approvedBy": { "nodes": [] } })), Some(nobody));
    }

    #[test]
    fn addresses() {
        assert_eq!(
            to_review_url("https://g.example/gl", "a.b c"),
            "https://g.example/gl/api/v4/merge_requests?state=opened&scope=all\
             &reviewer_username=a.b%20c&order_by=updated_at&sort=desc&per_page=100"
        );
        assert_eq!(
            in_project_url("https://g.example", "a/b"),
            "https://g.example/api/v4/projects/a%2Fb/merge_requests?state=opened&scope=all\
             &order_by=updated_at&sort=desc&per_page=100"
        );
    }
}
