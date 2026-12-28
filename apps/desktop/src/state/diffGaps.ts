// The unchanged lines a diff leaves out between its hunks, before the first and after the
// last, and showing them a step at a time from the whole file, as code hosts do.

import { type DiffFile, type DiffLine, HUNK } from "./diff";

/** Lines one click shows. */
export const EXPAND_STEP = 20;

/** Lines shown past those asked for by their numbers. */
const REVEAL_AROUND = 3;

/** How many lines of a gap are shown at its top (under the hunk above) and its bottom (over the hunk below). */
export type GapReveal = { top: number; bottom: number };

/** By gap id: 0 before the first hunk, `k` before hunk `k`, the number of hunks after the last. */
export type Expansion = ReadonlyMap<number, GapReveal>;

export type Gap = {
  id: number;
  /** Null past the last hunk until the whole file is read: how long the file is is not known. */
  hidden: number | null;
  /** A hunk above it, so lines can be shown downwards from it. */
  down: boolean;
  /** A hunk below it, so lines can be shown upwards from it. */
  up: boolean;
};

export type ExpandHow = "up" | "down" | "all";

/** The unchanged lines of the whole file, by their number in the new version. */
export type Unchanged = { byNew: ReadonlyMap<number, DiffLine>; last: number };

const unchangedCache = new WeakMap<DiffFile, Unchanged>();

/** `whole` is the file's diff with the whole file as context. */
export function unchangedLines(whole: DiffFile): Unchanged {
  let found = unchangedCache.get(whole);
  if (!found) {
    const byNew = new Map<number, DiffLine>();
    let last = 0;
    for (const line of whole.lines) {
      if (line.newNo === undefined || (line.kind !== "context" && line.kind !== "add")) continue;
      last = Math.max(last, line.newNo);
      if (line.kind === "context") byNew.set(line.newNo, line);
    }
    found = { byNew, last };
    unchangedCache.set(whole, found);
  }
  return found;
}

type RawGap = {
  id: number;
  /** The index of the hunk header below it, or the number of lines for the gap after the last hunk. */
  at: number;
  newFrom: number;
  /** Null when not known. */
  length: number | null;
  down: boolean;
  up: boolean;
};

function rawGaps(file: DiffFile, unchanged: Unchanged | undefined): RawGap[] {
  const gaps: RawGap[] = [];
  let newEnd = 0;
  file.lines.forEach((line, index) => {
    if (line.kind !== "hunk") return;
    const hunk = HUNK.exec(line.text);
    if (!hunk) return;
    const start = Number(hunk[3]);
    const count = Number(hunk[4] ?? 1);
    // A hunk that adds nothing names the line before it.
    const first = count === 0 ? start + 1 : start;
    gaps.push({
      id: gaps.length,
      at: index,
      newFrom: newEnd + 1,
      length: Math.max(0, first - 1 - newEnd),
      down: gaps.length > 0,
      up: true,
    });
    newEnd = first + count - 1;
  });
  if (gaps.length === 0) return gaps;
  gaps.push({
    id: gaps.length,
    at: file.lines.length,
    newFrom: newEnd + 1,
    length: unchanged ? Math.max(0, unchanged.last - newEnd) : null,
    down: true,
    up: false,
  });
  return gaps;
}

function shownLine(line: DiffLine): DiffLine {
  return { kind: "context", text: line.text, oldNo: line.oldNo, newNo: line.newNo };
}

const expandCache = new WeakMap<DiffFile, { unchanged?: Unchanged; expansion?: Expansion; file: DiffFile }>();

/**
 * The diff with the lines of each gap `expansion` asks for, taken from `unchanged`, and its gaps
 * marked. Only a modified text file has gaps; a new or deleted one is shown whole. A gap whose
 * lines are all shown loses its hunk header, so the hunks around it read as one.
 */
export function expandFile(file: DiffFile, unchanged?: Unchanged, expansion?: Expansion): DiffFile {
  if (file.binary || file.status !== "modified") return file;
  const cached = expandCache.get(file);
  if (cached && cached.unchanged === unchanged && cached.expansion === expansion) return cached.file;

  const gaps = rawGaps(file, unchanged);
  let expanded: DiffFile = file;
  if (gaps.length > 0) {
    const lines: DiffLine[] = [];
    const marks = new Map<number, Gap>();
    let from = 0;
    for (const gap of gaps) {
      lines.push(...file.lines.slice(from, gap.at));
      const header = file.lines[gap.at];
      from = gap.at + 1;
      const reveal = expansion?.get(gap.id);
      const top: DiffLine[] = [];
      const bottom: DiffLine[] = [];
      if (unchanged && gap.length !== null && reveal) {
        const wantTop = Math.min(reveal.top, gap.length);
        for (let at = 0; at < wantTop; at++) {
          const line = unchanged.byNew.get(gap.newFrom + at);
          if (!line) break;
          top.push(shownLine(line));
        }
        const wantBottom = Math.min(reveal.bottom, gap.length - top.length);
        for (let at = gap.length - 1; at >= gap.length - wantBottom; at--) {
          const line = unchanged.byNew.get(gap.newFrom + at);
          if (!line) break;
          bottom.push(shownLine(line));
        }
        bottom.reverse();
      }
      const hidden = gap.length === null ? null : gap.length - top.length - bottom.length;
      lines.push(...top);
      const opened = top.length + bottom.length > 0;
      if (hidden === null || hidden > 0 || (header && !opened)) {
        if (hidden === null || hidden > 0) marks.set(lines.length, { id: gap.id, hidden, down: gap.down, up: gap.up });
        lines.push(header ?? { kind: "hunk", text: "" });
      }
      lines.push(...bottom);
    }
    expanded = { ...file, lines, gaps: marks };
  }
  expandCache.set(file, { unchanged, expansion, file: expanded });
  return expanded;
}

export function expandGap(expansion: Expansion | undefined, id: number, how: ExpandHow): Expansion {
  const now = expansion?.get(id) ?? { top: 0, bottom: 0 };
  const next: GapReveal =
    how === "all"
      ? { top: Number.POSITIVE_INFINITY, bottom: now.bottom }
      : how === "down"
        ? { ...now, top: now.top + EXPAND_STEP }
        : { ...now, bottom: now.bottom + EXPAND_STEP };
  return new Map(expansion).set(id, next);
}

/**
 * The expansion that also shows the unchanged lines `from` to `to`, by their numbers in the new
 * version, each gap opened from its nearer end. The same one when they are shown already.
 */
export function revealLines(
  file: DiffFile,
  unchanged: Unchanged,
  expansion: Expansion | undefined,
  { from, to }: { from: number; to: number },
): Expansion | undefined {
  let next = expansion;
  for (const { id, newFrom, length } of rawGaps(file, unchanged)) {
    if (length === null) continue;
    const first = Math.max(from, newFrom) - newFrom;
    const last = Math.min(to, newFrom + length - 1) - newFrom;
    if (last < first) continue;
    const now = expansion?.get(id) ?? { top: 0, bottom: 0 };
    if (last < now.top || first >= length - now.bottom) continue;
    const fromTop = last < length - first;
    const shown = fromTop
      ? { ...now, top: Math.min(length, last + 1 + REVEAL_AROUND) }
      : { ...now, bottom: Math.min(length, length - first + REVEAL_AROUND) };
    next = new Map(next).set(id, shown);
  }
  return next;
}

/** What a gap offers: one button showing it all when it is short, else steps each way and all. */
export function gapActions(gap: Gap): ExpandHow[] {
  if (gap.hidden !== null && gap.hidden <= EXPAND_STEP) return ["all"];
  const actions: ExpandHow[] = [];
  if (gap.down) actions.push("down");
  if (gap.up) actions.push("up");
  actions.push("all");
  return actions;
}
