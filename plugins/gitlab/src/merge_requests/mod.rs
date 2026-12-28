//! The "Merge requests" panel: the merge requests of the thread's branch, with
//! their pipeline, approvals and open discussions.
//!
//! One look is the list of the branch's merge requests, then, for each of the
//! first open ones, the merge request itself (the list leaves out its head
//! pipeline), its approvals and its discussions. For a watched thread a look also
//! asks for the token's user and, when the head pipeline failed, its failed jobs.

pub mod api;
mod panel;

use qcc_forge::tracker::header;
use qcc_forge::{Ask, Checks, Forge, Notice, Snapshot, Source, Target};
use qcc_plugin_sdk::types::HttpReply;
use qcc_plugin_sdk::ui::Node;

pub use api::MergeRequest;

use crate::client::{self, FORGE};

pub const VIEW: &str = "merge-requests";

#[derive(Clone, Copy)]
pub enum Step {
    List,
    Detail(u64),
    Approvals(u64),
    Discussions(u64),
    FailedJobs(u64),
    Viewer,
}

pub struct MergeRequests;

impl Source for MergeRequests {
    type Item = MergeRequest;
    type Step = Step;

    fn forge(&self) -> &'static Forge {
        &FORGE
    }

    fn view(&self) -> &'static str {
        VIEW
    }

    fn plural(&self) -> &'static str {
        "merge requests"
    }

    fn singular(&self) -> &'static str {
        "merge request"
    }

    fn auth(&self, token: &str) -> Vec<(String, String)> {
        client::auth(token)
    }

    fn first(&self, target: &Target) -> Result<Ask<Step>, Notice> {
        let url = api::list_url(&target.instance.url, &target.project, &target.branch);
        Ok(Ask::get(Step::List, url))
    }

    fn answer(
        &self,
        target: &Target,
        step: Step,
        reply: &HttpReply,
        items: &mut Vec<MergeRequest>,
    ) -> Result<Vec<Ask<Step>>, Notice> {
        let base = &target.instance.url;
        let project = &target.project;
        let iid = match step {
            Step::List => {
                *items = api::parse_list(&reply.body).map_err(Notice::problem)?;
                let open = items.iter().filter(|r| r.state.is_open()).take(api::MAX_DETAILED);
                let viewer = target.watch.then(|| Ask::get(Step::Viewer, api::user_url(base)));
                return Ok(viewer
                    .into_iter()
                    .chain(open.flat_map(|r| {
                        [
                            Ask::get(Step::Detail(r.iid), api::detail_url(base, project, r.iid)),
                            Ask::get(
                                Step::Approvals(r.iid),
                                api::approvals_url(base, project, r.iid),
                            ),
                            Ask::get(
                                Step::Discussions(r.iid),
                                api::discussions_url(base, project, r.iid),
                            ),
                        ]
                    }))
                    .collect());
            }
            Step::Viewer => {
                let viewer = api::parse_user(&reply.body).map_err(Notice::problem)?;
                for request in items.iter_mut() {
                    request.viewer = Some(viewer.clone());
                }
                return Ok(Vec::new());
            }
            Step::Detail(iid)
            | Step::Approvals(iid)
            | Step::Discussions(iid)
            | Step::FailedJobs(iid) => iid,
        };
        let Some(request) = items.iter_mut().find(|r| r.iid == iid) else {
            return Ok(Vec::new());
        };
        let applied = match step {
            Step::Detail(_) => api::apply_detail(request, &reply.body),
            Step::Approvals(_) => api::apply_approvals(request, &reply.body),
            Step::FailedJobs(_) => api::apply_failed_jobs(request, &reply.body),
            _ => {
                api::apply_discussions(request, &reply.body, header(&reply.headers, "x-next-page"))
            }
        };
        applied.map_err(|error| Notice::problem(format!("!{iid}: {error}")))?;
        let failed_pipeline = match (&request.pipeline, request.pipeline_id) {
            (Some(status), Some(pipeline)) if status == "failed" => Some(pipeline),
            _ => None,
        };
        Ok(match (step, failed_pipeline) {
            (Step::Detail(_), Some(pipeline)) if target.watch => {
                vec![Ask::get(Step::FailedJobs(iid), api::failed_jobs_url(base, project, pipeline))]
            }
            _ => Vec::new(),
        })
    }

    fn error_message(&self, reply: &HttpReply) -> String {
        client::error_message(reply.status, &reply.body)
    }

    fn render_item(&self, item: &MergeRequest) -> Node {
        panel::merge_request(item)
    }

    fn snapshot(&self, item: &MergeRequest) -> Option<Snapshot> {
        Some(snapshot(item))
    }
}

fn snapshot(mr: &MergeRequest) -> Snapshot {
    let checks = match (&mr.head, mr.detailed) {
        (Some(head), true) => match mr.pipeline.as_deref() {
            Some("failed") => Checks::Failed {
                head: head.clone(),
                failed: mr.failed_jobs.clone().unwrap_or_default(),
                url: mr.pipeline_url.clone(),
            },
            Some("success") => Checks::Passed { head: head.clone() },
            _ => Checks::Pending { head: head.clone() },
        },
        _ => Checks::Unknown,
    };
    // Without the viewer the agent's own replies would read as news.
    let remarks = match (&mr.notes, &mr.viewer) {
        (Some(notes), Some(viewer)) => Some(
            notes
                .iter()
                .cloned()
                .map(|mut note| {
                    note.mine = note.author.eq_ignore_ascii_case(viewer);
                    note
                })
                .collect(),
        ),
        _ => None,
    };
    Snapshot {
        number: mr.iid,
        label: format!("!{}", mr.iid),
        title: mr.title.clone(),
        url: mr.web_url.clone(),
        open: mr.state.is_open(),
        state: mr.state.label().to_owned(),
        base_branch: mr.target_branch.clone(),
        checks,
        conflict: mr
            .detailed
            .then(|| mr.has_conflicts || mr.merge_status.as_deref() == Some("conflict")),
        remarks,
    }
}

#[cfg(test)]
mod tests {
    use qcc_forge::FailedCheck;

    use super::*;

    #[test]
    fn a_watched_look_has_what_the_watch_tells() {
        let list = include_bytes!("../../tests/fixtures/merge_requests.json");
        let mut mr = api::parse_list(list).unwrap().remove(0);
        let before = snapshot(&mr);
        assert_eq!(before.checks, Checks::Unknown, "the list alone");
        assert_eq!(before.conflict, None);
        assert_eq!(before.remarks, None);

        api::apply_detail(&mut mr, include_bytes!("../../tests/fixtures/merge_request.json"))
            .unwrap();
        api::apply_discussions(
            &mut mr,
            include_bytes!("../../tests/fixtures/discussions.json"),
            None,
        )
        .unwrap();
        assert_eq!(snapshot(&mr).remarks, None, "no viewer yet");
        mr.viewer = Some("Alice".into());
        mr.failed_jobs = Some(vec![FailedCheck { name: "test".into(), url: None }]);
        let after = snapshot(&mr);
        assert_eq!(after.label, "!42");
        assert_eq!(after.conflict, Some(false));
        assert_eq!(
            after.checks,
            Checks::Failed {
                head: "9a1b2c3".into(),
                failed: vec![FailedCheck { name: "test".into(), url: None }],
                url: Some("https://gitlab.example.com/group/sub/project/-/pipelines/77120".into()),
            }
        );
        let mine: Vec<(&str, bool)> =
            after.remarks.as_ref().unwrap().iter().map(|r| (r.author.as_str(), r.mine)).collect();
        assert_eq!(
            mine,
            [("bob", false), ("bob", false), ("alice", true), ("bob", false), ("carol", false)]
        );
    }
}
