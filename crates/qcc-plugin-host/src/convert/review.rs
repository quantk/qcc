//! Changes to review on code hosts.

use qcc_domain::{
    ApprovalOutcome, BegunComment, CommentOutcome, CommentTarget, DiffLine, DiscussionNote,
    DiscussionPlace, DiscussionResolution, EnvironmentFetch, PostedComment, ReviewAnswers,
    ReviewApproval, ReviewApprovals, ReviewChecks, ReviewDetail, ReviewDiscussion,
    ReviewDiscussions, ReviewFile, ReviewList, ReviewProblem, ReviewProblemKind, ReviewScope,
    ReviewServer, ReviewStanding, ReviewState, ReviewSummary, ReviewVerdict, SubmissionOutcome,
    Submitted, SubmittedComment,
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
        ReviewRequest::Comment { id, head, text, target } => {
            let target = comment_target(target);
            wit::ReviewRequest::Comment(wit::NewReviewComment { id, head, text, target })
        }
        ReviewRequest::FindComment { id, text, since, known } => {
            wit::ReviewRequest::FindComment(wit::LostReviewComment { id, text, since, known })
        }
        ReviewRequest::Begun { id } => wit::ReviewRequest::Begun(id),
        ReviewRequest::Submit { id, head, comments, begun, approve } => {
            let submitted = |comment: SubmittedComment| wit::SubmittedComment {
                text: comment.text,
                target: comment_target(comment.target),
            };
            let seen = |comment: BegunComment| wit::BegunComment {
                id: comment.id,
                text: comment.text,
                path: comment.path,
                line: comment.line,
                note: comment.note,
            };
            wit::ReviewRequest::Submit(wit::ReviewSubmission {
                id,
                head,
                comments: comments.into_iter().map(submitted).collect(),
                begun: begun.into_iter().map(seen).collect(),
                approve,
            })
        }
        ReviewRequest::Approval { id } => wit::ReviewRequest::Approval(id),
        ReviewRequest::Approve { id, head } => {
            wit::ReviewRequest::Approve(wit::ReviewApprove { id, head })
        }
        ReviewRequest::TakeBackApproval { id } => wit::ReviewRequest::TakeBackApproval(id),
        ReviewRequest::Discussions { id } => wit::ReviewRequest::Discussions(id),
        ReviewRequest::Resolve { id, discussion, resolved } => {
            wit::ReviewRequest::Resolve(wit::ResolveDiscussion { id, discussion, resolved })
        }
        ReviewRequest::LinesUrl { id, commit, path, first, last } => {
            wit::ReviewRequest::LinesUrl(wit::ReviewLines { id, commit, path, first, last })
        }
    }
}

fn comment_target(target: CommentTarget) -> wit::CommentTarget {
    let line = |DiffLine { old, new }| wit::DiffLine { old, new };
    match target {
        CommentTarget::Lines { path, old_path, first, last } => {
            let (first, last) = (line(first), line(last));
            wit::CommentTarget::Lines(wit::CommentLines { path, old_path, first, last })
        }
        CommentTarget::File { path, old_path } => {
            wit::CommentTarget::File(wit::CommentFile { path, old_path })
        }
        CommentTarget::Change => wit::CommentTarget::Change,
        CommentTarget::Discussion { discussion } => wit::CommentTarget::Discussion(discussion),
    }
}

pub(super) fn comment_outcome(outcome: wit::CommentOutcome) -> CommentOutcome {
    match outcome {
        wit::CommentOutcome::Posted(comment) => CommentOutcome::Posted(posted(comment)),
        wit::CommentOutcome::Behind => CommentOutcome::Behind,
        wit::CommentOutcome::Over(now) => CommentOutcome::Over(state(now)),
        wit::CommentOutcome::Misplaced(message) => CommentOutcome::Misplaced(message),
        wit::CommentOutcome::Unsure(message) => CommentOutcome::Unsure(message),
        wit::CommentOutcome::Refused(message) => CommentOutcome::Refused(message),
        wit::CommentOutcome::Held => CommentOutcome::Held,
    }
}

pub(super) fn begun(comment: wit::BegunComment) -> BegunComment {
    BegunComment {
        id: comment.id,
        text: comment.text,
        path: comment.path,
        line: comment.line,
        note: comment.note,
    }
}

pub(super) fn submission_outcome(outcome: wit::SubmissionOutcome) -> SubmissionOutcome {
    match outcome {
        wit::SubmissionOutcome::Behind => SubmissionOutcome::Behind,
        wit::SubmissionOutcome::Over(now) => SubmissionOutcome::Over(state(now)),
        wit::SubmissionOutcome::BegunChanged => SubmissionOutcome::BegunChanged,
        wit::SubmissionOutcome::Sent(sent) => SubmissionOutcome::Sent(Submitted {
            comments: sent.comments.into_iter().map(comment_outcome).collect(),
            begun_left: sent.begun_left,
            approval: sent.approval.map(approval_outcome),
        }),
    }
}

pub(super) fn approval_outcome(outcome: wit::ApprovalOutcome) -> ApprovalOutcome {
    match outcome {
        wit::ApprovalOutcome::Done => ApprovalOutcome::Done,
        wit::ApprovalOutcome::Behind => ApprovalOutcome::Behind,
        wit::ApprovalOutcome::Refused(message) => ApprovalOutcome::Refused { message },
        wit::ApprovalOutcome::Unsure(message) => ApprovalOutcome::Unsure { message },
    }
}

pub(super) fn approval(approval: wit::ReviewApproval) -> ReviewApproval {
    ReviewApproval {
        head: approval.head,
        state: state(approval.state),
        by_me: approval.by_me,
        blocked: approval.blocked,
        given: approval.given,
        required: approval.required,
        auto_merge: approval.auto_merge,
    }
}

pub(super) fn posted(comment: wit::PostedComment) -> PostedComment {
    PostedComment { id: comment.id, url: comment.url, discussion: comment.discussion }
}

pub(super) fn discussions(found: wit::ReviewDiscussions) -> ReviewDiscussions {
    ReviewDiscussions {
        head: found.head,
        // One without a note says nothing.
        discussions: found
            .discussions
            .into_iter()
            .filter(|discussion| !discussion.notes.is_empty())
            .map(discussion)
            .collect(),
        cut: found.cut,
        comments_blocked: found.comments_blocked.filter(|why| !why.trim().is_empty()),
    }
}

pub(super) fn discussion(discussion: wit::ReviewDiscussion) -> ReviewDiscussion {
    let line = |wit::DiffLine { old, new }| DiffLine { old, new };
    let note = |note: wit::DiscussionNote| DiscussionNote {
        id: note.id,
        author: note.author,
        mine: note.mine,
        text: note.text,
        at: note.at,
        url: note.url,
    };
    ReviewDiscussion {
        id: discussion.id,
        notes: discussion.notes.into_iter().map(note).collect(),
        place: discussion.place.map(|place| DiscussionPlace {
            path: place.path,
            old_path: place.old_path,
            lines: place.lines.map(|(first, last)| (line(first), line(last))),
            head: place.head,
        }),
        resolution: discussion.resolution.map(|resolution| DiscussionResolution {
            resolved: resolution.resolved,
            by: resolution.by,
            at: resolution.at,
        }),
        may_resolve: discussion.may_resolve,
        may_reply: discussion.may_reply,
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
        discussed: summary.discussed,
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
