// The keys of a card in the diff of a review, once it has the focus.

import { latinKey } from "../../electron/shared.mjs";
import type { Severity } from "../api/protocol.gen";

export type CardAction = "ask" | "comment" | "skip" | "resolve" | "check";

export const COMMENT_KEY = "C";
export const SKIP_KEY = "S";
export const RESOLVE_KEY = "R";
/** To verify: `C` is for comments. */
export const CHECK_KEY = "V";

const ACTIONS: Readonly<Record<string, CardAction>> = { a: "ask", c: "comment", s: "skip", r: "resolve", v: "check" };

/** The keys that say how serious the thread is; null: that it is not. */
export const SEVERITY_KEYS: readonly { key: string; severity: Severity | null }[] = [
  { key: "1", severity: "high" },
  { key: "2", severity: "medium" },
  { key: "3", severity: "low" },
  { key: "0", severity: null },
];

type Press = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "repeat">;

const isPlain = ({ ctrlKey, metaKey, altKey, shiftKey, repeat }: Press): boolean => !(ctrlKey || metaKey || altKey || shiftKey || repeat);

/** A key held down counts once: closing a card leads to the next one, which would be closed unread. */
export function cardAction(press: Press): CardAction | null {
  if (!isPlain(press)) return null;
  return ACTIONS[latinKey(press.key, press.code, false)] ?? null;
}

/** By the key as it is marked: some layouts have the digits under Shift. Undefined: another key. */
export function severityPressed(press: Press): Severity | null | undefined {
  if (!isPlain(press)) return undefined;
  const digit = /^Digit(\d)$/.exec(press.code)?.[1] ?? press.key;
  return SEVERITY_KEYS.find(({ key }) => key === digit)?.severity;
}
