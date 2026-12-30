// Pure: how the timeline folds what the agent does between its replies into one line, and which of
// these lines is the work under way.

import type { Item } from "../api/protocol.gen";
import type { Timing } from "./durations";
import { isSpawnItem } from "./subthreads";
import { hasThreadId } from "./threadRefs";
import { type Entry, type ItemEntry, sameEntries } from "./timeline";

export type StepKind = "edit" | "command" | "read" | "search" | "tool" | "todos" | "thought";

export type StepCounts = Readonly<Record<StepKind, number>>;

/** Steps the line of a group tells of beside their number, as they are not to be missed. */
export type StepMarks = Readonly<{
  failed: number;
  declined: number;
  /** Stopped by the user. */
  stopped: number;
  interrupted: number;
  /** The agent went on without waiting for them, and they still run. */
  background: number;
  /** Still running for another reason, though the group is done. */
  running: number;
}>;

/** `waiting`: for the user, whose answer the turn cannot go on without. */
export type GroupPhase = "working" | "waiting" | "done";

/** All the agent did between two replies, shown as one line that unfolds into the steps. */
export type StepGroup = {
  kind: "steps";
  key: string;
  /** Thinking without text is among them, but is neither counted nor shown. Empty before the first step. */
  entries: readonly ItemEntry[];
  /** How many are counted. */
  steps: number;
  counts: StepCounts;
  marks: StepMarks;
  /** From the start of the first step to the end of the last: steps can run side by side. */
  timing: Timing;
  phase: GroupPhase;
  /** A step that stands outside the group, such as a sub-agent, runs at the same time. */
  elsewhere: boolean;
};

export type TimelineRow = Entry | StepGroup;

/** The line that says the agent works before there is a step to show. */
export const NEXT_STEPS = "steps:next";

const STEPS = "steps:";

type Kind = StepKind | "silent" | null;

/** Items are replaced, never changed, and are grouped again on every streamed delta. */
const kinds = new WeakMap<Item, Kind>();

function stepKind(entry: Entry): Kind {
  if (entry.kind !== "item") return null;
  const known = kinds.get(entry.item);
  if (known !== undefined) return known;
  const kind = itemStepKind(entry.item);
  kinds.set(entry.item, kind);
  return kind;
}

/**
 * `null` for what stays a line of its own: replies, sub-agents, what links to threads and what a
 * plugin draws. `"silent"` for thinking with nothing to show.
 */
function itemStepKind(item: Item): Kind {
  switch (item.type) {
    case "command":
      return hasThreadId(item.command) || hasThreadId(item.output ?? "") || isSpawnItem(item) ? null : "command";
    case "fileChange":
      return "edit";
    case "fileRead":
      return "read";
    case "search":
      return "search";
    case "todos":
      return "todos";
    case "reasoning":
      if (hasThreadId(item.text)) return null;
      return item.text.trim() === "" ? "silent" : "thought";
    case "tool":
      if (item.subagent) return null;
      return hasThreadId(JSON.stringify(item.input ?? null)) || hasThreadId(item.output ?? "") ? null : "tool";
    default:
      return null;
  }
}

/** Runs, and the agent waits for it. */
export function inProgress(entry: ItemEntry): boolean {
  return entry.item.status === "pending" && !entry.item.task?.background;
}

export function stepFailed({ item, stoppedTs }: ItemEntry): boolean {
  if (stoppedTs !== undefined) return false;
  return item.status === "failed" || (item.type === "command" && !!item.exit_code);
}

function marksOf(entries: readonly ItemEntry[]): StepMarks {
  const marks = { failed: 0, declined: 0, stopped: 0, interrupted: 0, background: 0, running: 0 };
  for (const entry of entries) {
    const { status } = entry.item;
    if (entry.stoppedTs !== undefined) marks.stopped += 1;
    else if (stepFailed(entry)) marks.failed += 1;
    else if (status === "declined") marks.declined += 1;
    else if (status === "interrupted") marks.interrupted += 1;
    else if (status === "pending") marks[entry.item.task?.background ? "background" : "running"] += 1;
  }
  return marks;
}

function countsOf(entries: readonly ItemEntry[]): { counts: StepCounts; steps: number } {
  const counts = { edit: 0, command: 0, read: 0, search: 0, tool: 0, todos: 0, thought: 0 };
  let steps = 0;
  for (const entry of entries) {
    const kind = stepKind(entry);
    if (kind === null || kind === "silent") continue;
    counts[kind] += 1;
    steps += 1;
  }
  return { counts, steps };
}

/** One in the background ends long after the agent went on, so its end says nothing of the group. */
const endOf = (entry: ItemEntry): number => (entry.item.task?.background ? entry.ts : (entry.endTs ?? entry.ts));

/**
 * The group last made of each first step, given again while nothing in it changed: a new one
 * would render its row at every streamed delta.
 */
const groups = new WeakMap<ItemEntry, StepGroup>();

function groupOf(entries: readonly ItemEntry[], phase: GroupPhase, elsewhere: boolean): StepGroup {
  const first = entries[0]!;
  const known = groups.get(first);
  if (known && known.phase === phase && known.elsewhere === elsewhere && sameEntries(known.entries, entries)) return known;
  const group: StepGroup = {
    kind: "steps",
    key: STEPS + first.key,
    entries,
    ...countsOf(entries),
    marks: marksOf(entries),
    timing: {
      startedAt: Math.min(...entries.map((entry) => entry.ts)),
      endedAt: phase === "done" ? Math.max(...entries.map(endOf)) : undefined,
    },
    phase,
    elsewhere,
  };
  groups.set(first, group);
  return group;
}

/** By what the agent works on after, for the same reason as `groups`. */
const nexts = new WeakMap<Entry, StepGroup>();

function nextSteps(last: Entry | undefined): StepGroup {
  const known = last && nexts.get(last);
  if (known) return known;
  // With nothing before it there is no telling since when.
  const startedAt = last ? (last.kind === "item" ? (last.endTs ?? last.ts) : last.ts) : Number.POSITIVE_INFINITY;
  const group: StepGroup = {
    kind: "steps",
    key: NEXT_STEPS,
    entries: [],
    ...countsOf([]),
    marks: marksOf([]),
    timing: { startedAt },
    phase: "working",
    elsewhere: false,
  };
  if (last) nexts.set(last, group);
  return group;
}

export type GroupOptions = {
  /** A turn is under way, or about to be: the last of the work may still be added to. */
  live: boolean;
  /** Nothing came from the agent for so long that a reply still being written is no sign of work. */
  stalled?: boolean;
  /** Keeps an entry out of any group, as one with notes on it. */
  apart?: (entry: Entry) => boolean;
};

type Segment = { run: ItemEntry[] } | { entry: Entry };

/** A reply begun without a word yet: until then the work before it is what there is to see. */
const isBlankReply = (entry: Entry): boolean =>
  entry.kind === "item" && entry.item.type === "agentMessage" && entry.item.status === "pending" && entry.item.text.trim() === "";

/**
 * `entries` with all the agent did between two of its replies put into a group; a single finished
 * step stays a line of its own. While `live`, the end of the rows always says that the agent works:
 * by the group it is at, by what runs apart from groups, or else by an empty group.
 */
export function groupSteps(entries: readonly Entry[], options: GroupOptions): TimelineRow[] {
  const segments: Segment[] = [];
  let run: ItemEntry[] | null = null;
  let elsewhere = false;
  let asked = false;
  for (const entry of entries) {
    if (options.live && isBlankReply(entry)) continue;
    if (stepKind(entry) !== null && !options.apart?.(entry)) {
      if (!run) segments.push({ run: (run = []) });
      run.push(entry as ItemEntry);
      continue;
    }
    run = null;
    segments.push({ entry });
    if (entry.kind === "user") elsewhere = false;
    else if (entry.kind === "item" && inProgress(entry)) elsewhere = true;
    else if (entry.kind === "interaction" && !entry.resolution) asked = true;
  }

  // A question stands after the step it is about, and what was answered is over.
  const at = options.live
    ? segments.findLastIndex((segment) => "run" in segment || segment.entry.kind !== "interaction")
    : -1;
  const last = segments[at];
  const working =
    last && "run" in last && (asked || at === segments.length - 1 || last.run.some(inProgress)) ? last.run : null;

  const rows: TimelineRow[] = [];
  for (const segment of segments) {
    if ("entry" in segment) {
      rows.push(segment.entry);
      continue;
    }
    if (segment.run === working) {
      rows.push(groupOf(segment.run, asked ? "waiting" : "working", elsewhere));
      continue;
    }
    const shown = segment.run.filter((entry) => stepKind(entry) !== "silent");
    if (shown.length > 1) rows.push(groupOf(segment.run, "done", false));
    else rows.push(...(shown.length === 1 ? shown : segment.run));
  }

  const telling = last && "entry" in last && last.entry.kind === "item" && inProgress(last.entry) ? last.entry : null;
  const quiet = telling === null || (telling.item.type === "agentMessage" && options.stalled === true);
  if (options.live && !asked && !working && quiet) {
    rows.push(nextSteps(entries.at(-1)));
  }
  return rows;
}

/** What a group shows unfolded. */
export function shownSteps(group: StepGroup): readonly ItemEntry[] {
  return group.entries.filter((entry) => stepKind(entry) !== "silent");
}

type Row = { key: string; entry: { kind: string } | null };

const isGroupRow = (row: Row): row is { key: string; entry: StepGroup } => row.entry?.kind === "steps";

const ORIGIN = "origin:";

/** A step's key as the timeline draws it: under a fork, what came before it keeps keys of its own. */
export function stepKey(rowKey: string, step: string): string {
  return rowKey.startsWith(ORIGIN) ? ORIGIN + step : step;
}

/**
 * The row where `key` is: its own, or the group that holds it. A group left with one step is that
 * step's row from then on, and one whose first step went elsewhere goes on from the next.
 */
export function rowIndexOf(rows: readonly Row[], key: string): number {
  const own = rows.findIndex((row) => row.key === key);
  if (own !== -1) return own;
  const step = key.replace(STEPS, "");
  return rows.findIndex(
    (row) => row.key === step || (isGroupRow(row) && row.entry.entries.some((entry) => stepKey(row.key, entry.key) === step)),
  );
}

/**
 * The groups of `rows` to unfold as they hold what the user had unfolded in `before`: a step that
 * was a line of its own, or a group that a note, say, has split since. `open` is their choice.
 */
export function unfoldedSince(before: readonly Row[], rows: readonly Row[], open: (key: string) => boolean | null): string[] {
  const known = new Set(before.map((row) => row.key));
  const added = rows.filter(isGroupRow).filter((row) => !known.has(row.key) && open(row.key) === null);
  if (added.length === 0) return [];
  const unfolded = new Set<string>();
  for (const row of before) {
    if (open(row.key) !== true) continue;
    if (isGroupRow(row)) for (const entry of row.entry.entries) unfolded.add(stepKey(row.key, entry.key));
    else unfolded.add(row.key);
  }
  return added
    .filter((row) => row.entry.entries.some((entry) => unfolded.has(stepKey(row.key, entry.key))))
    .map((row) => row.key);
}

const NAMES: Record<StepKind, [one: string, many: string]> = {
  edit: ["edit", "edits"],
  command: ["command", "commands"],
  read: ["read", "reads"],
  search: ["search", "searches"],
  tool: ["tool call", "tool calls"],
  todos: ["task update", "task updates"],
  thought: ["thought", "thoughts"],
};

const ORDER: readonly StepKind[] = ["edit", "command", "read", "search", "tool", "todos", "thought"];

function count(n: number, [one, many]: [string, string]): string {
  return `${n} ${n === 1 ? one : many}`;
}

export const stepCount = (steps: number): string => count(steps, ["step", "steps"]);

/** `6 steps` and `2 commands · 2 reads · 2 thoughts`; steps of one kind are just `4 reads`. */
export function stepsSummary(counts: StepCounts): { title: string; detail: string | null } {
  const kinds = ORDER.filter((kind) => counts[kind] > 0);
  const parts = kinds.map((kind) => count(counts[kind], NAMES[kind]));
  if (kinds.length === 1) return { title: parts[0]!, detail: null };
  const total = kinds.reduce((sum, kind) => sum + counts[kind], 0);
  return { title: stepCount(total), detail: parts.join(" · ") };
}

export type MarkText = { text: string; tone: "bad" | "running" | "quiet" };

/** What the line of a finished group says of its marks, the worst first. */
export function markTexts(marks: StepMarks): MarkText[] {
  const all: [number, string, MarkText["tone"]][] = [
    [marks.failed, "failed", "bad"],
    [marks.declined, "declined", "bad"],
    [marks.stopped, "stopped by you", "bad"],
    [marks.interrupted, "interrupted", "quiet"],
    [marks.background, "in the background", "running"],
    [marks.running, "still running", "running"],
  ];
  return all.filter(([n]) => n > 0).map(([n, word, tone]) => ({ text: `${n} ${word}`, tone }));
}
