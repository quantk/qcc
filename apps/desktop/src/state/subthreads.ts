// Pure: the threads an agent starts and waits on through `qcc thread spawn` / `qcc thread wait`,
// as the timeline's Subthreads block and the activity bar over the composer show them.
//
// Which threads a step is about comes from structure, not from guessing at its text: the ids
// `qcc thread spawn` prints (or `qcc thread wait` is given), kept only when the store knows a
// thread by that id started from this one. The command line only says which of the two a step
// is, and while a spawn still runs, how many threads it is about to create.

import type { AgentWait, Item, StoppedTask, Thread } from "../api/protocol.gen";
import { activityText, failureText, saidText } from "./selectors";
import { stoppedTitle, taskLabel, untoldStops } from "./stops";
import { commandLabel, parseShell, programName, startedPrograms } from "./shell";
import { splitThreadIds } from "./threadRefs";
import { type Entry, type ItemEntry, sameEntries } from "./timeline";
import type { TimelineRow } from "./traceGroups";

export type CommandItem = Extract<Item, { type: "command" }>;

const QCC_BIN = /^\$(?:QCC_BIN|\{QCC_BIN\})$/;
/** Whether a command line is worth parsing: most are not, and all are asked about at every streamed delta. */
const SAYS = { spawn: /\bthread\s+spawn\b/, wait: /\bthread\s+wait\b/ };
/** Leads to another daemon, whose threads are none of this window's. */
const OTHER_DAEMON = /^QCC_(?:SOCKET|DATA_DIR)=/;

/** The arguments of each `qcc thread <verb>` a command runs, called as `qcc`, by its path or as `"$QCC_BIN"`. */
function threadCalls(command: string, verb: keyof typeof SAYS): (readonly string[])[] {
  if (!SAYS[verb].test(command)) return [];
  if (parseShell(command).commands.some(({ words }) => words.some((word) => OTHER_DAEMON.test(word)))) return [];
  const calls: (readonly string[])[] = [];
  for (const [program = "", noun, said, ...args] of startedPrograms(command)) {
    if (programName(program) !== "qcc" && !QCC_BIN.test(program)) continue;
    if (noun === "thread" && said === verb && !args.includes("--help") && !args.includes("-h")) calls.push(args);
  }
  return calls;
}

function threadIds(text: string | null | undefined): string[] {
  if (!text || !text.includes("thr_")) return [];
  const ids: string[] = [];
  for (const part of splitThreadIds(text)) {
    if (typeof part !== "string" && !ids.includes(part.thread)) ids.push(part.thread);
  }
  return ids;
}

/** How many times the command line starts a thread: what a spawn still running is about to create. */
export function spawnCount(command: string): number {
  return threadCalls(command, "spawn").length;
}

export function isSpawnCommand(command: string): boolean {
  return spawnCount(command) > 0;
}

/** The ids it prints, in order: `qcc thread spawn` prints the new thread's id. */
export function spawnedIds(item: CommandItem): string[] {
  return threadIds(item.output);
}

/** Null when the command waits on no threads; the ids given to `qcc thread wait`. */
export function waitedIds(command: string): string[] | null {
  const ids = threadIds(threadCalls(command, "wait").flat().join(" "));
  return ids.length > 0 ? ids : null;
}

/**
 * A step drawn as a Subthreads block: a spawn that still runs, or one that printed ids. A
 * spawn that ended without any (it failed, or printed JSON elsewhere) stays a plain command.
 */
export function isSpawnItem(item: Item): item is CommandItem {
  if (item.type !== "command" || !isSpawnCommand(item.command)) return false;
  return item.status === "pending" || spawnedIds(item).length > 0;
}

export function isWaitItem(item: Item): item is CommandItem {
  return item.type === "command" && waitedIds(item.command) !== null;
}

/** Started from `parent`: under it, or on the user's behalf by its agent. */
export function startedFrom(thread: Thread | undefined, parent: string): thread is Thread {
  return !!thread && !thread.hidden && (thread.parent === parent || thread.started_by === parent);
}

// --- One subthread -------------------------------------------------------------------------

/**
 * Finer than `childState` where the design needs it: a thread whose worktree is still being
 * made is starting, a stopped one is cancelled, and one that never ran is idle.
 */
export type SubthreadState = "starting" | "running" | "attention" | "completed" | "failed" | "cancelled" | "idle";

const SETTLED: ReadonlySet<SubthreadState> = new Set(["completed", "failed", "cancelled", "idle"]);

export function isSettled(state: SubthreadState): boolean {
  return SETTLED.has(state);
}

export function subthreadState(thread: Thread): SubthreadState {
  if ((thread.pending_interactions ?? []).length > 0) return "attention";
  if (thread.status === "failed") return "failed";
  const environment = thread.environment?.state;
  if (environment === "failed") return "failed";
  if (thread.status === "active") return environment === "pending" ? "starting" : "running";
  if (thread.last_turn_status === "failed") return "failed";
  if (thread.last_turn_status === "completed") return "completed";
  if (thread.last_turn_status === "interrupted" || thread.archived) return "cancelled";
  return "idle";
}

export const subthreadStateLabel: Record<SubthreadState, string> = {
  starting: "Starting",
  running: "Running",
  attention: "Needs attention",
  completed: "Completed",
  failed: "Failed",
  cancelled: "Cancelled",
  idle: "Not started",
};

/** What a thread that waits for the user waits for: `needs approval`, `needs an answer`. */
export function attentionText(thread: Thread): string {
  const kinds = new Set((thread.pending_interactions ?? []).map((pending) => pending.request.type));
  if (kinds.size === 1 && kinds.has("approval")) return "needs approval";
  if (kinds.size === 1 && kinds.has("questions")) return "needs an answer";
  return "needs attention";
}

/** The last thing it is known to have done, in a line. */
export function lastAction(thread: Thread): string {
  const state = subthreadState(thread);
  switch (state) {
    case "attention":
      return (thread.pending_interactions ?? [])[0]?.request.type === "approval"
        ? `Asks to approve: ${approvalTitle(thread)}`
        : "Asks you a question";
    case "starting":
      return "Preparing its workspace";
    case "failed":
      return thread.environment?.state === "failed" ? "Its workspace could not be prepared" : failureText(thread);
    case "running":
      return activityText(thread) || "Working";
    case "idle":
      return "Not started";
    case "cancelled":
    case "completed": {
      return saidText(thread) || (state === "cancelled" ? "Stopped" : "Done");
    }
  }
}

function approvalTitle(thread: Thread): string {
  const request = (thread.pending_interactions ?? [])[0]?.request;
  return request?.type === "approval" ? request.title : "";
}

/** Settled: when it settled, as far as the thread says. */
export function subthreadTiming(thread: Thread): { startedAt: number; endedAt?: number } {
  const state = subthreadState(thread);
  if (!isSettled(state)) return { startedAt: thread.created_at };
  return { startedAt: thread.created_at, endedAt: Math.max(thread.created_at, thread.last_turn_at ?? thread.updated_at) };
}

// --- A group of them ------------------------------------------------------------------------

/** `pending`: a thread a running spawn is still creating. */
export type Segment = SubthreadState | "pending";

export type SubthreadsPhase = "spawning" | "running" | "attention" | "completed" | "failed" | "cancelled";

export type SubthreadsSummary = {
  /** Threads known and still being created. */
  total: number;
  counts: Record<SubthreadState, number>;
  /** Still being created. */
  pending: number;
  phase: SubthreadsPhase;
  /** One per thread, in the order they were started, then one per thread still being created. */
  segments: Segment[];
  settled: boolean;
  /** Settled ones, with an end: finished, failed, stopped or never run. */
  finished: number;
};

function noCounts(): Record<SubthreadState, number> {
  return { starting: 0, running: 0, attention: 0, completed: 0, failed: 0, cancelled: 0, idle: 0 };
}

export function summarize(threads: readonly Thread[], pending = 0): SubthreadsSummary {
  const counts = noCounts();
  const segments: Segment[] = [];
  for (const thread of threads) {
    const state = subthreadState(thread);
    counts[state] += 1;
    segments.push(state);
  }
  for (let index = 0; index < pending; index++) segments.push("pending");
  const finished = counts.completed + counts.failed + counts.cancelled + counts.idle;
  const settled = pending === 0 && finished === threads.length && threads.length > 0;
  return { total: threads.length + pending, counts, pending, phase: phaseOf(counts, pending, settled), segments, settled, finished };
}

function phaseOf(counts: Record<SubthreadState, number>, pending: number, settled: boolean): SubthreadsPhase {
  if (counts.attention > 0) return "attention";
  if (!settled) return pending > 0 || (counts.starting > 0 && counts.running === 0) ? "spawning" : "running";
  if (counts.failed > 0) return "failed";
  if (counts.cancelled > 0 || counts.idle > 0) return "cancelled";
  return "completed";
}

export type CountPart = { state: SubthreadState; count: number; text: string };

const PART_ORDER: readonly SubthreadState[] = ["attention", "starting", "running", "completed", "failed", "cancelled", "idle"];

const PART_WORD: Record<SubthreadState, string> = {
  attention: "needs attention",
  starting: "starting",
  running: "running",
  completed: "completed",
  failed: "failed",
  cancelled: "cancelled",
  idle: "not started",
};

/**
 * The counts a block's second line is made of, most pressing first: `1 needs approval`,
 * `2 running`, `1 completed`. `threads` names what those waiting for the user wait for.
 */
export function countParts(summary: SubthreadsSummary, threads: readonly Thread[] = []): CountPart[] {
  const waiting = threads.filter((thread) => subthreadState(thread) === "attention");
  const attentionWord =
    waiting.length > 0 && waiting.every((thread) => attentionText(thread) === attentionText(waiting[0]!))
      ? attentionText(waiting[0]!)
      : PART_WORD.attention;
  return PART_ORDER.filter((state) => summary.counts[state] > 0).map((state) => ({
    state,
    count: summary.counts[state],
    text: `${summary.counts[state]} ${state === "attention" ? attentionWord : PART_WORD[state]}`,
  }));
}

/** The Subthreads block's two lines for its phase. */
export function blockText(summary: SubthreadsSummary, threads: readonly Thread[] = []): { title: string; detail: string } {
  const n = summary.total;
  const subthreads = `${n} ${n === 1 ? "subthread" : "subthreads"}`;
  const parts = countParts(summary, threads)
    .map((part) => part.text)
    .join(" · ");
  switch (summary.phase) {
    case "spawning":
      return {
        title: `Creating ${subthreads}`,
        detail: threads.some((thread) => thread.environment) ? "Preparing workspaces" : "Starting agents",
      };
    case "completed":
      return { title: `${subthreads} completed`, detail: n === 1 ? "The agent finished" : "All agents finished" };
    case "failed":
    case "cancelled":
      return { title: `${subthreads} finished`, detail: parts };
    default:
      return { title: subthreads, detail: parts };
  }
}

/**
 * From the first spawn to the last thread settling; open (no end) while any still runs. A
 * spawn's own start counts, so the clock starts with the step that creates them.
 */
export function groupTiming(startedAt: number, threads: readonly Thread[], summary: SubthreadsSummary): { startedAt: number; endedAt?: number } {
  const start = Math.min(startedAt, ...threads.map((thread) => thread.created_at));
  if (!summary.settled) return { startedAt: start };
  const ends = threads.map((thread) => subthreadTiming(thread).endedAt ?? thread.updated_at);
  return { startedAt: start, endedAt: Math.max(start, ...ends) };
}

// --- The spawn steps of a timeline ----------------------------------------------------------

export type SpawnStep = { item: CommandItem; ts: number; endTs?: number };

/** What spawn steps add up to, given the threads the store knows. */
export type SpawnedThreads = {
  threads: Thread[];
  /** Threads a running spawn is still creating, or whose ids are not in the store yet. */
  pending: number;
  startedAt: number;
};

export function spawnedThreads(
  steps: readonly SpawnStep[],
  parent: string,
  known: Readonly<Record<string, Thread>>,
): SpawnedThreads {
  const threads: Thread[] = [];
  let pending = 0;
  for (const step of steps) {
    const ids = spawnedIds(step.item);
    let found = 0;
    for (const id of ids) {
      const thread = known[id];
      if (startedFrom(thread, parent)) {
        if (!threads.includes(thread)) threads.push(thread);
        found += 1;
      } else if (!thread && step.item.status === "pending") {
        // Printed, not listed yet: it is on its way.
        found += 1;
        pending += 1;
      }
    }
    if (step.item.status === "pending") pending += Math.max(0, spawnCount(step.item.command) - Math.max(found, ids.length));
  }
  threads.sort((a, b) => a.created_at - b.created_at);
  return { threads, pending, startedAt: Math.min(...steps.map((step) => step.ts)) };
}

/** Spawn steps in a row shown as one Subthreads block. */
export type SpawnGroup = {
  kind: "subthreads";
  key: string;
  entries: readonly ItemEntry[];
};

/** The group last made of each first spawn, given again while it holds the same ones, as `groupSteps` does. */
const spawnGroups = new WeakMap<ItemEntry, SpawnGroup>();

function spawnGroup(entries: readonly ItemEntry[]): SpawnGroup {
  const first = entries[0]!;
  let group = spawnGroups.get(first);
  if (!group || !sameEntries(group.entries, entries)) {
    group = { kind: "subthreads", key: `subthreads:${first.key}`, entries };
    spawnGroups.set(first, group);
  }
  return group;
}

function isSilent(entry: Entry): boolean {
  return entry.kind === "item" && entry.item.type === "reasoning" && entry.item.text.trim() === "";
}

/**
 * `rows` with each run of spawn steps, one after another, put into one group: an agent that
 * starts three threads with three commands made one decision. Thinking with nothing to show
 * between them does not split a run.
 */
export function groupSpawns<Row extends TimelineRow>(rows: readonly Row[]): (Row | SpawnGroup)[] {
  const out: (Row | SpawnGroup)[] = [];
  let run: ItemEntry[] = [];
  let skipped: Row[] = [];
  const flush = () => {
    if (run.length > 0) out.push(spawnGroup(run));
    out.push(...skipped);
    run = [];
    skipped = [];
  };
  for (const row of rows) {
    if (row.kind === "item" && isSpawnItem(row.item)) {
      // Silent thinking inside a run is dropped: it draws nothing.
      skipped = [];
      run.push(row);
      continue;
    }
    if (run.length > 0 && isSilent(row as Entry)) {
      skipped.push(row);
      continue;
    }
    flush();
    out.push(row);
  }
  flush();
  return out;
}

// --- The activity bar -----------------------------------------------------------------------

/** How long the bar says the threads it waited on all completed, before it goes. */
export const COMPLETED_SHOWN_MS = 4000;

export type ActivityTone = "running" | "attention" | "done" | "failed" | "muted";

export type Activity =
  | {
      kind: "spawn";
      key: string;
      threads: Thread[];
      pending: number;
      startedAt: number;
    }
  | {
      kind: "wait";
      key: string;
      threads: Thread[];
      /** Ids it waits on the store does not know: counted, not shown. */
      unknown: number;
      /** The agent waits on them (`qcc thread wait`), rather than they work on their own. */
      waiting: boolean;
      /** The agent's background tasks that do the waiting. */
      tasks: AgentWait[];
      startedAt: number;
      /** Set once the wait is over. */
      endedAt?: number;
    }
  | { kind: "environment"; key: string; state: "pending" | "failed" }
  | { kind: "interaction"; key: string; approvals: number; questions: number }
  | { kind: "background"; key: string; waits: BackgroundWait[] }
  /** Tasks the user stopped while the agent rests: it hears of them with its next message. */
  | { kind: "stopped"; key: string; tasks: readonly StoppedTask[] };

export type BackgroundWait = {
  wait: AgentWait;
  startedAt?: number;
  command?: string;
  /** The timeline entry that started it, to lead the user there. */
  entryKey?: string;
};

/** The entries of the turn under way: after the last message of the user. */
function currentTurn(entries: readonly Entry[]): readonly Entry[] {
  const start = entries.findLastIndex((entry) => entry.kind === "user" && !entry.queued);
  return start < 0 ? entries : entries.slice(start + 1);
}

/** A shorter id says nothing when an output has it. */
export const MIN_WAIT_ID = 3;

/**
 * The agent's wait on the task a step started. Steps from before items named their task
 * said its id in their output.
 */
export function backgroundWait(item: Item, waits: readonly AgentWait[]): AgentWait | undefined {
  const { task } = item;
  if (task) return waits.find((wait) => wait.id === task.id);
  if (item.type !== "command") return undefined;
  const output = item.output ?? "";
  return output ? waits.find((wait) => wait.id.length >= MIN_WAIT_ID && output.includes(wait.id)) : undefined;
}

/**
 * The timeline entry that started a background task. A sub-agent's call names its task
 * (`subagent.wait`); a monitor from before items did said its id in its output.
 */
export function startedBy(entries: readonly Entry[], wait: AgentWait): ItemEntry | undefined {
  return entries.find((entry): entry is ItemEntry => {
    if (entry.kind !== "item") return false;
    const { item } = entry;
    if (item.task) return item.task.id === wait.id;
    if (item.type === "command") return backgroundWait(item, [wait]) !== undefined;
    if (item.type !== "tool") return false;
    if (item.subagent) return item.subagent.wait === wait.id;
    return wait.kind === "monitor" && wait.id.length >= MIN_WAIT_ID && (item.output ?? "").includes(wait.id);
  });
}

export type ActivityInput = {
  thread: Thread;
  entries: readonly Entry[];
  /** Every thread the store knows, by id. */
  threads: Readonly<Record<string, Thread>>;
  now: number;
  /** Keys of failures the user put away. */
  dismissed?: ReadonlySet<string>;
};

/**
 * What the thread is busy with in the background, most pressing first, by the rules of the
 * design:
 *
 * - a spawn under way shows while it runs;
 * - the thread's own subthreads (started from it, not archived) show by their state, whether
 *   or not the agent waits on them: one group with each one's progress, listed while any is
 *   unfinished; a thread waiting for the user counts as unfinished. The agent waiting
 *   (`qcc thread wait`, in the foreground or as a background command, from any turn) only
 *   words the title, and such a background command is no task of its own in the bar;
 * - once they all settled the group says so: completed for `COMPLETED_SHOWN_MS`, then it
 *   goes; if one failed or was stopped it stays until the user puts it away or sends the next
 *   message. What settled before that message is not listed;
 * - besides threads: the worktree being prepared (or failed), the agent asking the user, and
 *   what the agent itself says it waits on (`thread.waits`: background commands, monitors,
 *   timers);
 * - the background tasks the user stopped, until the agent is told of them or the user puts
 *   the line away.
 */
export function backgroundActivities(input: ActivityInput): Activity[] {
  const { thread, threads, now } = input;
  const dismissed = input.dismissed ?? new Set<string>();
  const waits = thread.waits ?? [];
  const turn = currentTurn(input.entries);
  const activities: Activity[] = [];
  const claimed = new Set<string>();
  const shown = new Set<string>();

  const spawning = turn.filter(
    (entry): entry is ItemEntry => entry.kind === "item" && entry.item.status === "pending" && isSpawnItem(entry.item),
  );
  if (spawning.length > 0) {
    const steps = spawning.map((entry) => ({ item: entry.item as CommandItem, ts: entry.ts }));
    const spawned = spawnedThreads(steps, thread.id, threads);
    activities.push({ kind: "spawn", key: `spawn:${spawning[0]!.key}`, ...spawned });
    for (const child of spawned.threads) shown.add(child.id);
  }

  // The agent's own waits, from any turn: a background `qcc thread wait` is the same wait
  // while its task stands, whatever the user said since.
  const waitedSet = new Set<string>();
  let waitStart: number | undefined;
  for (const entry of input.entries) {
    if (entry.kind !== "item" || !isWaitItem(entry.item)) continue;
    const background = backgroundWait(entry.item, waits);
    if (entry.item.status !== "pending" && !background) continue;
    if (background) claimed.add(background.id);
    for (const id of waitedIds(entry.item.command) ?? []) waitedSet.add(id);
    waitStart = Math.min(waitStart ?? entry.ts, entry.ts);
  }
  const waiting = waitStart !== undefined;
  const tasks = waits.filter((wait) => claimed.has(wait.id));
  const children = new Map<string, Thread>();
  for (const child of Object.values(threads)) {
    if (startedFrom(child, thread.id) && !child.archived && !shown.has(child.id)) children.set(child.id, child);
  }
  let unknown = 0;
  for (const id of waitedSet) {
    const child = threads[id];
    if (!child) unknown += 1;
    else if (!child.hidden && !shown.has(id)) children.set(id, child);
  }
  // What settled before the user's latest message was left behind by it.
  const lastUser = input.entries.findLast((entry) => entry.kind === "user" && !entry.queued);
  const since = lastUser?.ts ?? 0;
  const endOf = (child: Thread) => subthreadTiming(child).endedAt ?? child.updated_at;
  const members = [...children.values()]
    .filter((child) => {
      const state = subthreadState(child);
      if (!isSettled(state)) return true;
      return endOf(child) >= since && (state !== "idle" || waitedSet.has(child.id));
    })
    .sort((a, b) => a.created_at - b.created_at);
  if (members.length > 0 || unknown > 0) {
    const summary = summarize(members);
    const startedAt = Math.min(waitStart ?? Infinity, ...members.map((child) => child.created_at));
    if (!summary.settled || unknown > 0) {
      activities.push({ kind: "wait", key: "subthreads", threads: members, unknown, waiting, tasks, startedAt });
    } else {
      // A failure stays until the user puts it away; the key names what failed, so a later
      // failure is not put away with it.
      const key = `subthreads:${members.map((child) => child.id).join(",")}`;
      const endedAt = Math.max(...members.map(endOf));
      const failed = summary.counts.failed > 0 || summary.counts.cancelled > 0;
      if (!dismissed.has(key) && (failed || now - endedAt < COMPLETED_SHOWN_MS)) {
        activities.push({ kind: "wait", key, threads: members, unknown, waiting, tasks, startedAt, endedAt });
      }
    }
  }

  const environment = thread.environment?.state;
  if (environment === "failed") activities.push({ kind: "environment", key: "environment", state: "failed" });
  else if (environment === "pending" && thread.status === "active")
    activities.push({ kind: "environment", key: "environment", state: "pending" });

  const pending = thread.pending_interactions ?? [];
  if (pending.length > 0) {
    const approvals = pending.filter((interaction) => interaction.request.type === "approval").length;
    activities.push({ kind: "interaction", key: "interaction", approvals, questions: pending.length - approvals });
  }

  const own = waits.filter((wait) => !claimed.has(wait.id));
  if (own.length > 0) {
    activities.push({
      kind: "background",
      key: "background",
      waits: own.map((wait) => {
        const entry = startedBy(input.entries, wait);
        return {
          wait,
          startedAt: entry?.ts,
          command: entry?.item.type === "command" ? commandLabel(entry.item.command) : undefined,
          entryKey: entry?.key,
        };
      }),
    });
  }

  const stopped = untoldStops(thread);
  // Another task stopped later is news again.
  const stoppedKey = `stopped:${stopped.map((task) => task.id).join(",")}`;
  if (stopped.length > 0 && !dismissed.has(stoppedKey)) activities.push({ kind: "stopped", key: stoppedKey, tasks: stopped });

  return activities.sort((a, b) => rank(a) - rank(b));
}

export function activityTone(activity: Activity): ActivityTone {
  switch (activity.kind) {
    case "spawn":
      return "running";
    case "wait": {
      const summary = summarize(activity.threads);
      if (summary.phase === "attention") return "attention";
      if (!waitOver(activity, summary)) return "running";
      if (summary.counts.failed > 0) return "failed";
      return summary.counts.cancelled > 0 || summary.counts.idle > 0 ? "muted" : "done";
    }
    case "interaction":
      return "attention";
    case "environment":
      return activity.state === "failed" ? "failed" : "running";
    case "background":
      return "running";
    case "stopped":
      return "muted";
  }
}

const TONE_RANK: Record<ActivityTone, number> = { failed: 0, attention: 1, running: 2, done: 3, muted: 4 };
const KIND_RANK: Record<Activity["kind"], number> = { wait: 0, spawn: 1, environment: 2, interaction: 3, background: 4, stopped: 5 };

function rank(activity: Activity): number {
  return TONE_RANK[activityTone(activity)] * 10 + KIND_RANK[activity.kind];
}

function count(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** Every thread settled, even if the command has not returned yet: nothing is left to wait for. */
function waitOver(activity: Extract<Activity, { kind: "wait" }>, summary: SubthreadsSummary): boolean {
  return activity.endedAt !== undefined || (summary.settled && activity.unknown === 0);
}

/** The bar's line for an activity. */
export function activityTitle(activity: Activity): string {
  switch (activity.kind) {
    case "spawn":
      return `Spawning ${count(activity.threads.length + activity.pending, "subthread")}`;
    case "wait": {
      const summary = summarize(activity.threads);
      const left = activity.threads.length - summary.finished + activity.unknown;
      if (summary.counts.attention > 0) return `${count(summary.counts.attention, "subthread")} ${summary.counts.attention === 1 ? "needs" : "need"} attention`;
      if (!waitOver(activity, summary))
        return activity.waiting ? `Waiting on ${count(left, "subthread")}` : `${count(left, "subthread")} running`;
      if (summary.counts.failed > 0) return `${count(summary.counts.failed, "subthread")} failed`;
      if (summary.counts.cancelled + summary.counts.idle > 0)
        return `${count(summary.counts.cancelled + summary.counts.idle, "subthread")} did not finish`;
      return activity.threads.length === 1 ? "The subthread completed" : "All subthreads completed";
    }
    case "environment":
      return activity.state === "failed" ? "Worktree preparation failed" : "Preparing worktree";
    case "interaction":
      return activity.approvals > 0 ? "Waiting for approval" : "Waiting for your answer";
    case "background": {
      if (activity.waits.length > 1) return count(activity.waits.length, "background task");
      const { wait, command } = activity.waits[0]!;
      if (wait.kind !== "command") return wait.label || "Waiting in the background";
      if (command) return `Running ${command}`;
      return taskLabel(wait) || "Waiting for background command";
    }
    case "stopped":
      return stoppedTitle(activity.tasks);
  }
}

/** Threads an activity is about, for its segments and its rows. */
export function activityThreads(activity: Activity): readonly Thread[] {
  return activity.kind === "spawn" || activity.kind === "wait" ? activity.threads : [];
}

/** The time an activity's clock counts from, if it has one. */
export function activityTiming(activity: Activity): { startedAt: number; endedAt?: number } | null {
  switch (activity.kind) {
    case "spawn":
      return { startedAt: activity.startedAt };
    case "wait":
      return { startedAt: activity.startedAt, endedAt: activity.endedAt };
    case "background": {
      const starts = activity.waits.map((entry) => entry.startedAt).filter((at): at is number => at !== undefined);
      return starts.length > 0 ? { startedAt: Math.min(...starts) } : null;
    }
    default:
      return null;
  }
}

/** Kept until the user puts it away: a failure, and what they stopped. */
export function isDismissible(activity: Activity): boolean {
  if (activity.kind === "stopped") return true;
  return activity.kind === "wait" && activity.endedAt !== undefined && activityTone(activity) !== "done";
}

/** Rows rendered by a Subthreads block or the bar, whichever kind they are. */
export type SubthreadsRow = TimelineRow | SpawnGroup;
