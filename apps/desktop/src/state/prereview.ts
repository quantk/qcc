// What the agent of a review found in the change before the user read it. The projection of the
// review's thread keeps the result, and tells how a run of it is going.

import type { AskedFinding, Finding, PrereviewReport, Severity, Thread, ThreadPrereview } from "../api/protocol.gen";
import { plural } from "../util/format";
import { waitsForReset } from "./resume";
import { attentionOf } from "./selectors";
import type { Entry, ItemEntry, Timeline } from "./timeline";

export type PrereviewPhase =
  /** Never asked for. */
  | "none"
  /** Waits for the files of the change. */
  | "getting"
  | "working"
  /** The agent waits for the user. */
  | "waiting"
  | "limited"
  | "failed"
  | "stopped"
  /** It could not be started. */
  | "refused"
  /** The answer is no report. */
  | "unread"
  | "reported";

export function prereviewPhase(thread: Thread): PrereviewPhase {
  const run = thread.prereview?.run;
  if (!run) return "none";
  if (run.state.kind === "waiting") return thread.environment?.state === "failed" ? "refused" : "getting";
  if (run.state.kind !== "running") return run.state.kind;
  const attention = attentionOf(thread);
  if (attention === "waiting") return "waiting";
  if (attention === "active") return "working";
  if (waitsForReset(thread)) return "limited";
  if (thread.status === "failed") return "failed";
  // Until its turn ends the last one is of what the thread did before.
  const ended = (thread.last_turn_at ?? 0) >= run.started_at;
  if (ended && thread.last_turn_status === "failed") return "failed";
  if (ended && thread.last_turn_status === "interrupted") return "stopped";
  return "working";
}

/** A run is on its way, so there is nothing to start. */
export const isUnderWay = (phase: PrereviewPhase): boolean => ["getting", "working", "waiting"].includes(phase);

const phaseLabel: Record<PrereviewPhase, string> = {
  none: "Not run",
  getting: "Waits for the files",
  working: "Looking…",
  waiting: "Needs your answer",
  limited: "Waits for the limit",
  failed: "Failed",
  stopped: "Stopped",
  refused: "Did not start",
  unread: "Not read",
  reported: "Done",
};

/** In a word or two: how it goes, or how much it left to look at. */
export function prereviewStatus(thread: Thread): string {
  const phase = prereviewPhase(thread);
  if (phase !== "reported") return phaseLabel[phase];
  const left = openFindings(thread.prereview).length;
  if (left > 0) return plural(left, "finding");
  return thread.prereview?.report?.findings?.length ? "all dismissed" : "no findings";
}

export const severityLabel: Record<Severity, string> = { high: "High", medium: "Medium", low: "Low" };

const ORDER: readonly Severity[] = ["high", "medium", "low"];

const NONE: readonly Finding[] = [];

export function isDismissed(prereview: ThreadPrereview | null | undefined, id: string): boolean {
  return Boolean(prereview?.dismissed?.some((finding) => finding.id === id));
}

/** Those of the latest result the user did not put aside, the most serious first. */
export function openFindings(prereview: ThreadPrereview | null | undefined): readonly Finding[] {
  const findings = prereview?.report?.findings;
  return findings?.filter((finding) => !isDismissed(prereview, finding.id)) ?? NONE;
}

export function dismissedFindings(prereview: ThreadPrereview | null | undefined): readonly Finding[] {
  return prereview?.report?.findings?.filter((finding) => isDismissed(prereview, finding.id)) ?? NONE;
}

/** Those with lines in the diff, which are shown there unless the user hid them. */
export function findingsInDiff(prereview: ThreadPrereview | null | undefined): readonly Finding[] {
  if (prereview?.hidden) return NONE;
  const open = openFindings(prereview);
  return open.some(isElsewhere) ? open.filter((finding) => !isElsewhere(finding)) : open;
}

/** About no lines of the diff: it stands on the Pre-review screen alone. */
export const isElsewhere = (finding: Finding): boolean => !finding.place || Boolean(finding.outside);

/** How many findings each file has, and how serious the worst is. */
export function fileFindings(findings: readonly Finding[]): Map<string, { count: number; severity: Severity }> {
  const files = new Map<string, { count: number; severity: Severity }>();
  for (const { place, severity } of findings) {
    if (!place) continue;
    const known = files.get(place.path);
    if (!known) files.set(place.path, { count: 1, severity });
    else {
      known.count += 1;
      if (ORDER.indexOf(severity) < ORDER.indexOf(known.severity)) known.severity = severity;
    }
  }
  return files;
}

export const askedOf = (finding: Finding): AskedFinding => ({
  id: finding.id,
  title: finding.title,
  ...(finding.outside ? { outside: true } : {}),
});

/** Agents name code in titles as in Markdown, and a title is a line of plain text. */
export const plainTitle = ({ title }: { title: string }): string => title.replaceAll("`", "");

/** `Bug`, or a word of the agent's as a label. */
export function kindLabel({ kind }: Finding): string {
  const words = (kind ?? "").replaceAll(/[_-]+/g, " ").trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** Said of a result that finds nothing, with how far that goes. */
export function emptyVerdict(report: PrereviewReport): string {
  return report.unchecked?.length
    ? "The agent found nothing to point out in what it checked. What it left out is below."
    : "The agent found nothing to point out. It did not say what it left unchecked.";
}

export type Noted = { kind: "finding"; finding: Finding } | { kind: "question"; question: Thread } | { kind: "draft" };

/**
 * What stands in the diff, in order: each finding with its questions and answers under it, then
 * the questions about anything else. `asking`: the field is open, about that finding or about lines.
 */
export function arrangeNotes(
  findings: readonly Finding[],
  questions: readonly Thread[],
  asking: { finding?: string } | null,
): Noted[] {
  const notes: Noted[] = [];
  const shown = new Set(findings.map((finding) => finding.id));
  const add = (about: string | null) => {
    const belongs = (id: string | undefined) => (id !== undefined && shown.has(id) ? id : null) === about;
    for (const question of questions) {
      if (belongs(question.question?.finding?.id)) notes.push({ kind: "question", question });
    }
    if (asking && belongs(asking.finding)) notes.push({ kind: "draft" });
  };
  for (const finding of findings) {
    notes.push({ kind: "finding", finding });
    add(finding.id);
  }
  add(null);
  return notes;
}

export type PrereviewWork = {
  steps: ItemEntry[];
  /** The report is being written. */
  writing: boolean;
  requests: Extract<Entry, { kind: "interaction" }>[];
  error?: string;
};

const NO_WORK: PrereviewWork = { steps: [], writing: false, requests: [] };

/** How the block with the report begins (`FENCE` in the daemon). */
const REPORT = "```qcc-review";

/** What the agent did in the latest run, by the conversation of the review's thread. */
export function prereviewWork(timeline: Timeline): PrereviewWork {
  const { entries } = timeline;
  const began = entries.findLastIndex((entry) => entry.kind === "user" && entry.origin?.kind === "prereview");
  if (began < 0) return NO_WORK;
  const work: PrereviewWork = { steps: [], writing: false, requests: [] };
  for (const entry of entries.slice(began + 1)) {
    if (entry.kind === "item") {
      const { item } = entry;
      const at = item.type === "agentMessage" ? item.text.indexOf(REPORT) : -1;
      work.writing = at >= 0;
      if (item.type !== "agentMessage" || at < 0) work.steps.push(entry);
      else if (item.text.slice(0, at).trim()) work.steps.push({ ...entry, item: { ...item, text: item.text.slice(0, at).trimEnd() } });
    }
    if (entry.kind === "interaction" && !entry.resolution) work.requests.push(entry);
    else if (entry.kind === "notice" && entry.level === "error") work.error = entry.text;
  }
  return work;
}
