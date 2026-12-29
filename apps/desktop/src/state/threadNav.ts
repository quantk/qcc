// Going through the threads of a review in its diff, in the order they stand in it, from where
// the user is.

import type { CodePlace } from "../api/protocol.gen";
import type { DiffFile } from "./diff";
import type { Standing } from "./questionPlaces";

/** Where in the order something is: the file, then the line in it. */
export type Spot = {
  /** -1 before the files, for a thread about none that is in the diff. */
  file: number;
  /** 0 above the lines, else one past the line it is under. */
  at: number;
};

export type ThreadStop = Spot & {
  id: string;
  path: string | null;
  /** What it stands in, among the rows of the diff; null above the files. */
  row: string | null;
};

/** The file it is about, and its lines if they are known. */
type Placed = Pick<CodePlace, "path"> & Partial<Pick<CodePlace, "lines">> | null | undefined;

/**
 * A file that is not read yet orders its threads by their line numbers, which is how they will
 * come once it is.
 */
export function threadStops(
  paths: readonly string[],
  shown: readonly { id: string; place: Placed; standing: Standing }[],
  fileOf: (path: string) => DiffFile | undefined,
): ThreadStop[] {
  const fileAt = new Map(paths.map((path, index) => [path, index]));
  const stops = shown.map(({ id, place, standing }): ThreadStop => ({ id, ...spotOf(fileAt, place, standing, fileOf) }));
  // Stable: those under the same line keep the order their cards stand in.
  return stops.sort((a, b) => a.file - b.file || a.at - b.at);
}

/** Where something said of these lines stands. */
export function spotOf(
  fileAt: ReadonlyMap<string, number>,
  place: Placed,
  standing: Standing,
  fileOf: (path: string) => DiffFile | undefined,
): Omit<ThreadStop, "id"> {
  const path = place?.path;
  const file = path === undefined ? undefined : fileAt.get(path);
  if (path === undefined || file === undefined || standing.at === "lead") return { path: null, file: -1, at: 0, row: null };
  switch (standing.at) {
    case "lines":
      return { path, file, at: standing.range.to + 1, row: `b:${path}:${standing.range.to}` };
    case "head":
      return { path, file, at: 0, row: `h:${path}` };
    default:
      return { path, file, at: lineAt(fileOf(path), place), row: `h:${path}` };
  }
}

function lineAt(file: DiffFile | undefined, place: Placed): number {
  const last = place?.lines?.at(-1);
  const line = last?.new ?? last?.old ?? 0;
  if (!file) return line;
  const after = file.lines.findIndex(({ newNo }) => newNo != null && newNo > line);
  // Past what is under the line before it.
  return (after < 0 ? file.lines.length : after) + 0.5;
}

/** The part of the diff the user reads, by the numbers of its rows. */
export type DiffView = {
  rowOf: (key: string) => number | undefined;
  /** The first row in sight, -1 while what is above the files is. */
  top: number;
  /** The last one read as the current: further down is what comes next. */
  middle: number;
  /** The last one in sight. */
  bottom: number;
  /** The note being gone to, whose file may be still read. */
  seeking: string | null;
};

/** The thread gone to last, by what is enough to go on from it once it is not shown. */
export type Gone = Spot & { id: string; path: string | null };

export const goneTo = ({ id, file, at, path }: ThreadStop): Gone => ({ id, file, at, path });

/** Indexes of stops; -1 for `current` between two of them. The ends lead to each other. */
export type Position = { current: number; previous: number; next: number };

/** `isOpen`: a folded card in sight is not read yet, so it is the next one to go to. */
export function positionIn(stops: readonly ThreadStop[], view: DiffView, gone: Gone | null, isOpen: (id: string) => boolean): Position {
  const count = stops.length;
  if (count === 0) return { current: -1, previous: -1, next: -1 };
  const on = (index: number): Position => ({ current: index, previous: (index - 1 + count) % count, next: (index + 1) % count });
  const before = (index: number): Position => ({ current: -1, previous: (index - 1 + count) % count, next: index % count });
  const firstWhere = (is: (stop: ThreadStop) => boolean): number => {
    const index = stops.findIndex(is);
    return index < 0 ? count : index;
  };

  if (gone && isStillThere(gone, stops, view)) {
    const index = stops.findIndex(({ id }) => id === gone.id);
    return index >= 0 ? on(index) : before(firstWhere((stop) => (stop.file - gone.file || stop.at - gone.at) >= 0));
  }
  const index = firstWhere((stop) => rowOf(stop, view).row >= view.top);
  const stop = stops[index];
  const { row, drawn } = stop ? rowOf(stop, view) : { row: 0, drawn: false };
  return stop && drawn && row <= view.middle && isOpen(stop.id) ? on(index) : before(index);
}

/**
 * Where to go once the thread at `from` is closed: the first one after it that is left. After the last comes the first. Null when none is left.
 */
export function nextLeft(stops: readonly ThreadStop[], from: Spot & { id: string }, isSettled: (id: string) => boolean): ThreadStop | null {
  const at = stops.findIndex(({ id }) => id === from.id);
  const after = at >= 0 ? at + 1 : stops.findIndex((stop) => (stop.file - from.file || stop.at - from.at) > 0);
  const start = after < 0 ? stops.length : after;
  const left = ({ id }: ThreadStop) => id !== from.id && !isSettled(id);
  return [...stops.slice(start), ...stops.slice(0, start)].find(left) ?? null;
}

/** The card of a file that is folded or not read is not there yet: its header stands for it. */
function rowOf({ row, path }: Pick<ThreadStop, "row" | "path">, { rowOf: find }: DiffView): { row: number; drawn: boolean } {
  if (row === null) return { row: -1, drawn: true };
  const drawn = find(row);
  return drawn === undefined ? { row: find(`f:${path}`) ?? -1, drawn: false } : { row: drawn, drawn: true };
}

/** Once the user scrolled away from it, it is where they look that counts. */
function isStillThere(gone: Gone, stops: readonly ThreadStop[], view: DiffView): boolean {
  if (view.seeking === gone.id) return true;
  const stop = stops.find(({ id }) => id === gone.id);
  const line = gone.at > 0 ? `l:${gone.path}:${gone.at - 1}` : `h:${gone.path}`;
  const { row } = rowOf(stop ?? { path: gone.path, row: gone.path === null ? null : line }, view);
  return row >= view.top && row <= view.bottom;
}
