// Finding text in a thread's changes: in the files' paths and in the lines their diffs show,
// hidden lines the user expanded included.

import type { ChangedFile } from "../api/protocol.gen";
import { type FileDiff, isBinary } from "./changes";
import type { DiffFile } from "./diff";
import { pathLabel } from "./renames";
import type { LineSpan } from "./sourceText";

/** `index` is the line's in the file's diff; null for a match in the file's path (`pathLabel`). */
export type SearchHit = LineSpan & { path: string; index: number | null };

export type SearchResult = {
  hits: SearchHit[];
  /** Files whose diff is not read yet, so their lines are not searched. */
  unread: number;
  /** Stopped at `MAX_HITS`. */
  capped: boolean;
};

export const MAX_HITS = 10_000;

const NOTHING: SearchResult = { hits: [], unread: 0, capped: false };

/** Literal and ignoring case; null for an empty query. */
export function searchPattern(query: string): RegExp | null {
  if (!query) return null;
  return new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "giu");
}

export function spansIn(pattern: RegExp, text: string): LineSpan[] {
  const spans: LineSpan[] = [];
  pattern.lastIndex = 0;
  for (let found = pattern.exec(text); found; found = pattern.exec(text)) {
    spans.push({ start: found.index, end: found.index + found[0].length });
  }
  return spans;
}

/** Files in the order shown, each its path's matches first, then its lines'. */
export function searchChanges(
  query: string,
  files: readonly ChangedFile[],
  diffs: ReadonlyMap<string, FileDiff>,
): SearchResult {
  const pattern = searchPattern(query);
  if (!pattern) return NOTHING;
  const hits: SearchHit[] = [];
  let unread = 0;
  const add = (hit: SearchHit) => hits.length < MAX_HITS && hits.push(hit);
  for (const changed of files) {
    const { path } = changed;
    for (const span of spansIn(pattern, pathLabel(changed))) add({ path, index: null, ...span });
    const diff = diffs.get(path);
    const file: DiffFile | undefined = diff?.state === "read" || diff?.state === "reading" ? diff.file : undefined;
    if (!file) {
      if (!isBinary(changed) && diff?.state !== "failed") unread++;
      continue;
    }
    file.lines.forEach((line, index) => {
      if (line.kind === "hunk" || line.kind === "note") return;
      for (const span of spansIn(pattern, line.text)) add({ path, index, ...span });
    });
    if (hits.length >= MAX_HITS) return { hits, unread, capped: true };
  }
  return { hits, unread, capped: false };
}

/**
 * Where the hit gone to is after the hits change (a file read, lines expanded): the same one if
 * it is still there, else the first after where it was, else the first.
 */
export function keepCurrent(previous: SearchHit | null, hits: readonly SearchHit[], order: readonly string[]): number {
  if (!previous || hits.length === 0) return 0;
  const same = hits.findIndex(
    (hit) => hit.path === previous.path && hit.index === previous.index && hit.start === previous.start,
  );
  if (same >= 0) return same;
  const rank = new Map(order.map((path, at) => [path, at]));
  const key = (hit: SearchHit) => [rank.get(hit.path) ?? -1, hit.index ?? -1, hit.start];
  const was = key(previous);
  const after = hits.findIndex((hit) => {
    const at = key(hit);
    for (let part = 0; part < at.length; part++) if (at[part] !== was[part]) return at[part]! > was[part]!;
    return false;
  });
  return after >= 0 ? after : 0;
}

export function stepHit(current: number, count: number, step: 1 | -1): number {
  return count === 0 ? 0 : (current + step + count) % count;
}

/** The row of the diff a hit is on (`diffRows` keys). */
export function hitRow(hit: SearchHit): string {
  return hit.index === null ? `f:${hit.path}` : `l:${hit.path}:${hit.index}`;
}

export type HitMarks = {
  /** By path, then by line index. */
  lines: ReadonlyMap<string, ReadonlyMap<number, readonly (LineSpan & { current: boolean })[]>>;
  paths: ReadonlyMap<string, readonly (LineSpan & { current: boolean })[]>;
};

export function hitMarks(hits: readonly SearchHit[], current: number): HitMarks {
  const lines = new Map<string, Map<number, (LineSpan & { current: boolean })[]>>();
  const paths = new Map<string, (LineSpan & { current: boolean })[]>();
  hits.forEach((hit, at) => {
    const mark = { start: hit.start, end: hit.end, current: at === current };
    if (hit.index === null) {
      paths.set(hit.path, [...(paths.get(hit.path) ?? []), mark]);
      return;
    }
    let file = lines.get(hit.path);
    if (!file) lines.set(hit.path, (file = new Map()));
    file.set(hit.index, [...(file.get(hit.index) ?? []), mark]);
  });
  return { lines, paths };
}

/** A text cut where the marks start and end, for a view that draws plain text with marks. */
export function markedPieces(
  text: string,
  marks: readonly (LineSpan & { current: boolean })[],
): { text: string; mark: "hit" | "current" | null }[] {
  const pieces: { text: string; mark: "hit" | "current" | null }[] = [];
  let at = 0;
  for (const mark of [...marks].sort((a, b) => a.start - b.start)) {
    if (mark.start < at) continue;
    if (mark.start > at) pieces.push({ text: text.slice(at, mark.start), mark: null });
    pieces.push({ text: text.slice(mark.start, mark.end), mark: mark.current ? "current" : "hit" });
    at = mark.end;
  }
  if (at < text.length) pieces.push({ text: text.slice(at), mark: null });
  return pieces;
}
