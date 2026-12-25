// Pure: which runs of the agent's finished work the timeline folds into one line.

import type { Item } from "../api/protocol.gen";
import type { Timing } from "./durations";
import { hasThreadId } from "./threadRefs";
import type { Entry, ItemEntry } from "./timeline";

export type StepKind = "command" | "read" | "search" | "tool" | "thought";

export type StepCounts = Readonly<Record<StepKind, number>>;

/** Consecutive finished steps shown as one line that unfolds into them. */
export type StepGroup = {
  kind: "steps";
  key: string;
  /** Thinking without text is among them, but is neither counted nor shown. */
  entries: readonly ItemEntry[];
  counts: StepCounts;
  /** From the start of the first step to the end of the last: steps can run side by side. */
  timing: Timing;
  /** The agent has not written anything since, so it may still add to them. */
  live: boolean;
};

export type TimelineRow = Entry | StepGroup;

/** Fewer steps than this read fine one per line. */
export const GROUP_MIN_STEPS = 3;

const NO_STEPS: StepCounts = { command: 0, read: 0, search: 0, tool: 0, thought: 0 };

function stepKind(entry: Entry): StepKind | "silent" | null {
  if (entry.kind !== "item" || entry.stoppedTs !== undefined) return null;
  const known = kinds.get(entry.item);
  if (known !== undefined) return known;
  const kind = itemStepKind(entry.item);
  kinds.set(entry.item, kind);
  return kind;
}

/** Items are replaced, never changed, and are grouped again on every streamed delta. */
const kinds = new WeakMap<Item, StepKind | "silent" | null>();

/**
 * The group last made of each first step, given again while it holds the same steps: a new
 * one would render its row at every streamed delta.
 */
const groups = new WeakMap<ItemEntry, StepGroup>();

export function sameEntries(a: readonly ItemEntry[], b: readonly ItemEntry[]): boolean {
  return a.length === b.length && a.every((entry, index) => entry === b[index]);
}

/**
 * `null` for what stays a line of its own: anything still running, anything that failed, was
 * declined or was stopped by the user (so it is not hidden), what links to threads, edits and sub-agents, which
 * are what the work is about. `"silent"` for thinking with nothing to show.
 */
function itemStepKind(item: Item): StepKind | "silent" | null {
  if (item.status !== "completed") return null;
  switch (item.type) {
    case "command":
      if (item.exit_code !== undefined && item.exit_code !== null && item.exit_code !== 0) return null;
      return hasThreadId(item.command) || hasThreadId(item.output ?? "") ? null : "command";
    case "fileRead":
      return "read";
    case "search":
      return "search";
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

/** What the agent says between its steps: once it has, the steps before are done. */
function isReply(entry: Entry): boolean {
  return entry.kind !== "item" || entry.item.type === "agentMessage";
}

/**
 * `entries` with each run of at least `GROUP_MIN_STEPS` finished steps in a row put into a
 * group. `live`: the turn is still under way, so steps the agent has not answered after yet
 * may be joined by more. `apart` keeps an entry out of any group, as one with notes on it.
 */
export function groupSteps(
  entries: readonly Entry[],
  options: { live: boolean; apart?: (entry: Entry) => boolean },
): TimelineRow[] {
  const lastReply = entries.findLastIndex(isReply);
  const rows: TimelineRow[] = [];
  let run: ItemEntry[] = [];
  let counts = { ...NO_STEPS };
  let steps = 0;
  let runStart = 0;
  const flush = () => {
    if (steps >= GROUP_MIN_STEPS) {
      const first = run[0]!;
      const live = options.live && runStart > lastReply;
      let group = groups.get(first);
      if (!group || group.live !== live || !sameEntries(group.entries, run)) {
        group = {
          kind: "steps",
          key: `steps:${first.key}`,
          entries: run,
          counts,
          timing: {
            startedAt: Math.min(...run.map((entry) => entry.ts)),
            endedAt: Math.max(...run.map((entry) => entry.endTs ?? entry.ts)),
          },
          live,
        };
        groups.set(first, group);
      }
      rows.push(group);
    } else {
      rows.push(...run);
    }
    run = [];
    counts = { ...NO_STEPS };
    steps = 0;
  };
  entries.forEach((entry, index) => {
    const kind = options.apart?.(entry) ? null : stepKind(entry);
    if (kind === null) {
      flush();
      rows.push(entry);
      return;
    }
    if (run.length === 0) runStart = index;
    run.push(entry as ItemEntry);
    if (kind !== "silent") {
      counts[kind] += 1;
      steps += 1;
    }
  });
  flush();
  return rows;
}

/** What a group shows unfolded. */
export function shownSteps(group: StepGroup): readonly ItemEntry[] {
  return group.entries.filter((entry) => stepKind(entry) !== "silent");
}

const NAMES: Record<StepKind, [one: string, many: string]> = {
  command: ["command", "commands"],
  read: ["read", "reads"],
  search: ["search", "searches"],
  tool: ["tool call", "tool calls"],
  thought: ["thought", "thoughts"],
};

const ORDER: readonly StepKind[] = ["command", "read", "search", "tool", "thought"];

function count(n: number, [one, many]: [string, string]): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** `6 steps` and `2 commands · 2 reads · 2 thoughts`; steps of one kind are just `4 reads`. */
export function stepsSummary(counts: StepCounts): { title: string; detail: string | null } {
  const kinds = ORDER.filter((kind) => counts[kind] > 0);
  const parts = kinds.map((kind) => count(counts[kind], NAMES[kind]));
  if (kinds.length === 1) return { title: parts[0]!, detail: null };
  const total = kinds.reduce((sum, kind) => sum + counts[kind], 0);
  return { title: count(total, ["step", "steps"]), detail: parts.join(" · ") };
}
