// Where the threads of a review stand in its diff as it is now.

import type { AskedFinding, CodePlace, DiffLine, KeptDiscussion, QuotedLine } from "../api/protocol.gen";
import { type ChangesState, isBinary, shownDiffs } from "./changes";
import { type LineRange, findPlace, quotedAt } from "./codePlace";
import { shownFile } from "./diffRows";
import type { DiffFile } from "./diff";
import { fileNow, onlyMoved, placeNow } from "./renames";

export type Standing =
  /** Under these lines of its file, with the numbers they have now. */
  | { at: "lines"; range: LineRange; lines: QuotedLine[] }
  /** The file is changed, but its diff has no such lines, is cut short before them, or is none: the file only moved. */
  | { at: "head"; why: "outdated" | "cut" | "moved" }
  /** It is about the file as a whole, or about lines of a commit newer than the one shown. */
  | { at: "head"; why: "file" | "newer" }
  /** The file is no longer part of the change, or the thread is about the whole of it. */
  | { at: "lead"; outdated: boolean }
  /** The diff of the file is not read yet. */
  | { at: "unread" }
  /** Among the lines the diff leaves out: `hidden` once it is known which, by their new numbers. */
  | { at: "folded"; hidden?: { from: number; to: number } };

export function standingOf(state: ChangesState, place: CodePlace | null | undefined): Standing {
  if (!place) return { at: "lead", outdated: false };
  const changed = state.changes?.files.find((file) => file.path === place.path);
  if (!changed) return { at: "lead", outdated: state.changes !== null };
  if (isBinary(changed)) return { at: "lead", outdated: true };
  if (onlyMoved(changed)) return { at: "head", why: "moved" };
  const diff = shownDiffs(state).get(place.path);
  const file = shownFile(diff);
  if (!file) return diff?.state === "failed" ? { at: "lead", outdated: false } : { at: "unread" };
  const range = findPlace(file, place);
  if (range) return { at: "lines", range, lines: quotedAt(file, range) };
  if (diff?.state === "read" && diff.truncated) return { at: "head", why: "cut" };
  if (!file.gaps?.size) return { at: "head", why: "outdated" };
  const whole = state.wholes.get(place.path);
  if (!whole || whole.state === "reading") return { at: "folded" };
  const inWhole = whole.state === "read" ? findPlace(whole.file, place) : null;
  if (whole.state !== "read" || !inWhole) return { at: "head", why: "outdated" };
  const numbers = quotedAt(whole.file, inWhole).flatMap((line) => (line.new == null ? [] : [line.new]));
  if (numbers.length === 0) return { at: "head", why: "outdated" };
  return { at: "folded", hidden: { from: numbers[0]!, to: numbers.at(-1)! } };
}

/** Lines of a file the change leaves alone are not in the diff, and it did not lose them. */
export function noteStanding(state: ChangesState, place: CodePlace | null | undefined, finding?: AskedFinding | null): Standing {
  return finding?.outside ? { at: "lead", outdated: false } : standingOf(state, place);
}

export function isOutdated(standing: Standing | undefined): boolean {
  return standing?.at === "head" ? standing.why === "outdated" : standing?.at === "lead" && standing.outdated;
}

export const isNewer = (standing: Standing | undefined): boolean => standing?.at === "head" && standing.why === "newer";

/** The commits the numbers of a discussion are read by. */
export type Commits = {
  /** The one under review. */
  shown: string | undefined;
  /** The latest there was as the discussions were read. */
  latest: string | null | undefined;
};

/** A discussion has the numbers of its lines; what they read is known once the review was at their commit. */
export function discussionStanding(state: ChangesState, { discussion: { place }, code }: KeptDiscussion, { shown, latest }: Commits): Standing {
  if (!place) return { at: "lead", outdated: false };
  const files = state.changes?.files ?? [];
  const found = code ? standingOf(state, placeNow(files, code)) : null;
  if (found && !isOutdated(found)) return found;
  const file = fileNow(files, place);
  const newer = place.head != null && place.head === latest && place.head !== shown;
  if (!file) return { at: "lead", outdated: state.changes !== null && !newer };
  if (!place.lines) return { at: "head", why: "file" };
  if (newer) return { at: "head", why: "newer" };
  if (code || place.head !== shown) return { at: "head", why: "outdated" };
  const diff = shownFile(shownDiffs(state).get(file.path));
  if (!diff) return { at: "unread" };
  const range = numbered(diff, place.lines);
  return range ? { at: "lines", range, lines: quotedAt(diff, range) } : { at: "head", why: "cut" };
}

function numbered({ lines }: DiffFile, [first, last]: [DiffLine, DiffLine]): LineRange | null {
  const at = (wanted: DiffLine) =>
    lines.findIndex(({ kind, oldNo, newNo }) => (wanted.new != null ? kind !== "del" && newNo === wanted.new : kind === "del" && oldNo === wanted.old));
  const [from, to] = [at(first), at(last)];
  return from < 0 || to < from ? null : { from, to };
}
