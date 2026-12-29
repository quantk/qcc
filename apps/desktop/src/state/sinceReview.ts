// The diff of only what is new in a change since the user last reviewed it. It is a view: what is
// said of a line belongs to the whole change, so lines picked here get the numbers they have there,
// and threads are looked for here by those.

import type { CodePlace, EnvironmentChanges, QuotedLine, ThreadReview } from "../api/protocol.gen";
import { plural } from "../util/format";
import { type ChangesState, shownDiffs } from "./changes";
import { type LineRange, findPlace, placeOf, quotedAt } from "./codePlace";
import type { DiffFile, DiffLine } from "./diff";
import { shownFile } from "./diffRows";
import type { Standing } from "./questionPlaces";

/** The commit what is new is counted from, and what the user did at it. Null: nothing came since. */
export function reviewedAt({ head, reviewed, started }: Pick<ThreadReview, "head" | "reviewed" | "started">): { commit: string; how: "said" | "began" } | null {
  const commit = reviewed ?? started;
  return !commit || commit === head ? null : { commit, how: reviewed ? "said" : "began" };
}

/** `3 files, 2 commits by tomas`. */
export function newLine({ files, revisions = [] }: EnvironmentChanges): string {
  const authors = new Set(revisions.map(({ author }) => author));
  const [author] = authors;
  const commits = revisions.length > 0 && `${plural(revisions.length, "commit")}${authors.size === 1 && author ? ` by ${author}` : ""}`;
  return [plural(files.length, "file"), commits].filter(Boolean).join(", ");
}

const isNumbered = ({ kind }: DiffLine): boolean => kind === "add" || kind === "context";

/** The numbers a line the diff leaves out has: it is the same on both sides. */
function numberedAs({ lines }: DiffFile, wanted: number): number {
  let [old, now] = [1, 1];
  for (const line of lines) {
    if (line.newNo !== undefined && line.kind !== "del" && line.newNo > wanted) break;
    if (line.oldNo !== undefined && line.kind !== "add") old = line.oldNo + 1;
    if (line.newNo !== undefined && line.kind !== "del") now = line.newNo + 1;
  }
  return wanted - now + old;
}

/** Of several places that read the same none is surely the one. */
function findOnly(file: DiffFile, place: CodePlace): LineRange | null {
  const found = findPlace(file, place);
  if (!found) return null;
  const others = { ...file, lines: file.lines.map((line, index) => (index >= found.from && index <= found.to ? { ...line, kind: "note" as const } : line)) };
  return findPlace(others, place) ? null : found;
}

/**
 * Lines picked in the view, as the whole change has them. `whole`: the diff of the file in it,
 * if it is there and read. One the author wrote and took away again is in the view alone.
 */
export function placeInWhole(view: DiffFile, range: LineRange, whole: DiffFile | undefined, selected?: string): CodePlace | null {
  const picked = placeOf(view, range, selected);
  if (!picked) return null;
  // The old numbers of the view are those of the commit it begins at.
  if (!whole) return { ...picked, lines: picked.lines.map(({ text, old, new: now }) => (now == null ? { text, old } : { text, new: now })) };
  const lines = view.lines.slice(range.from, range.to + 1).filter(isNumbered);
  const numbers = lines.flatMap(({ newNo }) => newNo ?? []);
  const [first, last] = [numbers[0], numbers.at(-1)];
  if (first === undefined || last === undefined) {
    const found = findOnly(whole, picked);
    return (found && placeOf(whole, found, selected)) ?? picked;
  }
  const at = new Map(whole.lines.flatMap((line, index) => (isNumbered(line) && line.newNo !== undefined ? [[line.newNo, index] as const] : [])));
  const [from, to] = [at.get(first), at.get(last)];
  if (from !== undefined && to !== undefined) return placeOf(whole, { from, to }, selected);
  // Hidden between the hunks of the whole diff, so the lines around are the same in both.
  const quoted = lines.map((line): QuotedLine => {
    const index = at.get(line.newNo!);
    return index === undefined ? { text: line.text, old: numberedAs(whole, line.newNo!), new: line.newNo } : quotedAt(whole, { from: index, to: index })[0]!;
  });
  const kept = placeOf({ ...view, lines: view.lines.map((line) => (line.kind === "del" ? { ...line, kind: "note" } : line)) }, range, selected);
  return { ...picked, old_path: whole.oldPath, lines: quoted, before: kept?.before, after: kept?.after };
}

/** What the numbers of a place are of: the commit shown, the one the view begins at, or another. */
export type Numbers = "now" | "then" | null;

/**
 * Where a thread stands in the view; null when it does not, though its file may be there. `whole`:
 * where it stands in the whole change, which has no lines for it once the author took them away:
 * the view still shows them go.
 */
export function standingInView(view: ChangesState, path: string | null, place: CodePlace | null, whole: Standing, numbers: Numbers): Standing | null {
  if (path === null || !view.changes?.files.some((file) => file.path === path)) return null;
  const file = shownFile(shownDiffs(view).get(path));
  const lines = whole.at === "lines" ? whole.lines : place?.lines;
  if (lines && lines.length > 0) {
    if (!file) return { at: "unread" };
    const removed = lines.every((line) => line.new == null);
    const found = removed
      ? place && findOnly(file, place)
      : whole.at === "lines" || numbers === "now"
        ? numbered(file, lines)
        : numbers === "then"
          ? leftAt(file, lines)
          : null;
    if (found) return { at: "lines", range: found, lines: quotedAt(file, found) };
  }
  return whole.at === "head" ? whole : null;
}

function numbered({ lines }: DiffFile, quoted: readonly QuotedLine[]): LineRange | null {
  const numbers = quoted.flatMap((line) => line.new ?? []);
  const at = (number: number | undefined) => lines.findIndex((line) => isNumbered(line) && line.newNo === number);
  const [from, to] = [at(numbers[0]), at(numbers.at(-1))];
  return from < 0 || to < from ? null : { from, to };
}

/** By the numbers they had, and the text: what the target brought may have moved them. */
function leftAt({ lines }: DiffFile, quoted: readonly QuotedLine[]): LineRange | null {
  const numbers = quoted.filter((line) => line.new != null);
  const at = (wanted: QuotedLine | undefined) =>
    lines.findIndex(({ kind, oldNo, text }) => (kind === "del" || kind === "context") && oldNo === wanted?.new && text === wanted?.text);
  const [from, to] = [at(numbers[0]), at(numbers.at(-1))];
  return from < 0 || to < from ? null : { from, to };
}
