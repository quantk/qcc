// The Vim mode's cursor in a timeline. It stands on a block by its key, as blocks out of view are
// not in the page. Pure but for the registry of the timeline drawn now at the end.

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

/** What the cursor goes through, in order; `drawn` leaves out rows that show nothing. */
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
  toMessage: (by: number) => void;
  halfPage: (by: number) => void;
  toStart: () => void;
  toEnd: () => void;
  /** Folds or unfolds, or goes into a card that waits for the user. */
  toggle: () => void;
  copy: () => void;
  reply: () => void;
  note: () => void;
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
