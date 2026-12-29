import type { PluginInfo, Project, Thread, UsageBucket } from "../api/protocol.gen";
import { baseName } from "../util/format";
import { folderOf, providerName, reviewOf, reviewServer } from "./selectors";
import { niceScale } from "./axis";

/** Days back from today, today included; `all` starts at the first bucket. */
export type Range = 7 | 30 | 90 | "all";

export type Dimension = "project" | "agent" | "model";

export type Totals = {
  input: number;
  cached: number;
  output: number;
  turnsCompleted: number;
  turnsFailed: number;
  turnsInterrupted: number;
  workingMs: number;
};

export const emptyTotals = (): Totals => ({
  input: 0,
  cached: 0,
  output: 0,
  turnsCompleted: 0,
  turnsFailed: 0,
  turnsInterrupted: 0,
  workingMs: 0,
});

export function addBucket(totals: Totals, bucket: UsageBucket): void {
  totals.input += bucket.spent.input_tokens;
  totals.cached += bucket.spent.cached_input_tokens ?? 0;
  totals.output += bucket.spent.output_tokens;
  totals.turnsCompleted += bucket.turns_completed;
  totals.turnsFailed += bucket.turns_failed;
  totals.turnsInterrupted += bucket.turns_interrupted;
  totals.workingMs += bucket.working_ms;
}

/**
 * Cached input is left out: it is read again on every request and costs a fraction of
 * fresh input, so it would drown out what the agents actually spent.
 */
export const tokensOf = (totals: Totals): number => totals.input + totals.output;

export const turnsEnded = (totals: Totals): number =>
  totals.turnsCompleted + totals.turnsFailed + totals.turnsInterrupted;

export function failureRate(totals: Totals): number | null {
  const ended = turnsEnded(totals);
  return ended === 0 ? null : totals.turnsFailed / ended;
}

export function averageTurn(totals: Totals): number | null {
  const ended = turnsEnded(totals);
  return ended === 0 ? null : totals.workingMs / ended;
}

/** Local midnight: days are the user's, not UTC's. */
export function dayStart(ts: number): number {
  const date = new Date(ts);
  date.setHours(0, 0, 0, 0);
  return date.getTime();
}

/** Stepping by calendar day keeps DST days whole. */
function nextDay(day: number): number {
  const date = new Date(day);
  date.setDate(date.getDate() + 1);
  return date.getTime();
}

export function rangeStart(range: Range, buckets: readonly { hour: number }[], now: number): number {
  if (range === "all") {
    const first = buckets.reduce((min, bucket) => Math.min(min, bucket.hour), Infinity);
    return dayStart(Number.isFinite(first) ? first : now);
  }
  const date = new Date(dayStart(now));
  date.setDate(date.getDate() - (range - 1));
  return date.getTime();
}

export function inRange<T extends { hour: number }>(buckets: readonly T[], range: Range, now: number): T[] {
  const start = rangeStart(range, buckets, now);
  return buckets.filter((bucket) => bucket.hour >= start);
}

export type Group = { key: string; label: string };

export const UNKNOWN: Group = { key: "unknown", label: "Unknown (deleted)" };

type Known = {
  threads: Readonly<Record<string, Thread>>;
  projects: readonly Project[];
  plugins: readonly PluginInfo[];
};

/**
 * A thread is counted under its current agent and model, earlier hours too: the buckets
 * do not say who spent them.
 */
export function groupOf(dimension: Dimension, known: Known): (threadId: string) => Group {
  return (threadId) => {
    const thread = known.threads[threadId];
    if (!thread) return UNKNOWN;
    switch (dimension) {
      case "project": {
        const project = thread.project ? known.projects.find((candidate) => candidate.id === thread.project) : undefined;
        if (project) return { key: `project:${project.id}`, label: project.name };
        // The questions asked in a review are threads of their own.
        const review = reviewOf(thread, known.threads)?.review;
        if (review) {
          const { repository } = review;
          return { key: `repository:${reviewServer(review)}/${repository}`.toLowerCase(), label: repository };
        }
        const folder = folderOf(thread);
        return { key: `folder:${folder}`, label: baseName(folder) };
      }
      case "agent":
        return { key: thread.provider, label: providerName(known.plugins, thread.provider) };
      case "model": {
        // A thread that left the model to its agent counts under the one the agent said it took.
        const model = thread.model ?? thread.session_model;
        return model ? { key: model, label: model } : { key: "default", label: "agent default" };
      }
    }
  };
}

export type Row = Group & { totals: Totals };

export function byGroup(buckets: readonly UsageBucket[], keyOf: (threadId: string) => Group): Row[] {
  const rows = new Map<string, Row>();
  for (const bucket of buckets) {
    const group = keyOf(bucket.thread_id);
    let row = rows.get(group.key);
    if (!row) {
      row = { ...group, totals: emptyTotals() };
      rows.set(group.key, row);
    }
    addBucket(row.totals, bucket);
  }
  return [...rows.values()].sort((a, b) => tokensOf(b.totals) - tokensOf(a.totals) || a.label.localeCompare(b.label));
}

export type Day = { day: number; groups: ReadonlyMap<string, Totals>; totals: Totals };

/** Empty days are included, so the chart's gaps are real gaps. */
export function byDay(
  buckets: readonly UsageBucket[],
  keyOf: (threadId: string) => Group,
  range: Range,
  now: number,
): Day[] {
  const days = new Map<number, { groups: Map<string, Totals>; totals: Totals }>();
  const today = dayStart(now);
  for (let day = rangeStart(range, buckets, now); day <= today; day = nextDay(day)) {
    days.set(day, { groups: new Map(), totals: emptyTotals() });
  }
  for (const bucket of buckets) {
    const day = days.get(dayStart(bucket.hour));
    if (!day) continue;
    const key = keyOf(bucket.thread_id).key;
    let totals = day.groups.get(key);
    if (!totals) {
      totals = emptyTotals();
      day.groups.set(key, totals);
    }
    addBucket(totals, bucket);
    addBucket(day.totals, bucket);
  }
  return [...days].map(([day, value]) => ({ day, ...value }));
}

export const SERIES = 4;
export const OTHER = "other";

/** Slots go by spending over the whole history, so changing the range never repaints a group. */
export function seriesSlots(all: readonly Row[]): ReadonlyMap<string, number> {
  return new Map(all.slice(0, SERIES).map((row, index) => [row.key, index]));
}

export function topThreads(buckets: readonly UsageBucket[], limit: number): { threadId: string; totals: Totals }[] {
  const threads = new Map<string, Totals>();
  for (const bucket of buckets) {
    let totals = threads.get(bucket.thread_id);
    if (!totals) {
      totals = emptyTotals();
      threads.set(bucket.thread_id, totals);
    }
    addBucket(totals, bucket);
  }
  return [...threads]
    .map(([threadId, totals]) => ({ threadId, totals }))
    .filter((entry) => tokensOf(entry.totals) > 0)
    .sort((a, b) => tokensOf(b.totals) - tokensOf(a.totals))
    .slice(0, limit);
}

/** `value` as a part of `total`; nothing when there is no total to be part of. */
export const shareOf = (value: number, total: number): number | null => (total > 0 ? value / total : null);

/**
 * Cached input among all input read. Agents count differently (for some, cached input is
 * already inside `input`), so this is a lower bound for them rather than an exact share.
 */
export const cachedShare = (totals: Totals): number | null => shareOf(totals.cached, totals.input + totals.cached);

export type Scale = { top: number; ticks: number[] };

/**
 * A value axis from zero that ends on a round number at or above `max`, with at most
 * `lines` steps of 1, 2, 2.5 or 5 times a power of ten, so labels stay short (`300k`, `1.2M`).
 */
export function valueScale(max: number, lines = 4): Scale {
  if (!(max > 0)) return { top: 1, ticks: [0, 1] };
  const { max: top, ticks } = niceScale(0, max, lines);
  return { top, ticks };
}

/** `300k`, `1.2M`, `2M`: an axis label, without a trailing `.0`. */
export function axisLabel(value: number): string {
  if (value < 1000) return String(Math.round(value));
  const [scaled, unit] = value < 1_000_000 ? [value / 1000, "k"] : [value / 1_000_000, "M"];
  return `${Number(scaled.toFixed(scaled < 10 ? 2 : 0))}${unit}`;
}
