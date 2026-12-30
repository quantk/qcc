// The whole outputs of steps that came with an excerpt (`Item.cut`), kept once read: unfolding a
// step again asks for nothing.

import type { Item, ItemId } from "../api/protocol.gen";

export type WholeOutput =
  | { state: "loading" }
  | { state: "ready"; text: string }
  | { state: "failed"; error: string };

export type WholeOutputs = Readonly<Record<ItemId, WholeOutput>>;

type Printing = Item & { output?: string | null };

/** Null until the whole of a cut output is there. */
export function wholeOutput(item: Printing, known: WholeOutputs): string | null {
  if (!item.cut) return item.output ?? "";
  const whole = known[item.id];
  return whole?.state === "ready" ? whole.text : null;
}
