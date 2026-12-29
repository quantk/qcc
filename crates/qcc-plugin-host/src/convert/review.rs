//! Changes to review on code hosts.

use qcc_domain::{
    EnvironmentFetch, ReviewAnswers, ReviewApprovals, ReviewChecks, ReviewDetail, ReviewFile,
    ReviewList, ReviewProblem, ReviewProblemKind, ReviewScope, ReviewServer, ReviewStanding,
    ReviewState, ReviewSummary, ReviewVerdict,
};

use super::change_kind;
use crate::api::ReviewRequest;
use crate::bindings::wit;

pub(super) fn request(request: ReviewRequest) -> wit::ReviewRequest {
    match request {
        ReviewRequest::List { scope, fresh } => wit::ReviewRequest::List(wit::ReviewQuery {
            scope: match scope {
                ReviewScope::InvolvingMe => wit::ReviewScope::InvolvingMe,
                ReviewScope::InRepositories(keys) => wit::ReviewScope::InRepositories(keys),
            },
            fresh,
        }),
        ReviewRequest::Get { id } => wit::ReviewRequest::Get(id),
        ReviewRequest::Find { url } => wit::ReviewRequest::Find(url),
        ReviewRequest::States { ids } => wit::ReviewRequest::States(ids),
    }
}

pub(super) fn list(list: wit::ReviewList) -> ReviewList {
    ReviewList {
        servers: list.servers.into_iter().map(server).collect(),
        reviews: list.reviews.into_iter().map(summary).collect(),
    }
}

fn server(server: wit::ReviewServer) -> ReviewServer {
    ReviewServer {
        url: server.url,
        name: server.name,
        problem: server.problem.map(|problem| ReviewProblem {
            kind: match problem.kind {
                wit::ReviewProblemKind::Setup => ReviewProblemKind::Setup,
                wit::ReviewProblemKind::Trouble => ReviewProblemKind::Trouble,
            },
            message: problem.message,
        }),
        note: server.note,
    }
}

fn summary(summary: wit::ReviewSummary) -> ReviewSummary {
    ReviewSummary {
        id: summary.id,
        server: summary.server,
        label: summary.label,
        title: summary.title,
        url: summary.url,
        repository: summary.repository,
        author: summary.author,
        draft: summary.draft,
        standing: match summary.standing {
            wit::ReviewStanding::WaitingForMe => ReviewStanding::WaitingForMe,
            wit::ReviewStanding::ChangedSinceReview => ReviewStanding::ChangedSinceReview,
            wit::ReviewStanding::WaitingForAuthor => ReviewStanding::WaitingForAuthor,
            wit::ReviewStanding::Mine => ReviewStanding::Mine,
            wit::ReviewStanding::Other => ReviewStanding::Other,
        },
        asked_at: summary.asked_at,
        updated_at: summary.updated_at,
        checks: summary.checks.map(|checks| match checks {
            wit::ReviewChecks::Running => ReviewChecks::Running,
            wit::ReviewChecks::Passed => ReviewChecks::Passed,
            wit::ReviewChecks::Failed => ReviewChecks::Failed,
            wit::ReviewChecks::Stopped => ReviewChecks::Stopped,
        }),
        approvals: summary.approvals.map(|approvals| ReviewApprovals {
            given: approvals.given,
            required: approvals.required,
            enough: approvals.enough,
            by_me: approvals.by_me,
        }),
        additions: summary.additions,
        deletions: summary.deletions,
        new_commits: summary.new_commits,
        answers: summary
            .answers
            .map(|answers| ReviewAnswers { answered: answers.answered, total: answers.total }),
        verdict: summary.verdict.map(|verdict| match verdict {
            wit::ReviewVerdict::Approved => ReviewVerdict::Approved,
            wit::ReviewVerdict::ChangesRequested => ReviewVerdict::ChangesRequested,
            wit::ReviewVerdict::Commented => ReviewVerdict::Commented,
        }),
    }
}

pub(super) fn state(state: wit::ReviewState) -> ReviewState {
    match state {
        wit::ReviewState::Open => ReviewState::Open,
        wit::ReviewState::Merged => ReviewState::Merged,
        wit::ReviewState::Closed => ReviewState::Closed,
    }
}

pub(super) fn detail(detail: wit::ReviewDetail) -> ReviewDetail {
    ReviewDetail {
        summary: summary(detail.summary),
        description: detail.description,
        source_branch: detail.source_branch,
        target_branch: detail.target_branch,
        head: detail.head,
        state: state(detail.state),
        conflicts: detail.conflicts,
        open_discussions: detail.open_discussions,
        files: detail
            .files
            .into_iter()
            .map(|file| ReviewFile {
                path: file.path,
                old_path: file.old_path,
                kind: change_kind(file.kind),
                additions: file.additions,
                deletions: file.deletions,
            })
            .collect(),
        files_cut: detail.files_cut,
        fetch: EnvironmentFetch {
            remotes: detail.fetch.remotes,
            head_ref: detail.fetch.head_ref,
            base_ref: detail.fetch.base_ref,
            commit: detail.fetch.commit,
            rename_similarity: detail.fetch.rename_similarity,
        },
        addresses: detail.addresses,
        http_server: detail.http_server,
    }
}

pub(super) fn fetch_to_wit(fetch: EnvironmentFetch) -> wit::EnvironmentFetch {
    wit::EnvironmentFetch {
        remotes: fetch.remotes,
        head_ref: fetch.head_ref,
        base_ref: fetch.base_ref,
        commit: fetch.commit,
        rename_similarity: fetch.rename_similarity,
    }
}
