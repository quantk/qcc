// Pure: what the line of the work under way says: the step the agent is at, the last thing it
// wrote, and that nothing has come for too long.

import type { Item } from "../api/protocol.gen";
import { relativePath } from "../util/format";
import { placeLabel, readPlace } from "./filePaths";
import { lastLine } from "./liveOutput";
import type { ItemEntry } from "./timeline";
import { inProgress } from "./traceGroups";

/** A command that prints nothing for this long may hang; builds and tests are quiet for a minute or two. */
export const COMMAND_SILENCE_MS = 3 * 60_000;
/** An agent with nothing running that says nothing for this long may hang. */
export const AGENT_SILENCE_MS = 2 * 60_000;
/** A message no turn has begun for in this long will get none: the daemon was restarted meanwhile, say. */
export const AWAITED_MS = 60 * 60_000;

/** The one started last of those running, else the one the agent finished last. */
export function currentStep(entries: readonly ItemEntry[]): ItemEntry | undefined {
  return entries.findLast(inProgress) ?? entries.at(-1);
}

export function shortInput(value: unknown): string {
  if (value === null || value === undefined) return "";
  const text = typeof value === "string" ? value : JSON.stringify(value);
  return text.length > 120 ? `${text.slice(0, 120)}…` : text;
}

/** What the agent says the task of a call is. */
export function taskDescription(input: unknown): string | null {
  const said = input && typeof input === "object" && "description" in input ? input.description : null;
  return typeof said === "string" && said.trim() !== "" ? said : null;
}

/** `code` is a path, a command or a query, drawn as such. */
export type StepAction = { text: string; code?: string };

export function stepAction(item: Item, cwd: string): StepAction {
  const now = item.status === "pending";
  switch (item.type) {
    case "command":
      return { text: now ? "Running" : "Ran", code: item.command };
    case "fileRead":
      return {
        text: now ? "Reading" : "Read",
        code: `${relativePath(item.path, cwd)}${placeLabel(readPlace(item.start_line, item.line_count))}`,
      };
    case "fileChange":
      return { text: now ? "Editing" : "Edited", code: relativePath(item.path, cwd) };
    case "search":
      return { text: now ? "Searching" : "Searched", code: item.query };
    case "todos":
      return { text: now ? "Updating the task list" : "Updated the task list" };
    case "tool": {
      const about = item.task ? taskDescription(item.input) : null;
      if (about) return { text: `${item.name} ${about}` };
      return { text: item.name, code: shortInput(item.input) || undefined };
    }
    default:
      return { text: now ? "Thinking" : "Thought" };
  }
}

/** The sentence the thinking is at: a paragraph is one line, and its start would stand still. */
export function lastThought(text: string): string | null {
  const line = lastLine(text.slice(-1000));
  if (line === null) return null;
  const words = line.replace(/\*\*|__|`/g, "").replace(/^(?:#+|[-*>]|\d+\.)\s+/, "");
  return words.split(/(?<=[.!?…])\s+/).findLast((sentence) => sentence.trim() !== "")?.trim() ?? null;
}

/** The last line of what a step has to show, if anything. `printed`: what it printed so far. */
export function stepWords(item: Item, printed: string | undefined): string | null {
  if (item.type === "reasoning") return lastThought(item.text);
  if (printed !== undefined) return lastLine(printed);
  return item.type === "command" ? lastLine(item.output ?? "") : null;
}

/** `3m`, `1h 5m`, once `since` is `limit` ago; null before. */
export function silenceLabel(since: number | undefined, limit: number, now: number): string | null {
  if (since === undefined || now - since < limit) return null;
  const minutes = Math.floor((now - since) / 60_000);
  if (minutes < 60) return `${minutes}m`;
  return minutes % 60 === 0 ? `${minutes / 60}h` : `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
}

/** How long until `silenceLabel` says something else. */
export function untilSilence(since: number, limit: number, now: number): number {
  const passed = now - since;
  return passed < limit ? limit - passed : 60_000 - (passed % 60_000);
}

export type Silence = { of: "command" | "agent"; since: number; limit: number };

/**
 * Whose silence is worth telling of. A running command's own, when its agent tells what commands
 * print; the agent's when nothing else runs. Thinking is the agent at work itself, so its silence
 * counts too.
 */
export function watchedSilence(input: {
  step: ItemEntry | undefined;
  /** Something runs outside the group. */
  elsewhere: boolean;
  /** When the step last printed. */
  printedAt: number | undefined;
  /** The agent tells what its commands print while they run. */
  tellsOutput: boolean;
  /** When the agent was last heard of. */
  heardAt: number | undefined;
}): Silence | null {
  const { step, printedAt, heardAt } = input;
  if (step && inProgress(step) && step.item.type !== "reasoning") {
    if (step.item.type !== "command" || !(input.tellsOutput || printedAt !== undefined)) return null;
    return { of: "command", since: printedAt ?? step.ts, limit: COMMAND_SILENCE_MS };
  }
  if (input.elsewhere || heardAt === undefined) return null;
  return { of: "agent", since: heardAt, limit: AGENT_SILENCE_MS };
}
