// The Vim mode of the window. In INSERT keys are typed, in NORMAL they are commands
// (`state/modeKeys.ts`). The mode follows the focus, so it never says one thing while the keyboard
// does another; `modules/vim` tells of the focus and the keys.

import { useSyncExternalStore } from "react";

export type Mode = "insert" | "normal";

/** What `H` and `L` go between, marked `data-zone` where it is drawn. */
export type Zone = "list" | "main" | "panel";

export const ZONES: readonly Zone[] = ["list", "main", "panel"];

export type KeyMode = {
  on: boolean;
  mode: Mode;
  zone: Zone;
  /** The part of a command typed so far. */
  pending: string;
};

const OFF: KeyMode = { on: false, mode: "insert", zone: "main", pending: "" };

let state = OFF;
/** How the user last did something: with the mouse and while typing, a field that appears may take the focus. */
let intent: Mode = "insert";
const listeners = new Set<() => void>();

function update(patch: Partial<KeyMode>): void {
  const next = { ...state, ...patch };
  if ((Object.keys(next) as (keyof KeyMode)[]).every((key) => next[key] === state[key])) return;
  state = next;
  for (const listener of listeners) listener();
}

export const keyMode = {
  get: (): KeyMode => state,
  subscribe(listener: () => void): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
  turn(on: boolean): void {
    intent = "insert";
    update({ ...OFF, on });
  },
  /** By a command: what comes next is to respect it. */
  go(mode: Mode): void {
    intent = mode;
    update({ mode, pending: "" });
  },
  /** Where the focus went by itself or by the mouse. */
  follow(mode: Mode): void {
    update({ mode, ...(mode !== state.mode && { pending: "" }) });
  },
  zone(zone: Zone): void {
    update({ zone, ...(zone !== state.zone && { pending: "" }) });
  },
  pending(pending: string): void {
    update({ pending });
  },
  keyPressed(): void {
    intent = state.mode;
  },
  mousePressed(): void {
    intent = "insert";
  },
  /**
   * Whether a field may take the focus on its own, as the composer does with each thread opened.
   * Going between threads by the mode's keys stays in NORMAL.
   */
  fieldsMayFocus: (): boolean => !state.on || intent === "insert",
};

export function useKeyMode<T>(select: (state: KeyMode) => T): T {
  return useSyncExternalStore(keyMode.subscribe, () => select(state));
}

/** The next zone among those there are, in either direction; the edge stays. From one that is gone, the nearest. */
export function nextZone(zone: Zone, by: number, available: readonly Zone[]): Zone {
  const there = ZONES.filter((each) => available.includes(each));
  if (there.length === 0) return zone;
  const place = there.indexOf(zone);
  if (place === -1) return there.includes("main") ? "main" : there[0]!;
  return there[Math.max(0, Math.min(there.length - 1, place + by))]!;
}
