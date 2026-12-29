// What is said to the author of a change under review: how a comment stands, and where in the
// change it goes. The daemon keeps the comments with the review and has them written and sent.

import type { CodePlace, CommentTarget, DiffLine, KeptDiscussions, QuotedLine, ReviewComment, ReviewState, Thread } from "../api/protocol.gen";
import { baseName } from "../util/format";
import type { ChangesState } from "./changes";
import type { Standing } from "./questionPlaces";
import { fileNow } from "./renames";
import { type QuestionState, questionState } from "./reviewQuestions";
import type { ReviewThread } from "./reviewThreads";

/** The user wants it said, or it is said. One put aside is as if there were none. */
export function isDecided(comment: Pick<ReviewComment, "wanted" | "state"> | undefined): boolean {
  return comment !== undefined && (comment.wanted || comment.state.kind !== "draft");
}

/** Wanted and not there yet, so something is still to be done with it. */
export function isOnMind(comment: ReviewComment | undefined): boolean {
  return isDecided(comment) && comment?.state.kind !== "sent";
}

/** The user began it by themselves, about lines or the change as a whole. */
export const isOwn = ({ subject }: Pick<ReviewComment, "subject">): boolean => subject.kind === "own";

/** An answer in a discussion begins empty: the user writes it, or has the agent do that. */
export const isAnswer = ({ subject }: ReviewComment): boolean => subject.kind === "discussion";

/** How far the agent is with the text; null when it is not asked for one. `failed`: it can be tried again. */
export function writingState(comment: ReviewComment, writer: Thread | undefined): QuestionState | null {
  if (!comment.writing) return null;
  if (comment.problem) return "failed";
  const state = writer && questionState(writer);
  // Its turn is over, and the daemon is about to take the text.
  return state && ["waiting", "limited", "failed"].includes(state) ? state : "working";
}

/** The comment asks for the user: its card stays unfolded until they fold it. */
export function needsUser(comment: ReviewComment | undefined): boolean {
  if (!comment || !isOnMind(comment)) return false;
  return Boolean(comment.writing || comment.problem) || comment.state.kind !== "draft";
}

export type Destination = {
  /** Null while the lines are looked for in the change. */
  target: CommentTarget | null;
  /** Where it goes if that is not the lines it is about, and why, in a sentence. */
  note?: string;
};

const FINDING_OUT: Destination = { target: null, note: "Looking for its lines in the change…" };

const lineOf = ({ old, new: now }: QuotedLine): DiffLine => ({ ...(old == null ? {} : { old }), ...(now == null ? {} : { new: now }) });

/**
 * Where a comment about this place goes in the change as it is now. `fresh`: the numbers in
 * `place` are those of the commit under review.
 */
export function destinationOf(props: {
  /** As the user knows the change: `!3`. */
  label: string;
  state: ChangesState;
  place: CodePlace | null | undefined;
  /** The change leaves that file alone. */
  outside: boolean;
  standing: Standing;
  fresh: boolean;
  comment: ReviewComment;
}): Destination {
  const { label, state, place, outside, standing, fresh, comment } = props;
  if (comment.subject.kind === "discussion") return { target: { kind: "discussion", discussion: comment.subject.discussion } };
  const whole = (why?: string): Destination => {
    const unnamed = place && !comment.text?.includes(baseName(place.path)) ? `, and the text does not name ${place.path}` : "";
    return { target: { kind: "change" }, note: `Goes to ${label} as a whole${why ? `: ${why}` : ""}${unnamed}` };
  };
  if (comment.problem?.kind === "misplaced") return whole("the lines were not accepted");
  if (!place) return whole();
  if (outside) return whole("the change leaves this file alone");
  if (!state.changes) return FINDING_OUT;
  const file = fileNow(state.changes.files, place);
  if (!file) return whole("the file is no longer in the change");
  const at = { path: file.path, ...(file.old_path ? { old_path: file.old_path } : {}) };
  const lines = (quoted: readonly QuotedLine[]): Destination => {
    const [first, last] = [quoted[0], quoted.at(-1)];
    return first && last ? { target: { kind: "lines", ...at, first: lineOf(first), last: lineOf(last) } } : wholeFile("it is about no lines of it");
  };
  const wholeFile = (why: string): Destination => ({ target: { kind: "file", ...at }, note: `Goes to the file as a whole: ${why}` });
  switch (standing.at) {
    case "lines":
      return lines(standing.lines);
    case "unread":
    case "folded":
      return FINDING_OUT;
    case "lead":
      return wholeFile("its lines cannot be shown");
    case "head":
      if (standing.why === "moved") return wholeFile("the change only moves it");
      if (standing.why === "outdated" || standing.why === "newer") return wholeFile("these lines are no longer in the change");
      return fresh ? lines(place.lines) : wholeFile("the change moved on, and its diff is too long to look for the lines");
  }
}

/** What the icon of a card does, whether it can be pressed now, and what it says. */
export type CommentMark = {
  /** `Comment to the author`, or `Reply in GitLab`. */
  label: string;
  /** There is a draft the user wants. */
  chosen: boolean;
  blocked?: string;
};

const NOT_YET: Partial<Record<QuestionState, string>> = {
  working: "The agent is still answering: comment after that",
  waiting: "The agent waits for your answer: answer or stop it first",
  limited: "The agent goes on when the usage limit resets: comment after that",
};

/** Why nothing can be said to the author of the change now, in a sentence. */
export function commentsBlocked(props: {
  /** `!3`. */
  label: string;
  service: string;
  /** The plugin that would send it is there. */
  source: boolean;
  /** As the service last said, or as the review was left. */
  state: ReviewState | undefined;
  kept: Pick<KeptDiscussions, "comments_blocked">;
}): string | undefined {
  const { label, service, source, state, kept } = props;
  if (!source) return `The plugin for ${service} is not running, so nothing can be sent`;
  if (state && state !== "open") return `${label} is ${state}: there is nobody to send comments to`;
  return kept.comments_blocked ?? undefined;
}

/**
 * `known`: the comment there is or was; `talk`: how the conversation stands that the agent
 * writes one by; `never`: why none can be begun at all.
 */
export function commentMark(
  { drafts, sent, discussion }: Pick<ReviewThread, "drafts" | "sent" | "discussion">,
  service: string,
  known: ReviewComment | undefined,
  talk: QuestionState | null,
  never?: string,
): CommentMark {
  const label = discussion ? `Reply in ${service}` : "Comment to the author";
  if (drafts.some(({ state }) => state.kind !== "draft")) return { label, chosen: true, blocked: "On its way to the author" };
  if (drafts.length > 0) return { label, chosen: true };
  if (discussion) return { label, chosen: false, ...(discussion.discussion.may_reply ? {} : { blocked: `${service} takes no answer here from you` }) };
  if (sent.length > 0) return { label, chosen: false, blocked: "Sent to the author" };
  const why = never ?? (known?.text || talk === null ? undefined : NOT_YET[talk]);
  return { label, chosen: false, ...(why ? { blocked: why } : {}) };
}
