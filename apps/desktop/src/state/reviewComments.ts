// What is said to the author of a change under review: how a comment stands, and where in the
// change it goes. The daemon keeps the comments with the review and has them written and sent.

import type { CodePlace, CommentTarget, DiffLine, KeptDiscussions, QuotedLine, ReviewComment, ReviewCommentAbout, ReviewState, Thread } from "../api/protocol.gen";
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

/** What a draft of it is asked for by. */
export function aboutOf({ id, subject }: Pick<ReviewComment, "id" | "subject">): ReviewCommentAbout {
  switch (subject.kind) {
    case "own":
      return { comment: id };
    case "finding":
      return { finding: subject.finding.id };
    case "question":
      return { question: subject.thread };
    case "discussion":
      return { discussion: subject.discussion };
  }
}

/** An answer in a discussion. */
export const isAnswer = ({ subject }: ReviewComment): boolean => subject.kind === "discussion";

/** Nothing is typed and no agent is at it: the field is there without it. An earlier qcc kept such ones. */
export const isBlank = ({ text, writing, state }: ReviewComment): boolean => !text && !writing && state.kind === "draft";

/** As the author has it. */
export const sentText = ({ text = "", link }: ReviewComment): string => (link ? `${text}\n\n${link}` : text);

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

/** Lines of a file as a commit has them. */
export type LinesAt = { path: string; commit: string; first: number; last: number };

export type Destination = {
  /** Null while the lines are looked for in the change. */
  target: CommentTarget | null;
  /** Where it goes if that is not the lines it is about, and why, in a sentence. */
  note?: string;
  /** What it is on then, and why. */
  whole?: { what: string; why: string };
  /** The lines a link at its end is to lead to. */
  lines?: LinesAt;
  /** The user took that link away. */
  unlinked?: boolean;
};

/** What stands beside the link: why there is one. */
export const linkNote = ({ whole }: Destination): string => `goes at the end${whole ? `: ${whole.why}, so the comment is on ${whole.what}` : ""}`;

/** By the numbers of the new version, which a code host shows; null for lines that are gone. */
function linesAt(place: CodePlace | null | undefined, commit: string | undefined): LinesAt | undefined {
  const numbers = place?.lines.flatMap((line) => line.new ?? []) ?? [];
  if (!place || !commit || numbers.length === 0) return undefined;
  return { path: place.path, commit, first: Math.min(...numbers), last: Math.max(...numbers) };
}

export const linkLabel = ({ path, first, last }: LinesAt): string => `${path}:${first === last ? first : `${first}–${last}`}`;

/** The text has a link to that place already: to these lines, or some of them, at whatever commit. */
export function hasLinkTo(text: string, { path, first, last }: LinesAt, url: string): boolean {
  const host = hostOf(url);
  return (text.match(/https?:\/\/[^\s<>()\[\]"']+/g) ?? []).some((found) => {
    try {
      const { host: its, pathname, hash } = new URL(found);
      const [, from, to] = /^#L(\d+)(?:-L?(\d+))?/.exec(hash) ?? [];
      if (its !== host || !from || !decodeURIComponent(pathname).endsWith(`/${path}`)) return false;
      return Number(from) <= last && Number(to ?? from) >= first;
    } catch {
      return false;
    }
  });
}

function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return "";
  }
}

/** Where a comment that was sent is, if not under its lines, and why, as far as that is known. */
export function wentTo(comment: ReviewComment, label: string): string | null {
  const { state, subject } = comment;
  if (state.kind !== "sent" || subject.kind === "discussion") return null;
  const place = subject.kind === "finding" ? subject.finding.place : subject.place;
  const outside = subject.kind === "finding" && subject.finding.outside;
  if (state.target.kind === "file") return `On ${baseName(state.target.path)} as a whole: the change has no such lines`;
  if (state.target.kind !== "change") return null;
  const why = !place ? "" : outside ? `: ${label} does not change ${baseName(place.path)}` : ": it could not stand under its lines";
  return `On ${label} as a whole${why}`;
}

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
  /** The commit the lines are numbered in that the comment was begun with. */
  commit?: string;
  comment: ReviewComment;
}): Destination {
  const { label, state, place, outside, standing, fresh, commit, comment } = props;
  if (comment.subject.kind === "discussion") return { target: { kind: "discussion", discussion: comment.subject.discussion } };
  const { subject, unlinked } = comment;
  // The names and the numbers of that commit go together.
  const lines = linesAt(subject.kind === "finding" ? subject.finding.place : subject.place, commit);
  const link = { ...(lines ? { lines } : {}), ...(unlinked ? { unlinked } : {}) };
  const whole = (why?: string): Destination => {
    const what = `${label} as a whole`;
    if (!why) return { target: { kind: "change" }, note: `Goes to ${what}` };
    const unnamed = place && !comment.text?.includes(baseName(place.path)) ? `, and the text does not name ${place.path}` : "";
    return { target: { kind: "change" }, note: `Goes to ${what}: ${why}${unnamed}`, whole: { what, why }, ...link };
  };
  if (comment.problem?.kind === "misplaced") return whole("the lines were not accepted");
  if (!place) return whole();
  if (outside) return whole(`${label} does not change this file`);
  if (!state.changes) return FINDING_OUT;
  const file = fileNow(state.changes.files, place);
  if (!file) return whole("the file is no longer in the change");
  const at = { path: file.path, ...(file.old_path ? { old_path: file.old_path } : {}) };
  const under = (quoted: readonly QuotedLine[]): Destination => {
    const [first, last] = [quoted[0], quoted.at(-1)];
    return first && last ? { target: { kind: "lines", ...at, first: lineOf(first), last: lineOf(last) } } : wholeFile("it is about no lines of it");
  };
  const wholeFile = (why: string): Destination => {
    const what = "the file as a whole";
    return { target: { kind: "file", ...at }, note: `Goes to ${what}: ${why}`, whole: { what, why }, ...link };
  };
  switch (standing.at) {
    case "lines":
      return under(standing.lines);
    case "unread":
    case "folded":
      return FINDING_OUT;
    case "lead":
      return wholeFile("its lines cannot be shown");
    case "head":
      if (standing.why === "moved") return wholeFile("the change only moves it");
      if (standing.why === "outdated" || standing.why === "newer") return wholeFile("these lines are no longer in the change");
      return fresh ? under(place.lines) : wholeFile("the change moved on, and its diff is too long to look for the lines");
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

/** `never`: why none can be written at all. */
export function commentMark({ drafts, sent, discussion }: Pick<ReviewThread, "drafts" | "sent" | "discussion">, service: string, never?: string): CommentMark {
  const label = discussion ? `Reply in ${service}` : "Comment to the author";
  const chosen = drafts.length > 0;
  const blocked = drafts.some(({ state }) => state.kind !== "draft")
    ? "On its way to the author"
    : chosen
      ? undefined
      : (never ??
        (discussion ? (discussion.discussion.may_reply ? undefined : `${service} takes no answer here from you`) : sent.length > 0 ? "Sent to the author" : undefined));
  return { label, chosen, ...(blocked ? { blocked } : {}) };
}

const NOT_YET: Partial<Record<QuestionState, string>> = {
  working: "The agent is still answering: it writes the comment by that",
  waiting: "The agent waits for your answer: answer or stop it first",
  limited: "The agent goes on when the usage limit resets",
};

/** Why the agent cannot write a comment from nothing yet. `talk`: how the conversation stands that it goes by. */
export const writeBlocked = (talk: QuestionState | null): string | undefined => (talk ? NOT_YET[talk] : undefined);
