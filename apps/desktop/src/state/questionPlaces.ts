// Where the questions of a review stand in its diff as it is now.

import type { AskedFinding, CodePlace, QuotedLine } from "../api/protocol.gen";
import { type ChangesState, isBinary, shownDiffs } from "./changes";
import { type LineRange, findPlace, quotedAt } from "./codePlace";
import { shownFile } from "./diffRows";
import { onlyMoved } from "./renames";

export type Standing =
  /** Under these lines of its file, with the numbers they have now. */
  | { at: "lines"; range: LineRange; lines: QuotedLine[] }
  /** The file is changed, but its diff has no such lines, is cut short before them, or is none: the file only moved. */
  | { at: "head"; why: "outdated" | "cut" | "moved" }
  /** The file is no longer part of the change, or the question is about the whole of it. */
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
