// The Vim mode's cursor in a timeline. It stands on a block by the key of its entry and by its number
// there, as blocks out of view are not in the page. Pure but for what is told of the timeline drawn
// now, at the end.

import type { SpawnGroup } from "./subthreads";
import { type StepGroup, type TimelineRow, shownSteps } from "./traceGroups";

/** `entry` is null for a line of the timeline's own (what shows earlier conversations). */
export type CursorRow = { key: string; entry: TimelineRow | SpawnGroup | null };

export type Stop = {
  key: string;
  /** Where its row is among `rows`. */
  row: number;
  /** A step inside an open group. */
  step: boolean;
  /** The user's own message. */
  message: boolean;
  /** The agent waits for the user there. */
  waiting: boolean;
};

const ORIGIN = "origin:";

/** A step's key as the timeline draws it: under a fork, what came before it keeps keys of its own. */
export function stepKey(rowKey: string, step: string): string {
  return rowKey.startsWith(ORIGIN) ? ORIGIN + step : step;
}

/** The last block of an entry, however many there are or come to be. */
export const LAST = Number.POSITIVE_INFINITY;

/** Blocks of an answer keep their numbers as it is written on: it only grows at its end. */
export type Spot = {
  key: string;
  block: number;
  /** A sentence of the block, when one is chosen. */
  sentence: number | null;
};

/** What the cursor goes through, in order, an answer as a whole; `drawn` leaves out rows that show nothing. */
export function stopsOf(
  rows: readonly CursorRow[],
  open: (row: CursorRow & { entry: StepGroup }) => boolean,
  drawn: (row: number) => boolean = () => true,
): Stop[] {
  const stops: Stop[] = [];
  rows.forEach((row, index) => {
    const { key, entry } = row;
    if (entry?.kind === "conversation" || !drawn(index)) return;
    stops.push({
      key,
      row: index,
      step: false,
      message: entry?.kind === "user" && !entry.origin,
      waiting: entry?.kind === "interaction" && !entry.resolution,
    });
    if (entry?.kind !== "steps" || !open({ key, entry })) return;
    for (const step of shownSteps(entry)) {
      stops.push({ key: stepKey(key, step.key), row: index, step: true, message: false, waiting: false });
    }
  });
  return stops;
}

/** The index of the cursor's stop. A step folded away is found at its group; what is gone is at the end, where null is. */
export function placeOf(stops: readonly Stop[], rows: readonly CursorRow[], key: string | null): number {
  const last = stops.length - 1;
  if (key === null) return last;
  const place = stops.findIndex((stop) => stop.key === key);
  if (place !== -1) return place;
  const row = rows.findIndex(
    ({ key: rowKey, entry }) => entry?.kind === "steps" && entry.entries.some((step) => stepKey(rowKey, step.key) === key),
  );
  const group = row === -1 ? -1 : stops.findIndex((stop) => stop.row === row);
  return group === -1 ? last : group;
}

export type Place = { place: number; block: number };

/**
 * `by` blocks on from a place among `stops`; null past either end. `count` gives how many blocks a
 * stop has, and is asked only of those gone through.
 */
export function blockFrom({ place, block }: Place, by: number, stops: number, count: (place: number) => number): Place | null {
  let left = Math.abs(by);
  let at = { place, block };
  while (left > 0) {
    const room = by > 0 ? count(at.place) - 1 - at.block : at.block;
    if (left <= room) return { ...at, block: at.block + Math.sign(by) * left };
    left -= room + 1;
    const next = at.place + Math.sign(by);
    if (next < 0 || next >= stops) return null;
    at = { place: next, block: by > 0 ? 0 : count(next) - 1 };
  }
  return at;
}

/**
 * The `by`-th sentence from a place, going over blocks without any. From a block with none chosen
 * its own first (or, backwards, last) is the first to come. Null when there are not so many.
 */
export function sentenceFrom(
  from: Place & { sentence: number | null },
  by: number,
  stops: number,
  count: (place: number) => number,
  sentences: (place: number, block: number) => number,
): (Place & { sentence: number }) | null {
  const way = Math.sign(by);
  let left = Math.abs(by);
  let at: Place | null = { place: from.place, block: from.block };
  let sentence = from.sentence;
  while (at) {
    const all = sentences(at.place, at.block);
    const room: number = sentence === null ? all : way > 0 ? all - 1 - sentence : sentence;
    if (left <= room) {
      const start: number = sentence ?? (way > 0 ? -1 : all);
      return { ...at, sentence: start + way * left };
    }
    left -= Math.max(0, room);
    sentence = null;
    at = blockFrom(at, way, stops, count);
  }
  return null;
}

/** The `by`-th message of the user from `place`, or null when there are not so many that way. */
export function messageFrom(stops: readonly Stop[], place: number, by: number): number | null {
  let left = Math.abs(by);
  for (let index = place + Math.sign(by); index >= 0 && index < stops.length; index += Math.sign(by)) {
    if (stops[index]!.message && --left === 0) return index;
  }
  return null;
}

/** Where a block is in the view: its edges from the view's top, in pixels. */
export type Box = { top: number; bottom: number };

/** What is kept between a block and the edge of the view. */
export const VIEW_MARGIN = 16;
/** A step within a block taller than the view, as a share of the view. */
const STEP = 0.3;

const fits = (box: Box, view: number) => box.bottom - box.top <= view - 2 * VIEW_MARGIN;

/** How far to scroll within a block that does not fit before leaving it, or 0 when its end that way is in view. */
export function scrollWithin(box: Box, view: number, by: number): number {
  if (fits(box, view)) return 0;
  const left = by > 0 ? box.bottom - (view - VIEW_MARGIN) : box.top - VIEW_MARGIN;
  if (by > 0 ? left <= 1 : left >= -1) return 0;
  return by > 0 ? Math.min(left, view * STEP) : Math.max(left, -view * STEP);
}

/** How far to scroll to land on a block coming from above (`by` > 0) or below: no more than it takes to see it. */
export function scrollOnto(box: Box, view: number, by: number): number {
  const toTop = box.top - VIEW_MARGIN;
  const toBottom = box.bottom - (view - VIEW_MARGIN);
  // One that does not fit is read from the end it is entered at.
  if (!fits(box, view)) return by > 0 ? toTop : toBottom;
  return toTop < 0 ? toTop : toBottom > 0 ? toBottom : 0;
}

/** The same for a block the reader is already at: one that does not fit is left where they read it. */
export function scrollAt(box: Box, view: number, by: number): number {
  return fits(box, view) ? scrollOnto(box, view, by) : 0;
}

/** Whether any of it that matters is in view. */
export function inView(box: Box, view: number): boolean {
  return box.bottom > VIEW_MARGIN && box.top < view - VIEW_MARGIN;
}

/** What the mode's keys do in the timeline drawn now. */
export type TimelineControls = {
  move: (by: number) => void;
  /** To another message or step, whatever blocks are in between. */
  toEntry: (by: number) => void;
  toSentence: (by: number) => void;
  /** Back from a sentence to its block; false when none is chosen. */
  leaveSentence: () => boolean;
  toMessage: (by: number) => void;
  halfPage: (by: number) => void;
  toStart: () => void;
  toEnd: () => void;
  /** Folds or unfolds, or goes into a card that waits for the user. */
  toggle: () => void;
  /** These take the sentence or the block under the cursor, or with `whole` all of the message. */
  copy: (whole: boolean) => void;
  reply: (whole: boolean) => void;
  note: (whole: boolean) => void;
  /** To the next or the previous button of a card that waits for the user; false when the cursor is not on one. */
  choose: (by: number) => boolean;
  toWaiting: () => void;
  focus: () => void;
};

let drawn: { threadId: string; controls: TimelineControls } | null = null;
/** The thread to go to the waiting card of, once its timeline is drawn. */
let wanted: string | null = null;

export function listenTimelineKeys(threadId: string, controls: TimelineControls): () => void {
  const entry = { threadId, controls };
  drawn = entry;
  if (wanted === threadId) controls.toWaiting();
  wanted = null;
  return () => {
    if (drawn === entry) drawn = null;
  };
}

export const timelineControls = (): TimelineControls | null => drawn?.controls ?? null;

export function goToWaitingCard(threadId: string): void {
  if (drawn?.threadId === threadId) drawn.controls.toWaiting();
  else wanted = threadId;
}

/** Where the cursor is, for the status line; `on` is what it stands on. */
export type CursorPlace = { at: number; of: number; on: "block" | "sentence" | "folds" | "card" | "entry" };

let shown: CursorPlace | null = null;
const watchers = new Set<() => void>();

export const cursorPlace = {
  get: (): CursorPlace | null => shown,
  subscribe(watcher: () => void): () => void {
    watchers.add(watcher);
    return () => watchers.delete(watcher);
  },
  set(next: CursorPlace | null): void {
    if (shown === next || (shown && next && shown.at === next.at && shown.of === next.of && shown.on === next.on)) return;
    shown = next;
    for (const watcher of watchers) watcher();
  },
};
