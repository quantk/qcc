// Questions about a change under review. Each is a hidden thread under the review's: its
// projection says how it stands, its timeline what was asked and answered.

import type { ProviderId, Settings, Thread, ThreadId } from "../api/protocol.gen";
import { relativePath, tailPath } from "../util/format";
import type { AgentChoice, NewThreadMemory } from "./newThread";
import { waitsForReset } from "./resume";
import { attentionOf } from "./selectors";
import type { StatusTone } from "./status";
import type { Entry, ItemEntry, Timeline } from "./timeline";

/** Sent as they read. */
export const PRESETS = ["Explain", "Who calls this?", "What breaks?", "How was it before?"] as const;
/** Without lines there is no "this" to call. */
export const CHANGE_PRESETS = PRESETS.filter((text) => text !== "Who calls this?");

export function questionsOf(threads: Readonly<Record<ThreadId, Thread>>, review: ThreadId): Thread[] {
  // Archived with their review they are still read in it, but for those deleted before.
  const archived = threads[review]?.archived ?? false;
  return Object.values(threads)
    .filter(({ parent, question, ...thread }) => question && parent === review && (archived ? !question.deleted : !thread.archived))
    .sort((a, b) => a.created_at - b.created_at || (a.id < b.id ? -1 : 1));
}

export type QuestionState = "working" | "waiting" | "limited" | "failed" | "stopped" | "answered" | "done";

export function questionState(thread: Thread): QuestionState {
  const attention = attentionOf(thread);
  if (attention === "waiting") return "waiting";
  if (attention === "active") return "working";
  if (waitsForReset(thread)) return "limited";
  if (attention === "failed") return thread.question?.done ? "done" : "failed";
  // Asked, and the agent is still starting.
  if ((thread.queued_inputs ?? 0) > 0 || !thread.last_turn_status) return "working";
  if (thread.question?.done) return "done";
  return thread.last_turn_status === "interrupted" ? "stopped" : "answered";
}

export const questionLabel: Record<QuestionState, string> = {
  working: "The agent is working on it",
  waiting: "The agent waits for your answer",
  limited: "Waits for the usage limit to reset",
  failed: "Failed",
  stopped: "Stopped",
  answered: "Answered",
  done: "Got it",
};

export const questionTone: Record<QuestionState, StatusTone> = {
  working: "running",
  waiting: "waiting",
  limited: "waiting",
  failed: "failed",
  stopped: "muted",
  answered: "ready",
  done: "muted",
};

const PRESSING: readonly QuestionState[] = ["waiting", "failed", "limited", "working", "answered", "stopped", "done"];

/** The one the user should know of first; null of none. */
export function mostPressing(states: readonly QuestionState[]): QuestionState | null {
  return PRESSING.find((state) => states.includes(state)) ?? null;
}

/** How many questions each file has, and the most pressing one with its state. */
export function fileQuestions(questions: readonly Thread[]): Map<string, { count: number; state: QuestionState; first: Thread }> {
  const files = new Map<string, { count: number; state: QuestionState; first: Thread }>();
  for (const thread of questions) {
    const path = thread.question?.place?.path;
    if (!path) continue;
    const state = questionState(thread);
    const known = files.get(path);
    if (!known) files.set(path, { count: 1, state, first: thread });
    else {
      known.count += 1;
      if (PRESSING.indexOf(state) < PRESSING.indexOf(known.state)) Object.assign(known, { state, first: thread });
    }
  }
  return files;
}

export type Exchange = {
  key: string;
  asked: string;
  /** Waits for the answer before it to end; it can be taken back by this id. */
  queueId?: string;
  /** What the agent did before it answered. */
  steps: ItemEntry[];
  /** What it said last; while it works, only if it does nothing after it. */
  answer: string;
  /** Requests the user has not answered. */
  requests: Extract<Entry, { kind: "interaction" }>[];
  error?: string;
};

const textOf = ({ item }: ItemEntry): string => ("text" in item ? item.text : "");

/**
 * The answer is what the agent said last, in one message or several. What it said before a step
 * was about that step; while it works, so is what it said before the latest one.
 */
function splitWork(work: readonly ItemEntry[], working: boolean): Pick<Exchange, "steps" | "answer"> {
  const said = (entry: ItemEntry) => entry.item.type === "agentMessage";
  const end = work.findLastIndex(said);
  if (end < 0 || (working && work.slice(end + 1).some(({ item }) => item.type !== "reasoning"))) {
    return { steps: [...work], answer: "" };
  }
  let from = end;
  while (from > 0 && said(work[from - 1]!)) from--;
  return {
    steps: [...work.slice(0, from), ...work.slice(end + 1)],
    answer: work.slice(from, end + 1).map(textOf).join("\n\n").trim(),
  };
}

/** The conversation as questions with their answers; those queued come last. */
export function exchangesOf(timeline: Timeline): Exchange[] {
  const asked: { exchange: Exchange; work: ItemEntry[] }[] = [];
  const queued: Exchange[] = [];
  for (const entry of timeline.entries) {
    if (entry.kind === "user") {
      const exchange: Exchange = { key: entry.key, asked: entry.text, steps: [], answer: "", requests: [] };
      if (entry.queued) queued.push({ ...exchange, queueId: entry.queueId });
      else asked.push({ exchange, work: [] });
      continue;
    }
    const last = asked.at(-1);
    if (!last) continue;
    if (entry.kind === "item") last.work.push(entry);
    else if (entry.kind === "interaction" && !entry.resolution) last.exchange.requests.push(entry);
    else if (entry.kind === "notice" && entry.level === "error") last.exchange.error = entry.text;
  }
  const latest = asked.at(-1);
  return [
    ...asked.map(({ exchange, work }) => ({
      ...exchange,
      ...splitWork(work, timeline.turnOpen && exchange === latest?.exchange),
    })),
    ...queued,
  ];
}

/** The files named in a row, not to run off the line. */
const NAMED = 3;

/** What the agent does now, or did last. */
export function workLine(steps: readonly ItemEntry[], cwd: string): string {
  const item = steps.at(-1)?.item;
  if (!item) return "";
  switch (item.type) {
    case "fileRead": {
      const paths: string[] = [];
      for (let index = steps.length - 1; index >= 0; index--) {
        const step = steps[index]!.item;
        if (step.type === "reasoning") continue;
        if (step.type !== "fileRead") break;
        const path = tailPath(relativePath(step.path, cwd), 48);
        if (!paths.includes(path)) paths.unshift(path);
      }
      const more = paths.length - NAMED;
      return `Reading ${paths.slice(-NAMED).join(", ")}${more > 0 ? ` and ${more} more` : ""}`;
    }
    case "search":
      return `Searching for ${item.query}`;
    case "command":
      return `Running ${item.command}`;
    case "fileChange":
      return `Editing ${tailPath(relativePath(item.path, cwd), 48)}`;
    case "tool":
      return `Using ${item.name}`;
    default:
      return "Thinking…";
  }
}

/** The agent last picked for a review, with its model and effort. */
export type ReviewAgent = { provider: ProviderId; model: string | null; effort: string | null };

/** Where this window's storage keeps it. */
export const REVIEW_AGENT = "qcc.review-agent";

export function readReviewAgent(raw: unknown): ReviewAgent | null {
  const { provider, model, effort } = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  if (typeof provider !== "string" || !provider) return null;
  const text = (value: unknown) => (typeof value === "string" && value ? value : null);
  return { provider, model: text(model), effort: text(effort) };
}

/** As a new thread's choices, with the one made for reviews over them. */
export function reviewMemory(memory: NewThreadMemory, picked: ReviewAgent | null): NewThreadMemory {
  if (!picked) return memory;
  const choice: AgentChoice = { model: picked.model, effort: picked.effort, mode: "" };
  return { ...memory, provider: picked.provider, agents: { ...memory.agents, [picked.provider]: choice } };
}

/** The agent picked for reviews is wanted before the default of the settings. */
export function reviewSettings(settings: Settings | undefined, picked: ReviewAgent | null): Settings | undefined {
  return settings && picked ? { ...settings, default_provider: picked.provider } : settings;
}
