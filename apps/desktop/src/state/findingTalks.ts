// What the user asks about a finding of the pre-review is one conversation, and it stands in the
// card of that finding. Here is which findings are shown for it, and what is left to stand alone.

import type { AskedFinding, Finding, Thread } from "../api/protocol.gen";
import { filterOf, passes } from "./findingFilter";
import { isDismissed, isElsewhere } from "./prereview";
import { commentedFinding, isDecided, isOnMind } from "./reviewComments";
import { type QuestionState, mostPressing, questionState } from "./reviewQuestions";

/** The questions about each finding, by its id, in the order they were asked. */
export type Talks = ReadonlyMap<string, readonly Thread[]>;

const NONE: readonly Thread[] = [];

export function talksOf(questions: readonly Thread[]): Talks {
  const talks = new Map<string, Thread[]>();
  for (const question of questions) {
    const about = question.question?.finding?.id;
    if (about === undefined) continue;
    const talk = talks.get(about);
    if (talk) talk.push(question);
    else talks.set(about, [question]);
  }
  return talks;
}

/** How a conversation stands, which may be several questions asked apart; null when there is none. */
export function talkState(questions: readonly Thread[]): QuestionState | null {
  return mostPressing(questions.map(questionState));
}

/** The question a mark leads to: the one the state is told by. */
export function pressingQuestion(questions: readonly Thread[]): Thread | undefined {
  const state = talkState(questions);
  return questions.findLast((question) => questionState(question) === state);
}

/** The agent is at it, or goes on by itself or once the user answers: nothing to be done with yet. */
export const isLive = (state: QuestionState | null): boolean => state === "working" || state === "waiting" || state === "limited";

/** The questions to change for all of these to be closed, or open again. An agent at work is let finish. */
export function toClose(questions: readonly Thread[], done: boolean): Thread[] {
  return questions.filter((question) => (question.question?.done ?? false) !== done && !(done && isLive(questionState(question))));
}

/** That the user has nothing to tell the author about a finding, or about what they asked. */
export type SkipMark = {
  skipped: boolean;
  /** Why it cannot be skipped now. */
  blocked?: string;
};

const NOT_YET: Partial<Record<QuestionState, string>> = {
  working: "The agent is still answering: skip it after that",
  waiting: "The agent waits for your answer: answer or stop it first",
  limited: "The agent goes on when the usage limit resets: skip it after that",
};

/** `skipped`: of a finding, which has that by itself; a question alone is skipped once it is closed. */
export function skipMark(questions: readonly Thread[], skipped = talkState(questions) === "done"): SkipMark {
  const state = talkState(questions);
  return { skipped, blocked: skipped || state === null ? undefined : NOT_YET[state] };
}

/** Whether a card is unfolded before the user folds or unfolds it: nobody looks for an answer in a line. */
export function opensByItself(state: QuestionState | null): boolean {
  return state !== null && state !== "done";
}

/** What the user folded or unfolded, with the last answer there was then. */
export type Fold = { opened: boolean; answeredAt: number };

export function foldOf(questions: readonly Thread[], opened: boolean): Fold {
  return { opened, answeredAt: Math.max(0, ...questions.map((question) => question.last_turn_at ?? 0)) };
}

/** The answer came to a card that is folded, so nobody has read it. */
export function hasNews(questions: readonly Thread[], fold: Fold | undefined): boolean {
  return fold !== undefined && !fold.opened && talkState(questions) === "answered" && foldOf(questions, false).answeredAt > fold.answeredAt;
}

/** What a review keeps of the findings and of what is said about them. */
export type Said = Pick<Thread, "prereview" | "review_comments">;

/** Whether the finding is shown where it belongs. `peeked`: it was gone to, whatever else holds. */
export function isShown(review: Said, finding: Finding, talks: Talks, peeked: string | null): boolean {
  const { prereview } = review;
  if (finding.id === peeked) return true;
  if (passes(filterOf(prereview), finding)) return true;
  // What was asked about, or is to be sent, is not lost with its level; what was skipped goes with it.
  if (isOnMind(commentedFinding(review, finding.id))) return true;
  const state = talkState(talks.get(finding.id) ?? NONE);
  return isDismissed(prereview, finding.id) ? opensByItself(state) : state !== null;
}

/** The findings under lines of the diff now. */
export function shownInDiff(review: Said, talks: Talks, peeked: string | null): Finding[] {
  const findings = review.prereview?.report?.findings ?? [];
  return findings.filter((finding) => !isElsewhere(finding) && isShown(review, finding, talks, peeked));
}

export type Noted =
  /** `gone`: the pre-review no longer has it, and what is left is the comment on it. */
  | { kind: "finding"; id: string; finding: Finding; questions: readonly Thread[]; gone?: boolean }
  /** About lines or the whole change; or, with `gone`, about a finding the pre-review no longer has. */
  | { kind: "question"; id: string; questions: readonly Thread[]; gone?: AskedFinding }
  | { kind: "draft"; id: string };

/** The field for a question about lines, among the notes. */
export const DRAFT = "draft";

/**
 * What stands in the diff, in order: each finding with the conversation about it, the other
 * questions, comments on findings that are no more, then the field when it is open. What is
 * about a finding that is not shown, or that stands on the Pre-review screen, is not here.
 */
export function arrangeNotes(props: {
  review: Said;
  questions: readonly Thread[];
  peeked: string | null;
  asking: boolean;
}): Noted[] {
  const { review, questions, peeked, asking } = props;
  const { prereview } = review;
  const talks = talksOf(questions);
  const reported = new Set(prereview?.report?.findings?.map(({ id }) => id));
  const notes: Noted[] = shownInDiff(review, talks, peeked).map((finding) => ({
    kind: "finding",
    id: finding.id,
    finding,
    questions: talks.get(finding.id) ?? NONE,
  }));
  for (const question of questions) {
    const gone = question.question?.finding;
    if (!gone) {
      notes.push({ kind: "question", id: question.id, questions: [question] });
      continue;
    }
    const talk = talks.get(gone.id) ?? NONE;
    if (reported.has(gone.id) || talk[0] !== question) continue;
    const commented = isDecided(commentedFinding(review, gone.id));
    const putAside = !commented && isDismissed(prereview, gone.id) && talkState(talk) === "done" && gone.id !== peeked;
    if (!putAside) notes.push({ kind: "question", id: question.id, questions: talk, gone });
  }
  for (const { subject, ...comment } of review.review_comments ?? []) {
    if (subject.kind !== "finding") continue;
    const { finding } = subject;
    if (reported.has(finding.id) || talks.has(finding.id)) continue;
    if (isDecided(comment) || finding.id === peeked) notes.push({ kind: "finding", id: finding.id, finding, questions: NONE, gone: true });
  }
  if (asking) notes.push({ kind: "draft", id: DRAFT });
  return notes;
}
