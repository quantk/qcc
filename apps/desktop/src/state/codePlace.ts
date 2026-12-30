// Lines of a change something is said about, found again by their text once the code moved.

import type { CodePlace, QuotedLine } from "../api/protocol.gen";
import { baseName } from "../util/format";
import type { DiffFile, DiffLine } from "./diff";

/** As the daemon takes them. */
export const PLACE_LINES = 500;
const PLACE_BYTES = 100 * 1024;
/** Lines kept from each side to tell apart places that read the same. */
const AROUND = 3;

/** Indices into the `lines` of the file, both included. */
export type LineRange = { from: number; to: number };

const isCode = (line: DiffLine) => line.kind === "add" || line.kind === "del" || line.kind === "context";

type CodeLine = { line: DiffLine; index: number };

function codeLines(file: DiffFile): CodeLine[] {
  return file.lines.flatMap((line, index) => (isCode(line) ? [{ line, index }] : []));
}

function quoted(line: DiffLine): QuotedLine {
  return {
    text: line.text,
    ...(line.kind !== "add" && line.oldNo !== undefined ? { old: line.oldNo } : {}),
    ...(line.kind !== "del" && line.newNo !== undefined ? { new: line.newNo } : {}),
  };
}

/** Null when there is no code between the two lines. `selected`: a part of the only line. */
export function placeOf(file: DiffFile, { from, to }: LineRange, selected?: string): CodePlace | null {
  const code = codeLines(file);
  const first = code.findIndex(({ index }) => index >= from);
  const last = code.findLastIndex(({ index }) => index <= to);
  if (first < 0 || last < first) return null;
  const text = (part: typeof code) => part.map(({ line }) => line.text);
  const name = first === last ? selected?.trim() : undefined;
  return {
    path: file.path,
    ...(file.oldPath ? { old_path: file.oldPath } : {}),
    lines: code.slice(first, last + 1).map(({ line }) => quoted(line)),
    before: text(code.slice(Math.max(0, first - AROUND), first)),
    after: text(code.slice(last + 1, last + 1 + AROUND)),
    ...(name && name !== code[first]!.line.text.trim() ? { selected: name } : {}),
  };
}

/** Why the daemon would refuse the place, before it is asked. */
export function placeProblem(place: CodePlace): string | null {
  const bytes = place.lines.reduce((sum, line) => sum + new TextEncoder().encode(line.text).length, 0);
  if (place.lines.length <= PLACE_LINES && bytes <= PLACE_BYTES) return null;
  return `Too much code at once: select up to ${PLACE_LINES} lines`;
}

const isRemoved = (line: QuotedLine) => line.new == null;

type Reads = (line: DiffLine, wanted: QuotedLine) => boolean;

const reads: Reads = (line, wanted) => line.text === wanted.text && (line.kind === "del") === isRemoved(wanted);

function alike(code: readonly { line: DiffLine }[], at: number, step: 1 | -1, texts: readonly string[]): number {
  let count = 0;
  for (; count < texts.length; count++) {
    const text = step === 1 ? texts[count] : texts[texts.length - 1 - count];
    if (code[at + step * count]?.line.text !== text) break;
  }
  return count;
}

function numberOf(line: QuotedLine | DiffLine): number {
  if ("kind" in line) return (line.kind === "del" ? line.oldNo : line.newNo) ?? 0;
  return line.new ?? line.old ?? 0;
}

/** Lines picked across a fold of the diff were not one after another in the file. */
function runs(lines: readonly QuotedLine[]): QuotedLine[][] {
  const found: QuotedLine[][] = [];
  let old: number | null = null;
  let now: number | null = null;
  for (const line of lines) {
    const jumps = (at: number | null | undefined, last: number | null) => at != null && last !== null && at > last + 1;
    const run = found.at(-1);
    if (run && !jumps(line.old, old) && !jumps(line.new, now)) run.push(line);
    else found.push([line]);
    old = line.old ?? old;
    now = line.new ?? now;
  }
  return found;
}

/**
 * Where the lines are now: the same text in the same order on the same side. Of several such
 * places, the one whose surroundings fit best, then the one nearest to where it was.
 */
export function findPlace(file: DiffFile, place: CodePlace): LineRange | null {
  const code = codeLines(file);
  return findBy(reads, code, place) ?? (file.oldPath ? findOneSide(code, place) : null);
}

/** Of a file shown as deleted or as new before it was known to have moved: one side of it is as it was. */
function findOneSide(code: readonly CodeLine[], place: CodePlace): LineRange | null {
  const removed = place.lines.every(isRemoved);
  if (!removed && !place.lines.every(({ old }) => old == null)) return null;
  const other = removed ? "add" : "del";
  return findBy((line, wanted) => line.text === wanted.text, code.filter(({ line }) => line.kind !== other), place);
}

function findBy(reads: Reads, code: readonly CodeLine[], place: CodePlace): LineRange | null {
  const { before = [], after = [] } = place;
  const parts = runs(place.lines);
  let range = null as LineRange | null;
  for (const [index, lines] of parts.entries()) {
    const found = findRun(reads, code, lines, index === 0 ? before : [], index === parts.length - 1 ? after : [], range ? range.to + 1 : 0);
    if (!found) return null;
    range = { from: range?.from ?? found.from, to: found.to };
  }
  return range;
}

function findRun(
  reads: Reads,
  code: readonly CodeLine[],
  lines: readonly QuotedLine[],
  before: readonly string[],
  after: readonly string[],
  since: number,
): LineRange | null {
  let best: { range: LineRange; around: number; distance: number } | null = null;
  for (let at = 0; at + lines.length <= code.length; at++) {
    if (code[at]!.index < since || !lines.every((line, offset) => reads(code[at + offset]!.line, line))) continue;
    const end = at + lines.length;
    const around = alike(code, at - 1, -1, before) + alike(code, end, 1, after);
    const distance = Math.abs(numberOf(code[at]!.line) - numberOf(lines[0]!));
    if (best && (around < best.around || (around === best.around && distance >= best.distance))) continue;
    best = { range: { from: code[at]!.index, to: code[end - 1]!.index }, around, distance };
  }
  return best?.range ?? null;
}

/** `44`, `44–48`, or `45–48, removed`: by the numbers of the new version where there are any. */
export function linesLabel(lines: readonly QuotedLine[]): string {
  const added = lines.flatMap((line) => (line.new == null ? [] : [line.new]));
  const numbers = added.length > 0 ? added : lines.flatMap((line) => (line.old == null ? [] : [line.old]));
  const from = numbers[0];
  const to = numbers.at(-1);
  if (from === undefined) return "";
  const span = from === to ? String(from) : `${from}–${to}`;
  return added.length > 0 ? span : `${span}, removed`;
}

/** Of the shorter of the two, or as much of the longer. */
const SHARED = 2 / 3;

/**
 * Both show the same code, so one of them is enough: the same file, and lines that read the same
 * one after another, all of the shorter place or most of the longer.
 */
export function isSameCode(a: CodePlace, b: CodePlace): boolean {
  const names = [a.path, a.old_path].filter(Boolean);
  if (!names.includes(b.path) && !(b.old_path && names.includes(b.old_path))) return false;
  const [long, short] = a.lines.length < b.lines.length ? [b.lines, a.lines] : [a.lines, b.lines];
  let best = { length: 0, at: 0 };
  // `runs[j]`: how many lines read alike up to the one of `long` at hand and the one of `short` at `j`.
  let runs = new Array<number>(short.length + 1).fill(0);
  for (const line of long) {
    const next = [0];
    for (const [j, other] of short.entries()) {
      next[j + 1] = line.text === other.text && isRemoved(line) === isRemoved(other) ? runs[j]! + 1 : 0;
      if (next[j + 1]! > best.length) best = { length: next[j + 1]!, at: j + 1 };
    }
    runs = next;
  }
  // A brace alone is in every place.
  const says = short.slice(best.at - best.length, best.at).some(({ text }) => /[\p{L}\p{N}]/u.test(text));
  return says && (best.length === short.length || best.length >= long.length * SHARED);
}

/** The numbers the lines have now. */
export function quotedAt(file: DiffFile, { from, to }: LineRange): QuotedLine[] {
  return file.lines.slice(from, to + 1).filter(isCode).map(quoted);
}

export function placeName(place: CodePlace | null | undefined, lines = place?.lines): string {
  if (!place) return "The whole change";
  return `${baseName(place.path)}:${linesLabel(lines ?? [])}`;
}
