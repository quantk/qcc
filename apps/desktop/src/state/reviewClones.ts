// Where the repositories of reviews are kept and what becomes of them, in the words of the settings.

import type { CleanupFate, ReviewClone, ReviewCleanupResult, ReviewSettings, Settings } from "../api/protocol.gen";
import { formatSize, plural } from "../util/format";

const DAY_MS = 86_400_000;

/** What the daemon takes where nothing is set (`ReviewSettings::CLONE_DAYS`). */
const CLONE_DAYS = 30;
const DAYS_OFFERED = [7, 14, 30, 90, 180];

export const usesProjects = (settings: Settings | undefined): boolean => settings?.reviews?.use_projects ?? true;

export const cloneDays = (settings: Settings): number => settings.reviews?.delete_clones_after ?? CLONE_DAYS;

/** Set to what holds anyway, it is not set. */
export function withClones(settings: Settings, patch: Partial<ReviewSettings>): Settings {
  const reviews = { ...settings.reviews, ...patch };
  if (reviews.use_projects) reviews.use_projects = null;
  if (reviews.delete_worktrees === "ended") reviews.delete_worktrees = null;
  if (reviews.delete_clones_after === CLONE_DAYS) reviews.delete_clones_after = null;
  return { ...settings, reviews };
}

/** Zero days: never. One set by the CLI is offered too. */
export function daysOffered(chosen: number): { value: string; label: string }[] {
  const days = [...new Set([...DAYS_OFFERED, chosen])].filter((count) => count > 0).sort((a, b) => a - b);
  return [...days.map((count) => ({ value: String(count), label: `Unused for ${plural(count, "day")}` })), { value: "0", label: "Never" }];
}

const midnight = (ts: number): number => new Date(ts).setHours(0, 0, 0, 0);

/** By the days of the calendar. */
export function usedText(at: number, now: number): string {
  const days = Math.round((midnight(now) - midnight(at)) / DAY_MS);
  if (days <= 0) return "used today";
  return days === 1 ? "used yesterday" : `used ${days} days ago`;
}

export const openReviewsText = ({ open_reviews: count }: Pick<ReviewClone, "open_reviews">): string =>
  count === 0 ? "no reviews" : plural(count, "open review");

export type FateText = { text: string; going: boolean };

export function fateText(fate: CleanupFate, now: number): FateText {
  switch (fate.kind) {
    case "kept":
      return { text: "kept", going: false };
    case "cloning":
      return { text: "being cloned", going: false };
    case "due": {
      const left = fate.at - now;
      if (left <= 0) return { text: "will be deleted", going: true };
      const text = left < DAY_MS ? `deleted in ${plural(Math.max(1, Math.round(left / 3_600_000)), "hour")}` : `deleted in ${plural(Math.round(left / DAY_MS), "day")}`;
      return { text, going: false };
    }
  }
}

/** What a cleanup came to: a sentence, and a line for each thing that stayed or did not answer. */
export function cleanupText({ archived, deleted, freed, kept, unanswered }: ReviewCleanupResult): { summary: string; notes: string[] } {
  const gone = [
    archived.length > 0 && plural(archived.length, "worktree"),
    deleted.length > 0 && plural(deleted.length, "clone"),
  ].filter(Boolean);
  return {
    summary: gone.length > 0 ? `Deleted ${gone.join(" and ")}, ${formatSize(freed)} freed.` : "Nothing to delete.",
    notes: [
      ...kept.map((line) => `Kept: ${line}`),
      ...unanswered.map((line) => `No answer, so its reviews stay: ${line}`),
    ],
  };
}
