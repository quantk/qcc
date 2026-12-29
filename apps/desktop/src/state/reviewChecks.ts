// Threads of a review that agents compare with its code: what they said of each, and how a check
// goes. The daemon keeps both with the discussions.

import type { CheckRun, CheckVerdict, KeptDiscussions, Thread, ThreadCheck } from "../api/protocol.gen";
import { plural } from "../util/format";

export const verdictLabel: Record<CheckVerdict, string> = {
  relevant: "Relevant",
  looksFixed: "Looks fixed",
  notRelevant: "Not relevant",
};

/** In a sentence, for the tooltip of the label. */
export const verdictLine: Record<CheckVerdict, string> = {
  relevant: "By the agent the problem is still there, or the question is not settled",
  looksFixed: "By the agent the code or the answers took care of it: look, and close it if so",
  notRelevant: "By the agent it no longer matters, or never was right",
};

export const BEFORE_LAST = "before the last commits";

/** The latest of what is kept under any name of the thread: it may have gone by another when it was checked. */
export function checkOf({ checks }: KeptDiscussions, names: readonly string[]): ThreadCheck | undefined {
  if (!checks) return undefined;
  return names.reduce<ThreadCheck | undefined>((latest, name) => {
    const check = checks[name];
    return check && (!latest || check.at > latest.at) ? check : latest;
  }, undefined);
}

export const isUnderWay = ({ step }: CheckRun): boolean => step.kind === "preparing" || step.kind === "updating" || step.kind === "reading";

const isOf = ({ threads = [] }: CheckRun, names: readonly string[]): boolean => threads.some((name) => names.includes(name));

export function isChecking({ check_runs: runs = [] }: KeptDiscussions, names: readonly string[]): boolean {
  return runs.some((run) => isUnderWay(run) && isOf(run, names));
}

/** The latest check of that thread alone. */
export function checkRunOf({ check_runs: runs = [] }: KeptDiscussions, names: readonly string[]): CheckRun | undefined {
  return runs.findLast((run) => !run.all && isOf(run, names));
}

/** The latest check of all threads, if it is under way or came to nothing. */
export const wholeRun = ({ check_runs: runs = [] }: KeptDiscussions): CheckRun | undefined => runs.findLast(({ all }) => all);

/** Where a check of all threads is. */
export function progressLine({ step, total = 0, threads = [] }: CheckRun): string {
  if (step.kind === "updating") return "Updating to the newest commits…";
  if (step.kind !== "reading") return "Looking for newer commits…";
  if (threads.length === 0) return "Looking for new problems…";
  return `${total - threads.length} of ${total} checked`;
}

/** The commit up to which an agent read the code of the change, if one did. */
export function readUpTo({ prereview }: Pick<Thread, "prereview">, { searched }: KeptDiscussions): string | undefined {
  const report = prereview?.report;
  if (!report) return searched?.head;
  return searched && searched.at > report.at ? searched.head : report.head;
}

/** What `Check all` is about to do, or why there is nothing for it. */
export function checkAllPlan(props: { review: Thread; kept: KeptDiscussions; open: number; latest: string | null | undefined }): { does: string } | { blocked: string } {
  const { review, kept, open, latest } = props;
  const head = review.review?.head;
  const newer = latest != null && latest !== head;
  const from = readUpTo(review, kept) ?? review.review?.started ?? head;
  const searches = newer || from !== head;
  if (open === 0 && !searches) return { blocked: "No open threads, and no commits the agent has not looked at" };
  const parts = [
    open > 0 && `compares ${open === 1 ? "the open thread" : plural(open, "open thread")} with the code`,
    searches && "looks for new problems in the new commits",
  ].filter((part) => part !== false);
  const update = newer ? "The review is updated to the newest commits first" : "If the author has pushed since, the review is updated first";
  return { does: `The agent ${parts.join(" and ")}. It closes and sends nothing. ${update}` };
}
