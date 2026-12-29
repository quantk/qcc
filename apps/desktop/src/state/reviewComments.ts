// What is said to the author of a change under review: how a comment stands, and where in the
// change it goes. The daemon keeps the comments with the review and has them written and sent.

import type { CodePlace, CommentTarget, DiffLine, QuotedLine, ReviewComment, Thread, ThreadId } from "../api/protocol.gen";
import { baseName } from "../util/format";
import type { ChangesState } from "./changes";
import type { Standing } from "./questionPlaces";
import { fileNow } from "./renames";
import { type QuestionState, questionState } from "./reviewQuestions";

type Commented = Pick<Thread, "review_comments">;

export function commentedFinding({ review_comments: comments }: Commented, finding: string): ReviewComment | undefined {
  return comments?.find(({ subject }) => subject.kind === "finding" && subject.finding.id === finding);
}

export function commentedQuestion({ review_comments: comments }: Commented, question: ThreadId): ReviewComment | undefined {
  return comments?.find(({ subject }) => subject.kind === "question" && subject.thread === question);
}

/** The user wants it said, or it is said. One put aside is as if there were none. */
export function isDecided(comment: Pick<ReviewComment, "wanted" | "state"> | undefined): boolean {
  return comment !== undefined && (comment.wanted || comment.state.kind !== "draft");
}

/** Wanted and not there yet, so something is still to be done with it. */
export function isOnMind(comment: ReviewComment | undefined): boolean {
  return isDecided(comment) && comment?.state.kind !== "sent";
}

/** The one that stands in a card: of a finding by its id, or of these questions. */
export function commentIn(review: Commented, finding: string | undefined, questions: readonly Thread[]): ReviewComment | undefined {
  const about = finding === undefined ? undefined : commentedFinding(review, finding);
  if (about) return about;
  const comments = questions.flatMap(({ id }) => commentedQuestion(review, id) ?? []);
  return comments.find(isDecided) ?? comments[0];
}

/** It left, or may have: it is not the user's to change or to take back. */
export const isOut = (comment: ReviewComment | undefined): boolean => comment !== undefined && comment.state.kind !== "draft";

export const isCommented = (review: Commented, finding: string): boolean => isDecided(commentedFinding(review, finding));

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
      if (standing.why === "outdated") return wholeFile("these lines are no longer in the change");
      return fresh ? lines(place.lines) : wholeFile("the change moved on, and its diff is too long to look for the lines");
  }
}

/** Whether the icon of a card can be pressed now, and what it says. */
export type CommentMark = { chosen: boolean; sent: boolean; blocked?: string };

const NOT_YET: Partial<Record<QuestionState, string>> = {
  working: "The agent is still answering: comment after that",
  waiting: "The agent waits for your answer: answer or stop it first",
  limited: "The agent goes on when the usage limit resets: comment after that",
};

/** `talk`: how the conversation stands that the text is written by. */
export function commentMark(comment: ReviewComment | undefined, talk: QuestionState | null): CommentMark {
  const kind = comment?.state.kind ?? "draft";
  if (kind === "sent") return { chosen: true, sent: true, blocked: "Sent to the author" };
  if (kind !== "draft") return { chosen: true, sent: false, blocked: "On its way to the author" };
  const chosen = isDecided(comment);
  return { chosen, sent: false, blocked: chosen || comment?.text || talk === null ? undefined : NOT_YET[talk] };
}
