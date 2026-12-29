// The reviews that were started are threads, listed apart from the others: which threads those are,
// what the sidebar lists for where the user is, and how a review stands with the questions asked in
// it, which are hidden threads and have no rows of their own.

import type { KeptDiscussions, Thread, ThreadId } from "../api/protocol.gen";
import { plural } from "../util/format";
import type { Place } from "./history";
import { isUnderWay, prereviewPhase, prereviewStatus } from "./prereview";
import { type Seen, hasUnseenResult, isUnread } from "./reads";
import { checkersOf, questionsOf, writersOf } from "./reviewQuestions";
import { leftWords } from "./reviewSending";
import { NOTHING_KEPT, isLeft, reviewThreads } from "./reviewThreads";
import { reviewOf } from "./selectors";
import { type StatusTone, threadTone, threadToneLabel } from "./status";

/** The screen with the changes that wait for a review. */
export const REVIEWS_VIEW = "reviews";

type Threads = Readonly<Record<ThreadId, Thread>>;

/** Opened for a review, or started from one at any depth. */
export function isOfReview(thread: Thread, threads: Threads): boolean {
  return reviewOf(thread, threads) !== undefined;
}

/**
 * What the sidebar lists: the reviews on their screens, the other threads anywhere else, or both
 * together where the user put the button of the Reviews screen away and could not get to the first.
 */
export type SidebarMode = "threads" | "reviews" | "all";

/** `screens`: those with a button in the sidebar, in order; the first is shown when none is named. */
export function isReviewsPlace(place: Pick<Place, "thread" | "view">, threads: Threads, screens: readonly string[]): boolean {
  if (place.thread === null) return (place.view ?? screens[0]) === REVIEWS_VIEW;
  const thread = threads[place.thread];
  return thread !== undefined && isOfReview(thread, threads);
}

export function sidebarMode(
  { selected, view, threads }: { selected: ThreadId | null; view: string | null; threads: Threads },
  screens: readonly string[],
): SidebarMode {
  if (!screens.includes(REVIEWS_VIEW)) return "all";
  return isReviewsPlace({ thread: selected, view }, threads, screens) ? "reviews" : "threads";
}

/** Service threads are left out: who keeps them shows them. */
export function threadsIn(mode: SidebarMode, threads: Threads): Thread[] {
  const listed = Object.values(threads).filter((thread) => !thread.hidden);
  return mode === "all" ? listed : listed.filter((thread) => isOfReview(thread, threads) === (mode === "reviews"));
}

/** The thread and, of a review, the questions asked in it: what is seen once it is opened. */
export function withQuestions(thread: Thread, threads: Threads): Thread[] {
  return thread.review ? [thread, ...questionsOf(threads, thread.id)] : [thread];
}

const isNews = (thread: Thread, seen: Seen): boolean =>
  thread.question ? hasUnseenResult(thread, seen) && !thread.question.done : isUnread(thread, seen);

/** `isUnread` of a row: a review has news in its questions too. */
export function hasNews(thread: Thread, threads: Threads, seen: Seen): boolean {
  return !thread.archived && withQuestions(thread, threads).some((each) => isNews(each, seen));
}

const PRESSING: readonly StatusTone[] = ["waiting", "failed", "ready", "running", "muted"];

export type RowTone = { tone: StatusTone; label: string };

function toneOf(thread: Thread, seen: Seen): RowTone {
  if (thread.review && !thread.archived) {
    if (thread.environment?.cloning) return { tone: "running", label: "Cloning the repository" };
    if (thread.environment?.state === "failed") return { tone: "failed", label: "Its files could not be got" };
    const phase = prereviewPhase(thread);
    if (phase === "refused") return { tone: "failed", label: "The pre-review did not start" };
    if (phase === "getting") return { tone: "running", label: "Getting the files" };
  }
  const tone = threadTone(thread, seen);
  if (!thread.question) return { tone, label: threadToneLabel(thread, seen) };
  return (tone === "ready" || tone === "failed") && thread.question.done
    ? { tone: "muted", label: "Done" }
    : { tone, label: `${thread.question.check != null ? "A check" : thread.question.comment == null ? "A question" : "A comment"}: ${threadToneLabel(thread, seen).toLowerCase()}` };
}

/** The dot of a row: for a review the most pressing of its own and those of its questions. */
export function rowTone(thread: Thread, threads: Threads, seen: Seen): RowTone {
  const own = toneOf(thread, seen);
  if (!thread.review || thread.archived) return own;
  return [...questionsOf(threads, thread.id), ...writersOf(threads, thread), ...checkersOf(threads, thread.id)]
    .map((question) => toneOf(question, seen))
    .reduce((most, next) => (PRESSING.indexOf(next.tone) < PRESSING.indexOf(most.tone) ? next : most), own);
}

const MARKS = [
  { tone: "waiting", label: "An agent waits for your answer" },
  { tone: "failed", label: "An agent failed" },
  { tone: "ready", label: "Finished, not opened yet" },
] as const;

/** What the reviews in the list need of the user, for the button that leads to them; null when nothing. */
export function reviewsMark(threads: Threads, seen: Seen): RowTone | null {
  const listed = threadsIn("reviews", threads)
    .filter((thread) => !thread.archived)
    .map((thread) => ({ name: thread.review?.label ?? thread.title ?? "a thread", tone: rowTone(thread, threads, seen).tone }));
  const marks = MARKS.flatMap(({ tone, label }) => {
    const names = listed.filter((each) => each.tone === tone).map((each) => each.name);
    return names.length > 0 ? [{ tone, label: `${label}: ${names.join(", ")}` }] : [];
  });
  return marks[0] ? { tone: marks[0].tone, label: marks.map(({ label }) => label).join(". ") } : null;
}

/** How many files the change had at that commit, as the window last read it. */
export type ReviewSize = { head: string; files: number };

export type ReviewStage =
  | { kind: "asks" }
  | { kind: "looking" }
  | { kind: "viewed"; viewed: number; files: number | null }
  | { kind: "left"; count: number };

const asksUser = (thread: Thread): boolean => (thread.pending_interactions ?? []).length > 0;

/** How many threads of it wait for the user's word. */
const leftIn = (review: Thread, threads: Threads, kept: KeptDiscussions = NOTHING_KEPT): number =>
  reviewThreads({ review, questions: questionsOf(threads, review.id), kept }).filter(isLeft).length;

/** Where a review stands, in what a row has room for. */
export function reviewStage(thread: Thread, threads: Threads, size: ReviewSize | undefined, kept?: KeptDiscussions): ReviewStage | null {
  if (!thread.review || thread.archived) return null;
  if ([...withQuestions(thread, threads), ...writersOf(threads, thread), ...checkersOf(threads, thread.id)].some(asksUser)) return { kind: "asks" };
  if (isUnderWay(prereviewPhase(thread))) return { kind: "looking" };
  const files = size && size.head === thread.review.head ? size.files : null;
  const marked = thread.review.viewed?.length ?? 0;
  const viewed = files === null ? marked : Math.min(marked, files);
  if (viewed > 0) return { kind: "viewed", viewed, files };
  const count = leftIn(thread, threads, kept);
  return count > 0 ? { kind: "left", count } : null;
}

/** The same in full, for the tooltip of the row. */
export function reviewLine(thread: Thread, threads: Threads, size: ReviewSize | undefined, kept?: KeptDiscussions): string {
  const viewed = thread.review?.viewed?.length ?? 0;
  const files = size && size.head === thread.review?.head ? size.files : null;
  const waiting = questionsOf(threads, thread.id).filter(asksUser).length;
  const writers = writersOf(threads, thread).filter(asksUser).length;
  const checkers = checkersOf(threads, thread.id).filter(asksUser).length;
  const left = leftIn(thread, threads, kept);
  const parts = [
    prereviewPhase(thread) !== "none" && `Pre-review: ${prereviewStatus(thread)}`,
    left > 0 && leftWords(left),
    viewed > 0 && (files === null ? `${plural(viewed, "file")} viewed` : `${Math.min(viewed, files)} of ${plural(files, "file")} viewed`),
    waiting > 0 && `${plural(waiting, "question")} ${waiting === 1 ? "waits" : "wait"} for your answer`,
    writers > 0 && `${plural(writers, "comment")} ${writers === 1 ? "waits" : "wait"} for your answer`,
    checkers > 0 && "A check of threads waits for your answer",
  ];
  return parts.filter(Boolean).join(" · ") || "Not read yet";
}
