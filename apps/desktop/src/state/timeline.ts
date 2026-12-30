// Pure: the same events give the same entries, live or replayed from the journal.

import type {
  Attachment,
  Compaction,
  InputOrigin,
  InteractionId,
  InteractionRequest,
  InteractionResolution,
  Item,
  RestoredFiles,
  ThreadEvent,
  UsageSnapshot,
} from "../api/protocol.gen";
import { type Turns, applyTurns, emptyTurns, markRewound } from "./fork";
import { ranTask } from "./stops";
import { type ThreadStats, applyStats, emptyStats } from "./stats";

export type Entry =
  | {
      kind: "user";
      key: string;
      ts: number;
      text: string;
      /** What qcc told the agent along with the message. */
      notes: readonly string[];
      attachments: readonly Attachment[];
      steered: boolean;
      /** Waiting for the running turn to end. */
      queued: boolean;
      queueId?: string;
      /** Set when qcc wrote the message itself. */
      origin?: InputOrigin;
    }
  /** `endTs`: when the item settled, once it has. `stoppedTs`: when the user had its task stopped. */
  | { kind: "item"; key: string; ts: number; endTs?: number; stoppedTs?: number; item: Item }
  | {
      kind: "interaction";
      key: string;
      ts: number;
      id: InteractionId;
      request: InteractionRequest;
      resolution?: InteractionResolution;
    }
  | { kind: "notice"; key: string; ts: number; level: "info" | "warning" | "error"; text: string }
  /** The user started the conversation afresh; what is above it is an earlier one. */
  | { kind: "conversation"; key: string; ts: number }
  /**
   * The user took the thread back to the end of turn `number`: the entries after `afterSeq`
   * and before this one are what the agent no longer knows, unless the rewind was undone.
   */
  | {
      kind: "rewind";
      key: string;
      ts: number;
      seq: number;
      number: number;
      afterSeq: number;
      files?: RestoredFiles;
      undone: boolean;
    };

export type ItemEntry = Extract<Entry, { kind: "item" }>;
export type RewindEntry = Extract<Entry, { kind: "rewind" }>;

export function sameEntries(a: readonly ItemEntry[], b: readonly ItemEntry[]): boolean {
  return a.length === b.length && a.every((entry, index) => entry === b[index]);
}

export type Timeline = {
  lastSeq: number;
  entries: readonly Entry[];
  turnOpen: boolean;
  /** When the message was sent that no turn has begun for yet. */
  awaited?: number;
  /** When anything last came from the agent, or was sent to it. */
  heardAt?: number;
  usage?: UsageSnapshot;
  stats: ThreadStats;
  /** Where each ended turn's session stood, for forking the thread from it. */
  turns: Turns;
  /** Sub-agents' steps, kept out of `entries`, in order under the id of the call that runs each. */
  steps: Readonly<Record<string, readonly ItemEntry[]>>;
  /** The call each step is under. */
  stepOf: Readonly<Record<string, string>>;
  /** The sequence number each entry began at, by its key. */
  seqOf: Readonly<Record<string, number>>;
  /** The rewind that can still be undone: nothing has happened to the conversation since. */
  undoableRewind?: number;
};

export const emptyTimeline: Timeline = {
  lastSeq: 0,
  entries: [],
  turnOpen: false,
  stats: emptyStats,
  turns: emptyTurns,
  steps: {},
  stepOf: {},
  seqOf: {},
};

function replaceLast(
  entries: readonly Entry[],
  matches: (entry: Entry) => boolean,
  update: (entry: Entry) => Entry | null,
): readonly Entry[] | null {
  for (let index = entries.length - 1; index >= 0; index--) {
    const entry = entries[index]!;
    if (!matches(entry)) continue;
    const next = entries.slice();
    const updated = update(entry);
    if (updated) next[index] = updated;
    else next.splice(index, 1);
    return next;
  }
  return null;
}

/** Events that tell of the agent; the rest are the user's and qcc's own. */
const HEARD = /^(?:input\/submitted|(?:turn|item|session|usage|context|interaction|provider)\/)/;

/** Whether a message still waits for its turn after `event`. */
function awaitedAfter(awaited: number | undefined, turnOpen: boolean, event: ThreadEvent): number | undefined {
  switch (event.type) {
    case "input/submitted":
      return turnOpen ? undefined : event.ts;
    case "turn/started":
    case "turn/completed":
    case "session/ended":
    case "provider/error":
    case "environment/failed":
    case "thread/reset":
    case "thread/archived":
      return undefined;
    default:
      return awaited;
  }
}

const isItem = (id: string) => (entry: Entry) => entry.kind === "item" && entry.item.id === id;
const isQueued = (queueId: string) => (entry: Entry) =>
  entry.kind === "user" && entry.queued && entry.queueId === queueId;

/** Events already seen are ignored, so replays are harmless. */
export function applyEvent(timeline: Timeline, event: ThreadEvent): Timeline {
  if (event.seq <= timeline.lastSeq) return timeline;
  const key = String(event.seq);
  const { ts } = event;
  let { entries, turnOpen, usage, steps, stepOf, seqOf, undoableRewind } = timeline;
  /** `missing`: what to add when the step is not there. */
  const updateStep = (parent: string, id: string, update: (entry: ItemEntry) => ItemEntry, missing?: ItemEntry) => {
    const list = steps[parent] ?? [];
    const index = list.findLastIndex((entry) => entry.item.id === id);
    if (index < 0 && !missing) return;
    const next = list.slice();
    if (index >= 0) next[index] = update(list[index]!);
    else next.push(missing!);
    steps = { ...steps, [parent]: next };
  };
  const push = (entry: Entry) => {
    entries = [...entries, entry];
    seqOf = { ...seqOf, [entry.key]: event.seq };
  };
  const notice = (level: "info" | "warning" | "error", text: string) =>
    push({ kind: "notice", key, ts, level, text });

  switch (event.type) {
    case "input/submitted": {
      if (event.queue_id) entries = replaceLast(entries, isQueued(event.queue_id), () => null) ?? entries;
      push({
        kind: "user",
        key,
        ts,
        text: event.text,
        notes: event.notes ?? [],
        attachments: event.attachments ?? [],
        steered: event.steered ?? false,
        queued: false,
        ...(event.origin ? { origin: event.origin } : {}),
      });
      break;
    }
    case "input/queued":
      push({
        kind: "user",
        key,
        ts,
        text: event.text,
        notes: event.notes ?? [],
        attachments: event.attachments ?? [],
        steered: false,
        queued: true,
        queueId: event.queue_id,
        ...(event.origin ? { origin: event.origin } : {}),
      });
      break;
    case "input/dropped":
      entries = replaceLast(entries, isQueued(event.queue_id), () => null) ?? entries;
      break;
    case "turn/started":
      turnOpen = true;
      undoableRewind = undefined;
      break;
    case "turn/completed":
      turnOpen = false;
      if (event.status === "failed") notice("error", event.error ?? "The turn failed");
      else if (event.status === "interrupted") notice("info", "Interrupted");
      break;
    case "item/started": {
      const { item } = event;
      if (item.parent) {
        stepOf = { ...stepOf, [item.id]: item.parent };
        steps = { ...steps, [item.parent]: [...(steps[item.parent] ?? []), { kind: "item", key: item.id, ts, item }] };
      } else push({ kind: "item", key: item.id, ts, item });
      break;
    }
    case "item/text/delta": {
      const { text } = event;
      const parent = stepOf[event.item_id];
      if (parent) {
        updateStep(parent, event.item_id, (entry) =>
          "text" in entry.item ? { ...entry, item: { ...entry.item, text: entry.item.text + text } } : entry,
        );
        break;
      }
      entries =
        replaceLast(entries, isItem(event.item_id), (entry) => {
          if (entry.kind !== "item" || !("text" in entry.item)) return entry;
          return { ...entry, item: { ...entry.item, text: entry.item.text + text } };
        }) ?? entries;
      break;
    }
    case "item/completed": {
      const { item } = event;
      if (item.parent) {
        if (!stepOf[item.id]) stepOf = { ...stepOf, [item.id]: item.parent };
        updateStep(item.parent, item.id, (entry) => ({ ...entry, item, endTs: ts }), {
          kind: "item",
          key: item.id,
          ts,
          endTs: ts,
          item,
        });
        break;
      }
      const replaced = replaceLast(entries, isItem(item.id), (entry) => ({ ...entry, item, endTs: ts }) as Entry);
      if (replaced) entries = replaced;
      else push({ kind: "item", key: item.id, ts, endTs: ts, item });
      break;
    }
    case "item/task": {
      const { item_id: id, task } = event;
      const assign = (entry: ItemEntry): ItemEntry => ({ ...entry, item: { ...entry.item, task } });
      const parent = stepOf[id];
      if (parent) updateStep(parent, id, assign);
      else entries = replaceLast(entries, isItem(id), (entry) => assign(entry as ItemEntry)) ?? entries;
      break;
    }
    case "task/stopped": {
      const { task } = event;
      const ran = (entry: Entry) => entry.kind === "item" && ranTask(entry.item, task);
      const mark = (entry: ItemEntry): ItemEntry => ({ ...entry, stoppedTs: ts });
      const parent = task.item_id ? stepOf[task.item_id] : undefined;
      if (parent && task.item_id) updateStep(parent, task.item_id, mark);
      else entries = replaceLast(entries, ran, (entry) => mark(entry as ItemEntry)) ?? entries;
      break;
    }
    case "usage/updated":
      usage = event.usage;
      break;
    case "session/compacted":
      notice("info", compactionText(event.compaction));
      break;
    case "thread/reset":
      push({ kind: "conversation", key, ts });
      usage = undefined;
      undoableRewind = undefined;
      break;
    case "thread/rewound":
      push({
        kind: "rewind",
        key,
        ts,
        seq: event.seq,
        number: event.number,
        afterSeq: event.turn_seq,
        files: event.files ?? undefined,
        undone: false,
      });
      undoableRewind = event.seq;
      break;
    case "thread/rewind-undone": {
      const rewind = String(event.rewind_seq);
      entries =
        replaceLast(
          entries,
          (entry) => entry.kind === "rewind" && entry.key === rewind,
          (entry) => ({ ...entry, undone: true }) as Entry,
        ) ?? entries;
      notice("info", event.files ? "The rewind was undone, and the files are back as they were before it" : "The rewind was undone");
      undoableRewind = undefined;
      break;
    }
    case "interaction/requested":
      push({ kind: "interaction", key, ts, id: event.interaction_id, request: event.request });
      break;
    case "interaction/resolved": {
      const { interaction_id: id, resolution } = event;
      entries =
        replaceLast(
          entries,
          (entry) => entry.kind === "interaction" && entry.id === id,
          (entry) => ({ ...entry, resolution }) as Entry,
        ) ?? entries;
      break;
    }
    case "session/started":
      if (event.resumed) notice("info", "Session resumed");
      break;
    case "session/ended":
      if (event.reason) notice("info", `Session ended: ${event.reason}`);
      break;
    case "thread/permission-mode":
      notice("info", `Permission mode: ${event.permission_mode ?? "agent default"}`);
      break;
    case "resume/scheduled":
      notice("warning", `The ${event.window} usage limit ran out; the thread continues at ${new Date(event.at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`);
      break;
    case "resume/cancelled":
      notice("info", "Waiting for the usage limit was cancelled");
      break;
    case "thread/auto-resume":
      notice("info", `Resume after a usage limit: ${event.enabled == null ? "as in the settings" : event.enabled ? "on" : "off"}`);
      break;
    case "thread/agent":
      undoableRewind = undefined;
      notice("info", `Agent: ${event.provider}${event.model ? `, model ${event.model}` : ", default model"}`);
      break;
    case "thread/archived":
      notice("info", "Thread archived");
      break;
    case "environment/attached":
      undoableRewind = undefined;
      notice("info", event.environment.carry_changes
        ? "Moving into a worktree, with the uncommitted changes…"
        : "Moving into a worktree…");
      break;
    case "environment/detached":
      notice("error", `Could not move into a worktree: ${event.message}`);
      break;
    case "environment/preparing":
      notice("info", "Preparing the environment…");
      break;
    case "environment/cloning":
      notice("info", "Cloning the repository…");
      break;
    case "environment/ready":
      notice("info", "The environment is ready");
      break;
    case "environment/failed":
      notice("error", `Environment failed: ${event.message}`);
      break;
    case "environment/removed":
      notice("info", "Environment removed");
      break;
    case "provider/error":
      notice("error", event.message);
      break;
    case "provider/warning":
      notice("warning", event.message);
      break;
    // Shown from the thread itself; a refusal is the answer to who asked.
    case "review/attached":
    case "review/viewed":
    case "review/ended":
    case "review/question":
    case "review/findings_added":
    case "review/approved":
    case "task/stopping":
    case "task/stop-failed":
    case "thread/created":
    case "thread/status":
    case "session/identified":
    case "provider/unhandled":
      break;
  }
  return {
    lastSeq: event.seq,
    entries,
    turnOpen,
    awaited: awaitedAfter(timeline.awaited, timeline.turnOpen, event),
    heardAt: HEARD.test(event.type) ? ts : timeline.heardAt,
    usage,
    stats: applyStats(timeline.stats, event),
    turns: applyTurns(timeline.turns, event),
    steps,
    stepOf,
    seqOf,
    undoableRewind,
  };
}

export function applyEvents(timeline: Timeline, events: readonly ThreadEvent[]): Timeline {
  return events.reduce(applyEvent, timeline);
}

export type QueuedMessage = { queueId: string; text: string; attachments: readonly Attachment[] };

export function queuedMessages(timeline: Timeline | undefined): QueuedMessage[] {
  const queued: QueuedMessage[] = [];
  for (const entry of timeline?.entries ?? []) {
    if (entry.kind === "user" && entry.queued && entry.queueId) {
      queued.push({ queueId: entry.queueId, text: entry.text, attachments: entry.attachments });
    }
  }
  return queued;
}

function compactionText(compaction: Compaction): string {
  const what = compaction.automatic ? "The agent compacted its context" : "Context compacted";
  const { tokens_before: before, tokens_after: after } = compaction;
  if (before == null || after == null) return what;
  return `${what}: ${before.toLocaleString("en")} → ${after.toLocaleString("en")} tokens`;
}

/** The index after the latest conversation divider, or 0. */
export function conversationStart(entries: readonly Entry[]): number {
  for (let index = entries.length - 1; index >= 0; index--) {
    if (entries[index]!.kind === "conversation") return index + 1;
  }
  return 0;
}

export function earlierConversations(entries: readonly Entry[]): number {
  return entries.filter((entry) => entry.kind === "conversation").length;
}

/**
 * A fork's context: the origin's latest conversation up to the fork, without its queued
 * messages. What the origin's agent left running is not the fork's: it does not run here.
 */
export function forkedEntries(origin: Timeline): Entry[] {
  return origin.entries
    .slice(conversationStart(origin.entries))
    .filter((entry) => !(entry.kind === "user" && entry.queued))
    .map((entry) =>
      entry.kind === "item" && entry.item.status === "pending"
        ? { ...entry, endTs: entry.ts, item: { ...entry.item, status: "completed" } }
        : entry,
    );
}

/** The rewind that took each entry out of the conversation, by entry key; rewinds undone count for nothing. */
export function rewoundEntries(timeline: Timeline): ReadonlyMap<string, string> {
  const marks = new Map<string, number>();
  const rewinds = timeline.entries.filter((entry): entry is RewindEntry => entry.kind === "rewind" && !entry.undone);
  for (const rewind of rewinds) {
    for (const entry of timeline.entries) {
      const seq = timeline.seqOf[entry.key];
      if (seq === undefined || entry.kind === "rewind") continue;
      const mark = markRewound(seq, marks.get(entry.key), rewind.afterSeq, rewind.seq);
      if (mark === undefined) marks.delete(entry.key);
      else marks.set(entry.key, mark);
    }
  }
  return new Map([...marks].map(([key, seq]) => [key, String(seq)]));
}
