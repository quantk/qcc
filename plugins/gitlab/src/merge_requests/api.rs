//! The merge request API as far as the panel needs it: the requests, and the
//! answers turned into [`MergeRequest`]s, with what the watch on a merge request
//! tells the agent: the failed jobs, the notes of the discussions, the token's user.

use qcc_forge::{FailedCheck, Remark, Unresolved};
use serde::Deserialize;

use crate::client::{encode, project_url};

/// Merge requests shown for a branch: the open ones, then the latest others.
pub const MAX_SHOWN: usize = 5;
/// Open merge requests whose pipeline, approvals and discussions are asked for.
pub const MAX_DETAILED: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Opened,
    Draft,
    Merged,
    Closed,
    Locked,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Opened => "opened",
            Self::Draft => "draft",
            Self::Merged => "merged",
            Self::Closed => "closed",
            Self::Locked => "locked",
        }
    }

    pub fn is_open(self) -> bool {
        matches!(self, Self::Opened | Self::Draft)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approvals {
    pub approved_by: Vec<String>,
    /// Only GitLab editions with approval rules say how many are needed.
    pub required: Option<u32>,
    pub left: Option<u32>,
}

/// One merge request as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeRequest {
    pub iid: u64,
    pub title: String,
    pub web_url: String,
    pub state: State,
    pub target_branch: String,
    /// `detailed_merge_status`: `mergeable`, `ci_still_running`, `conflict`, …
    pub merge_status: Option<String>,
    /// The status of the head pipeline: `success`, `failed`, `running`, …
    pub pipeline: Option<String>,
    pub approvals: Option<Approvals>,
    /// Discussions that need resolving and are not; `None` when not asked.
    pub unresolved: Option<Unresolved>,
    /// ISO 8601, as GitLab gives it; sorts by time.
    pub updated_at: String,
    /// The merge request itself came, with what the list leaves out.
    pub detailed: bool,
    /// The head commit.
    pub head: Option<String>,
    pub has_conflicts: bool,
    pub pipeline_id: Option<u64>,
    pub pipeline_url: Option<String>,
    /// The failed jobs of the head pipeline; asked only for the watch.
    pub failed_jobs: Option<Vec<FailedCheck>>,
    /// The notes people wrote in the discussions; `mine` is not set here.
    pub notes: Option<Vec<Remark>>,
    /// The token's user; asked only for the watch.
    pub viewer: Option<String>,
}

#[derive(Deserialize)]
struct RawMergeRequest {
    iid: u64,
    title: String,
    web_url: String,
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    work_in_progress: bool,
    #[serde(default)]
    target_branch: String,
    detailed_merge_status: Option<String>,
    merge_status: Option<String>,
    head_pipeline: Option<RawPipeline>,
    #[serde(default)]
    updated_at: String,
    sha: Option<String>,
    #[serde(default)]
    has_conflicts: bool,
}

#[derive(Deserialize)]
struct RawPipeline {
    id: Option<u64>,
    sha: Option<String>,
    #[serde(default)]
    r#ref: String,
    status: String,
    web_url: Option<String>,
}

impl RawPipeline {
    /// After a push that started no pipeline GitLab goes on giving the one of an older
    /// commit. A pipeline of the merged result runs on a commit of its own.
    fn is_of(&self, head: Option<&str>) -> bool {
        let (Some(sha), Some(head)) = (self.sha.as_deref(), head) else { return true };
        sha == head
            || (self.r#ref.starts_with("refs/merge-requests/") && !self.r#ref.ends_with("/head"))
    }
}

impl RawMergeRequest {
    fn into_model(self) -> MergeRequest {
        let pipeline = self.head_pipeline.filter(|pipeline| pipeline.is_of(self.sha.as_deref()));
        let state = match self.state.as_str() {
            "opened" if self.draft || self.work_in_progress => State::Draft,
            "merged" => State::Merged,
            "closed" => State::Closed,
            "locked" => State::Locked,
            _ => State::Opened,
        };
        MergeRequest {
            iid: self.iid,
            title: self.title,
            web_url: self.web_url,
            state,
            target_branch: self.target_branch,
            // `merge_status` is what GitLab before 15.6 has.
            merge_status: self.detailed_merge_status.or(self.merge_status),
            pipeline_id: pipeline.as_ref().and_then(|pipeline| pipeline.id),
            pipeline_url: pipeline.as_ref().and_then(|p| p.web_url.clone()),
            pipeline: pipeline.map(|pipeline| pipeline.status),
            approvals: None,
            unresolved: None,
            updated_at: self.updated_at,
            detailed: false,
            head: self.sha,
            has_conflicts: self.has_conflicts,
            failed_jobs: None,
            notes: None,
            viewer: None,
        }
    }
}

/// Every merge request whose source is `branch`, the latest first.
pub fn list_url(base: &str, project: &str, branch: &str) -> String {
    format!(
        "{}/merge_requests?source_branch={}&state=all&order_by=updated_at&sort=desc&per_page=20",
        project_url(base, project),
        encode(branch)
    )
}

/// One merge request: the list leaves out its head pipeline.
pub fn detail_url(base: &str, project: &str, iid: u64) -> String {
    format!("{}/merge_requests/{iid}", project_url(base, project))
}

pub fn approvals_url(base: &str, project: &str, iid: u64) -> String {
    format!("{}/merge_requests/{iid}/approvals", project_url(base, project))
}

pub fn discussions_url(base: &str, project: &str, iid: u64) -> String {
    format!("{}/merge_requests/{iid}/discussions?per_page=100", project_url(base, project))
}

/// The failed jobs of a pipeline.
pub fn failed_jobs_url(base: &str, project: &str, pipeline: u64) -> String {
    format!(
        "{}/pipelines/{pipeline}/jobs?scope%5B%5D=failed&per_page=50",
        project_url(base, project)
    )
}

/// The token's user.
pub fn user_url(base: &str) -> String {
    format!("{base}/api/v4/user")
}

/// The answer to [`list_url`]: open ones first, then the rest, each group the
/// latest first, at most [`MAX_SHOWN`].
pub fn parse_list(body: &[u8]) -> Result<Vec<MergeRequest>, String> {
    let raw: Vec<RawMergeRequest> = serde_json::from_slice(body).map_err(|error| {
        format!("GitLab answered with something else than merge requests: {error}")
    })?;
    let mut list: Vec<MergeRequest> = raw.into_iter().map(RawMergeRequest::into_model).collect();
    list.sort_by(|a, b| {
        b.state.is_open().cmp(&a.state.is_open()).then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    list.truncate(MAX_SHOWN);
    Ok(list)
}

/// The answer to [`detail_url`]: the head pipeline and the merge status now.
pub fn apply_detail(request: &mut MergeRequest, body: &[u8]) -> Result<(), String> {
    let raw: RawMergeRequest = serde_json::from_slice(body).map_err(|error| error.to_string())?;
    let fresh = raw.into_model();
    request.pipeline = fresh.pipeline;
    request.pipeline_id = fresh.pipeline_id;
    request.pipeline_url = fresh.pipeline_url;
    request.merge_status = fresh.merge_status.or(request.merge_status.take());
    request.state = fresh.state;
    request.title = fresh.title;
    request.head = fresh.head.or(request.head.take());
    request.has_conflicts = fresh.has_conflicts;
    request.detailed = true;
    Ok(())
}

#[derive(Deserialize)]
struct RawJob {
    name: String,
    #[serde(default)]
    stage: String,
    web_url: Option<String>,
    #[serde(default)]
    allow_failure: bool,
}

/// The answer to [`failed_jobs_url`]. Jobs allowed to fail do not fail the
/// pipeline, so they are left out.
pub fn apply_failed_jobs(request: &mut MergeRequest, body: &[u8]) -> Result<(), String> {
    let raw: Vec<RawJob> = serde_json::from_slice(body).map_err(|error| error.to_string())?;
    request.failed_jobs = Some(
        raw.into_iter()
            .filter(|job| !job.allow_failure)
            .map(|job| FailedCheck {
                name: if job.stage.is_empty() {
                    job.name
                } else {
                    format!("{} ({})", job.name, job.stage)
                },
                url: job.web_url,
            })
            .collect(),
    );
    Ok(())
}

/// The answer to [`user_url`]: the username.
pub fn parse_user(body: &[u8]) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Raw {
        username: String,
    }
    serde_json::from_slice::<Raw>(body).map(|raw| raw.username).map_err(|error| error.to_string())
}

#[derive(Deserialize)]
struct RawApprovals {
    #[serde(default)]
    approved_by: Vec<RawApprover>,
    approvals_required: Option<u32>,
    approvals_left: Option<u32>,
}

#[derive(Deserialize)]
struct RawApprover {
    user: RawUser,
}

#[derive(Deserialize)]
struct RawUser {
    username: String,
}

/// The answer to [`approvals_url`].
pub fn parse_approvals(body: &[u8]) -> Result<Approvals, String> {
    let raw: RawApprovals = serde_json::from_slice(body).map_err(|error| error.to_string())?;
    Ok(Approvals {
        approved_by: raw.approved_by.into_iter().map(|approver| approver.user.username).collect(),
        required: raw.approvals_required,
        left: raw.approvals_left,
    })
}

pub fn apply_approvals(request: &mut MergeRequest, body: &[u8]) -> Result<(), String> {
    request.approvals = Some(parse_approvals(body)?);
    Ok(())
}

#[derive(Deserialize)]
struct RawDiscussion {
    #[serde(default)]
    notes: Vec<RawNote>,
}

#[derive(Deserialize)]
struct RawNote {
    #[serde(default)]
    resolvable: bool,
    #[serde(default)]
    resolved: bool,
    id: Option<u64>,
    #[serde(default)]
    body: String,
    author: Option<RawUser>,
    /// GitLab's own notes: "added 1 commit", "changed the description".
    #[serde(default)]
    system: bool,
    position: Option<RawPosition>,
}

#[derive(Deserialize)]
struct RawPosition {
    new_path: Option<String>,
    new_line: Option<u64>,
    old_path: Option<String>,
    old_line: Option<u64>,
}

impl RawNote {
    fn remark(&self, web_url: &str) -> Option<Remark> {
        if self.system {
            return None;
        }
        let id = self.id?;
        let place = self.position.as_ref().and_then(|position| {
            let path = position.new_path.as_ref().or(position.old_path.as_ref())?;
            Some(match position.new_line.or(position.old_line) {
                Some(line) => format!("{path}:{line}"),
                None => path.clone(),
            })
        });
        Some(Remark {
            id: format!("note-{id}"),
            author: self.author.as_ref()?.username.clone(),
            mine: false,
            verdict: None,
            body: self.body.clone(),
            place,
            url: Some(format!("{web_url}#note_{id}")),
        })
    }
}

/// The answer to [`discussions_url`]. `next_page` is the `x-next-page` header:
/// set when one page did not hold them all.
pub fn apply_discussions(
    request: &mut MergeRequest,
    body: &[u8],
    next_page: Option<&str>,
) -> Result<(), String> {
    let raw: Vec<RawDiscussion> =
        serde_json::from_slice(body).map_err(|error| error.to_string())?;
    let count = raw
        .iter()
        .filter(|discussion| discussion.notes.iter().any(|note| note.resolvable && !note.resolved))
        .count();
    request.unresolved = Some(Unresolved {
        count: u32::try_from(count).unwrap_or(u32::MAX),
        more: next_page.is_some_and(|page| !page.trim().is_empty()),
    });
    let web_url = request.web_url.clone();
    request.notes = Some(
        raw.iter()
            .flat_map(|discussion| &discussion.notes)
            .filter_map(|note| note.remark(&web_url))
            .collect(),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = include_str!("../../tests/fixtures/merge_requests.json");
    const DETAIL: &str = include_str!("../../tests/fixtures/merge_request.json");
    const APPROVALS: &str = include_str!("../../tests/fixtures/approvals.json");
    const APPROVALS_FREE: &str = include_str!("../../tests/fixtures/approvals_free.json");
    const DISCUSSIONS: &str = include_str!("../../tests/fixtures/discussions.json");

    #[test]
    fn urls_encode_the_project_and_the_branch() {
        assert_eq!(
            list_url("https://gitlab.example.com", "group/sub/project", "feature/mr-panel+x"),
            "https://gitlab.example.com/api/v4/projects/group%2Fsub%2Fproject/merge_requests\
             ?source_branch=feature%2Fmr-panel%2Bx&state=all&order_by=updated_at&sort=desc&per_page=20"
        );
        assert_eq!(
            approvals_url("https://example.org/gitlab", "a/b", 7),
            "https://example.org/gitlab/api/v4/projects/a%2Fb/merge_requests/7/approvals"
        );
    }

    #[test]
    fn the_list_puts_open_merge_requests_first() {
        let list = parse_list(LIST.as_bytes()).unwrap();
        let shown: Vec<(u64, State, Option<&str>)> =
            list.iter().map(|mr| (mr.iid, mr.state, mr.merge_status.as_deref())).collect();
        assert_eq!(
            shown,
            [
                (42, State::Opened, Some("ci_still_running")),
                (40, State::Draft, Some("draft_status")),
                (41, State::Merged, Some("not_open")),
                (38, State::Closed, Some("not_open")),
            ]
        );
        assert_eq!(list[0].title, "Show merge requests in the [thread] panel");
        assert_eq!(
            list[0].web_url,
            "https://gitlab.example.com/group/sub/project/-/merge_requests/42"
        );
        assert_eq!(list[0].target_branch, "main");
        assert_eq!(list[0].pipeline, None, "the list carries no head pipeline");
        assert_eq!(parse_list(b"[]").unwrap(), []);
        assert!(parse_list(br#"{"message":"404 Project Not Found"}"#).is_err());
    }

    #[test]
    fn details_approvals_and_discussions_fill_in_an_open_merge_request() {
        let mut mr = parse_list(LIST.as_bytes()).unwrap().remove(0);
        apply_detail(&mut mr, DETAIL.as_bytes()).unwrap();
        assert_eq!(mr.pipeline.as_deref(), Some("failed"));
        assert_eq!(mr.merge_status.as_deref(), Some("ci_must_pass"));
        assert!(mr.detailed);
        assert_eq!(mr.head.as_deref(), Some("9a1b2c3"));
        assert_eq!(mr.pipeline_id, Some(77120));
        assert!(!mr.has_conflicts);

        // Pushed since, and nothing has run on the new commit.
        let mut later: serde_json::Value = serde_json::from_str(DETAIL).unwrap();
        later["sha"] = "5e6f708".into();
        let mut pushed = mr.clone();
        apply_detail(&mut pushed, later.to_string().as_bytes()).unwrap();
        assert_eq!((pushed.pipeline, pushed.pipeline_id), (None, None));
        later["head_pipeline"]["ref"] = "refs/merge-requests/42/merge".into();
        apply_detail(&mut mr, later.to_string().as_bytes()).unwrap();
        assert_eq!(mr.pipeline_id, Some(77120), "of the merged result, a commit of its own");

        let jobs = br#"[
            {"name": "test", "stage": "check", "web_url": "https://gitlab.example.com/j/1"},
            {"name": "flaky", "stage": "check", "allow_failure": true}
        ]"#;
        apply_failed_jobs(&mut mr, jobs).unwrap();
        assert_eq!(
            mr.failed_jobs,
            Some(vec![FailedCheck {
                name: "test (check)".into(),
                url: Some("https://gitlab.example.com/j/1".into()),
            }])
        );
        assert_eq!(parse_user(br#"{"id": 1, "username": "me"}"#).unwrap(), "me");
        assert_eq!(
            failed_jobs_url("https://gitlab.example.com", "a/b", 7),
            "https://gitlab.example.com/api/v4/projects/a%2Fb/pipelines/7/jobs?scope%5B%5D=failed&per_page=50"
        );

        apply_approvals(&mut mr, APPROVALS.as_bytes()).unwrap();
        assert_eq!(
            mr.approvals,
            Some(Approvals { approved_by: vec!["alice".into()], required: Some(2), left: Some(1) })
        );
        apply_approvals(&mut mr, APPROVALS_FREE.as_bytes()).unwrap();
        assert_eq!(
            mr.approvals,
            Some(Approvals { approved_by: vec![], required: None, left: None })
        );

        apply_discussions(&mut mr, DISCUSSIONS.as_bytes(), Some("")).unwrap();
        assert_eq!(mr.unresolved, Some(Unresolved { count: 2, more: false }));
        let notes = mr.notes.clone().unwrap();
        let ids: Vec<&str> = notes.iter().map(|note| note.id.as_str()).collect();
        assert_eq!(ids, ["note-1126", "note-1128", "note-1129", "note-1130", "note-1131"]);
        assert_eq!(notes[1].author, "bob");
        assert_eq!(notes[1].body, "Should this be cached?");
        assert_eq!(notes[1].place.as_deref(), Some("src/cache.rs:40"));
        assert_eq!(
            notes[1].url.as_deref(),
            Some("https://gitlab.example.com/group/sub/project/-/merge_requests/42#note_1128")
        );
        apply_discussions(&mut mr, DISCUSSIONS.as_bytes(), Some("2")).unwrap();
        assert_eq!(mr.unresolved, Some(Unresolved { count: 2, more: true }));
    }
}
