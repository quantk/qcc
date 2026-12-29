// The keys of a card in the diff of a review, once it has the focus.

import { latinKey } from "../../electron/shared.mjs";

export type CardAction = "ask" | "comment" | "skip" | "resolve" | "check";

export const COMMENT_KEY = "C";
export const SKIP_KEY = "S";
export const RESOLVE_KEY = "R";
/** To verify: `C` is for comments. */
export const CHECK_KEY = "V";

const ACTIONS: Readonly<Record<string, CardAction>> = { a: "ask", c: "comment", s: "skip", r: "resolve", v: "check" };

type Press = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "repeat">;

/** A key held down counts once: closing a card leads to the next one, which would be closed unread. */
export function cardAction(press: Press): CardAction | null {
  if (press.ctrlKey || press.metaKey || press.altKey || press.shiftKey || press.repeat) return null;
  return ACTIONS[latinKey(press.key, press.code, false)] ?? null;
}
