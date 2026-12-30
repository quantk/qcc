// Pure: what running commands have printed so far, and how a command's output is shown.
// The daemon keeps the end of it in memory and sends it in pieces; the journal only gets the
// output of a finished command, so nothing here is replayed from events.

import type { ItemId, LiveOutput, ThreadEvent, ThreadId, ThreadOutputNotification } from "../api/protocol.gen";

export type Printed = {
  text: string;
  /** Lines before `text` the daemon let go. */
  skipped: number;
  /** When the last of it was printed. */
  at?: number;
};

export type ThreadOutputs = Readonly<Record<ItemId, Printed>>;
export type Outputs = Readonly<Record<ThreadId, ThreadOutputs>>;

const NONE: ThreadOutputs = {};

export function outputsFrom(outputs: readonly LiveOutput[]): ThreadOutputs {
  if (outputs.length === 0) return NONE;
  return Object.fromEntries(outputs.map((output) => [output.item_id, { text: output.text, skipped: output.skipped_lines ?? 0, at: output.at }]));
}

export function applyOutput(
  outputs: ThreadOutputs,
  update: Pick<ThreadOutputNotification, "item_id" | "text" | "skipped_lines">,
  at?: number,
): ThreadOutputs {
  const { item_id: item, text, skipped_lines: skipped } = update;
  if (skipped != null) return { ...outputs, [item]: { text, skipped, at } };
  const known = outputs[item];
  return { ...outputs, [item]: { text: (known?.text ?? "") + text, skipped: known?.skipped ?? 0, at } };
}

/** A finished item carries its output itself. */
export function dropFinished(outputs: ThreadOutputs, events: readonly ThreadEvent[]): ThreadOutputs {
  let left = outputs;
  for (const event of events) {
    if (event.type !== "item/completed" || !(event.item.id in left)) continue;
    const { [event.item.id]: _, ...rest } = left;
    left = rest;
  }
  return left;
}

/** `null` forgets the thread. */
export function withThread(outputs: Outputs, thread: ThreadId, next: ThreadOutputs | null): Outputs {
  if (next !== null && Object.keys(next).length > 0) return outputs[thread] === next ? outputs : { ...outputs, [thread]: next };
  if (!(thread in outputs)) return outputs;
  const { [thread]: _, ...rest } = outputs;
  return rest;
}

/** Escape sequences of a terminal: colors and cursor moves, and titles and links. */
// eslint-disable-next-line no-control-regex
const ESCAPES = /\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)?|[@-Z\\^_])/g;

export function withoutEscapes(text: string): string {
  return text.includes("\x1b") ? text.replace(ESCAPES, "") : text;
}

/** As a terminal would leave it: a progress bar redrawn over itself is its last state. */
export function settledLines(text: string): string {
  if (!text.includes("\r")) return text;
  return text
    .split("\n")
    .map((line) => {
      const whole = line.replace(/\r+$/, "");
      return whole.slice(whole.lastIndexOf("\r") + 1);
    })
    .join("\n");
}

export type Shown = {
  /** The end of the output, by whole lines. */
  text: string;
  /** All the lines printed, shown or not. */
  lines: number;
  /** How many of them are before `text`. */
  before: number;
};

/** Drawing more lines than anyone scrolls back through would only make every update slower. */
export const SHOWN = { lines: 1000, chars: 64 * 1024 };

export function shownOutput(printed: Printed, limits: { lines: number; chars: number } = SHOWN): Shown {
  const settled = settledLines(printed.text);
  const text = settled.endsWith("\n") ? settled.slice(0, -1) : settled;
  if (text === "") return { text: "", lines: printed.skipped, before: printed.skipped };
  const all = text.split("\n");
  const lines = printed.skipped + all.length;
  let first = all.length;
  let chars = 0;
  while (first > 0 && all.length - first < limits.lines) {
    chars += all[first - 1]!.length + 1;
    if (chars > limits.chars + 1) break;
    first -= 1;
  }
  // One line longer than the limit: its end.
  if (first === all.length) return { text: text.slice(-limits.chars), lines, before: lines - 1 };
  if (first > 0) {
    // The start moves in steps, not with every line: a moved start is highlighted all anew.
    const step = Math.max(1, Math.floor(limits.lines / 8));
    const stepped = Math.ceil((printed.skipped + first) / step) * step - printed.skipped;
    if (stepped < all.length) first = stepped;
  }
  return { text: all.slice(first).join("\n"), lines, before: printed.skipped + first };
}

/** The latest line with anything on it, as plain text; `null` before there is one. */
export function lastLine(text: string): string | null {
  // A long output is not looked through whole for each piece that arrives.
  for (const part of [text.slice(-4096), text]) {
    const lines = withoutEscapes(settledLines(part)).split("\n");
    // The first line of a part may have begun before it.
    const whole = part.length === text.length ? 0 : 1;
    for (let index = lines.length - 1; index >= whole; index--) {
      const line = lines[index]!.trim();
      if (line) return line.slice(0, 400);
    }
  }
  return null;
}

export function countLines(count: number): string {
  return `${count.toLocaleString("en")} ${count === 1 ? "line" : "lines"}`;
}
