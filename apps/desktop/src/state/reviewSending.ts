// The comments of a review sent together: which can go, what is left without a word, and what
// came of the latest try. The daemon keeps the comments and the try with the review.

import type { CommentTarget, Finding, ReviewComment, Thread } from "../api/protocol.gen";
import { plural } from "../util/format";
import { type Talks } from "./findingTalks";
import { dismissedFindings, leftFindings } from "./prereview";
import { isDecided, writingState } from "./reviewComments";
import type { AppState } from "./store";

export type Outgoing = {
  /** Can go as they are. */
  ready: readonly ReviewComment[];
  /** Wanted too, but the agent is at them or wrote nothing. */
  unwritten: readonly ReviewComment[];
};

const NONE: Outgoing = { ready: [], unwritten: [] };

export function outgoing({ review_comments: comments }: Pick<Thread, "review_comments">, threads: AppState["threads"]): Outgoing {
  const drafts = comments?.filter((comment) => isDecided(comment) && comment.state.kind === "draft") ?? [];
  if (drafts.length === 0) return NONE;
  const isReady = (comment: ReviewComment) => {
    const writing = writingState(comment, comment.writer ? threads[comment.writer] : undefined);
    return Boolean(comment.text) && (writing === null || writing === "failed");
  };
  return { ready: drafts.filter(isReady), unwritten: drafts.filter((comment) => !isReady(comment)) };
}

/** Findings the user neither decided about nor asked about. */
export function unseenFindings(thread: Thread, talks: Talks): readonly Finding[] {
  return leftFindings(thread).filter(({ id }) => !talks.has(id));
}

/** `2 findings not looked at, 3 skipped`, or null when there is neither. */
export function unsaidLine(thread: Thread, talks: Talks): string | null {
  const [unseen, skipped] = [unseenFindings(thread, talks).length, dismissedFindings(thread.prereview).length];
  if (unseen === 0) return skipped === 0 ? null : `${plural(skipped, "finding")} skipped`;
  return `${unseenWords(unseen)}${skipped === 0 ? "" : `, ${skipped} skipped`}`;
}

export const unseenWords = (count: number): string => `${plural(count, "finding")} not looked at`;

/** What the button is going to do, in full. */
export const sendLabel = (count: number, approve: boolean): string => `Send ${plural(count, "comment")}${approve ? " and approve" : ""}`;

/** Where a comment goes: `src/a.ts:31`. */
export function targetLabel(target: CommentTarget, change: string): string {
  switch (target.kind) {
    case "change":
      return `${change} as a whole`;
    case "file":
      return target.path;
    case "lines": {
      const [first, last] = [target.first.new ?? target.first.old, target.last.new ?? target.last.old];
      return `${target.path}:${first === last ? last : `${first}-${last}`}`;
    }
  }
}

export type SendingNews = {
  text: string;
  tone: "error" | "warning";
  /** The change has newer commits: the review is to be brought to them. */
  update?: boolean;
};

/** Every comment of the latest try has arrived, and there are others to send now. */
export function isPast({ review_submission: submission, review_comments: all }: Thread, ready: readonly ReviewComment[]): boolean {
  if (submission?.state.kind !== "done" || ready.length === 0) return false;
  return submission.comments.every((id) => all?.find((comment) => comment.id === id)?.state.kind === "sent");
}

/**
 * What of the latest try did not come out as the user wanted, or empty when all did. `approved`:
 * they approve of the change now, however that came.
 */
export function sendingNews(thread: Thread, names: { label: string; service: string }, approved: boolean): readonly SendingNews[] {
  const { review_submission: submission, review_comments: all } = thread;
  const { label, service } = names;
  if (!submission || submission.state.kind === "sending") return [];
  if (submission.state.kind === "stopped") {
    const { kind, message } = submission.state.problem;
    const update = kind === "behind" || kind === "over";
    return [{ text: message, tone: kind === "unsent" ? "error" : "warning", update }];
  }
  const { begun_left: begunLeft = 0, approval } = submission.state;
  const comments = submission.comments.flatMap((id) => all?.find((comment) => comment.id === id) ?? []);
  const inState = (...kinds: string[]) => comments.filter(({ state }) => kinds.includes(state.kind));
  const [sent, unsure, left] = [inState("sent"), inState("unsure", "sending"), inState("draft")];
  const news: SendingNews[] = [];
  if (left.length > 0) {
    const how = sent.length > 0 ? `${sent.length} of ${plural(comments.length, "comment")} ${sent.length === 1 ? "was" : "were"} sent` : "No comment was sent";
    const stay = left.length === 1 ? "The other one is still a draft" : `The other ${left.length} are still drafts`;
    news.push({ text: sent.length > 0 ? `${how}. ${stay}.` : `${how}: they are all still drafts.`, tone: "error" });
  }
  if (unsure.length > 0) {
    const [what, them] = unsure.length === 1 ? ["A comment", "it"] : [`${unsure.length} comments`, "them"];
    news.push({ text: `${what} may not have arrived. qcc looks for ${them} in ${label} and does not send ${them} twice.`, tone: "warning" });
  }
  if (begunLeft > 0) news.push({ text: `${plural(begunLeft, "draft")} from the ${service} site stayed there.`, tone: "warning" });
  if (!submission.approve || approved || approval?.kind === "done") return news;
  const but = news.length > 0 ? "" : `The ${sent.length + (submission.begun ?? 0) === 1 ? "comment was" : "comments were"} sent, but `;
  switch (approval?.kind) {
    case undefined:
      return [...news, { text: `${label} is not approved: that waits until every comment has arrived.`, tone: "warning" }];
    case "behind":
      return [...news, { text: `${but}${label} is not approved: it has newer commits than the one you looked at.`, tone: "warning", update: true }];
    case "refused":
      return [...news, { text: `${but}${label} is not approved: ${approval.message}`, tone: "error" }];
    case "unsure":
      return [...news, { text: `${but}it is not known whether ${label} is approved: ${approval.message}`, tone: "warning" }];
  }
}
