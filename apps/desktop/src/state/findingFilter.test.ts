import { describe, expect, it } from "vitest";

import type { Finding, Severity, Thread, ThreadPrereview } from "../api/protocol.gen";
import { type FindingFilter, EVERYTHING, filterOf, levelsOf, withAll, withLevel } from "./findingFilter";
import { arrangeNotes, isShown, talksOf } from "./findingTalks";

const finding = (id: string, severity: Severity): Finding => ({
  id,
  title: id,
  severity,
  kind: "bug",
  seen: true,
  place: { path: "a.rs", lines: [{ new: 1, text: "x" }] },
});

const ALL = [finding("h", "high"), finding("m", "medium"), finding("l", "low")];

const reviewed = ({ hidden, off }: FindingFilter = EVERYTHING, findings = ALL, dismissed: Finding[] = []): ThreadPrereview => ({
  runs: 1,
  report: { head: "abc", at: 1, findings },
  dismissed,
  hidden,
  hidden_severities: [...off],
});

const shown = (prereview: ThreadPrereview, questions: Thread[] = [], peeked: string | null = null) =>
  arrangeNotes({ review: { prereview }, questions, peeked, asking: false }).map(({ id }) => id);

const asked = (about: string, done = false) =>
  ({ id: `q-${about}`, status: "idle", last_turn_status: "completed", question: { head: "abc", done, finding: { id: about, title: about } } }) as Thread;

describe("the filter of findings", () => {
  it("shows the levels that are on, in every combination", () => {
    const cases: [Severity[], string[]][] = [
      [[], ["h", "m", "l"]],
      [["high"], ["m", "l"]],
      [["medium"], ["h", "l"]],
      [["low"], ["h", "m"]],
      [["high", "medium"], ["l"]],
      [["high", "low"], ["m"]],
      [["medium", "low"], ["h"]],
      [["high", "medium", "low"], []],
    ];
    for (const [off, left] of cases) {
      expect(shown(reviewed({ hidden: false, off }))).toEqual(left);
      expect(shown(reviewed({ hidden: true, off }))).toEqual([]);
    }
  });

  it("shows all of a review from before there were levels, or none of it if it was hidden", () => {
    const before = { runs: 1, report: { head: "abc", at: 1, findings: ALL } };
    expect(shown(before)).toEqual(["h", "m", "l"]);
    expect(filterOf({ ...before, hidden: true })).toEqual({ hidden: true, off: [] });
    expect(shown({ ...before, hidden: true })).toEqual([]);
  });

  it("keeps what was asked about, whatever its level, and what was gone to", () => {
    const prereview = reviewed({ hidden: false, off: ["medium", "low"] });
    expect(shown(prereview, [asked("l")])).toEqual(["h", "l"]);
    expect(shown(prereview, [asked("l", true)])).toEqual(["h", "l"]);
    expect(shown(prereview, [], "m")).toEqual(["h", "m"]);
    expect(shown(reviewed({ hidden: true, off: [] }), [asked("l")])).toEqual(["l"]);
    expect(isShown({ prereview }, ALL[1]!, talksOf([asked("m")]), null)).toBe(true);
  });

  it("counts what is in the code, skipped or not, and has no level without findings", () => {
    const more = [...ALL.slice(0, 2), finding("m2", "medium")];
    expect(levelsOf(reviewed({ hidden: false, off: ["medium"] }, more, [more[1]!]))).toEqual([
      { severity: "high", count: 1, shown: true },
      { severity: "medium", count: 2, shown: false },
    ]);
    expect(levelsOf(reviewed(EVERYTHING, [ALL[0]!], [ALL[0]!]))).toEqual([{ severity: "high", count: 1, shown: true }]);
    expect(levelsOf(reviewed(EVERYTHING, []))).toEqual([]);
    expect(levelsOf(undefined)).toEqual([]);
  });

  it("turns a level off and on", () => {
    const off = withLevel(reviewed(), "low");
    expect(off).toEqual({ hidden: false, off: ["low"] });
    expect(withLevel(reviewed(off), "low")).toEqual(EVERYTHING);
  });

  it("goes back from all hidden to what was chosen before", () => {
    const chosen: FindingFilter = { hidden: false, off: ["low"] };
    const none = withAll(reviewed(chosen));
    expect(none).toEqual({ hidden: true, off: ["low"] });
    expect(withAll(reviewed(none))).toEqual(chosen);
  });

  it("takes the last level off as hiding all, to be brought back with it", () => {
    const last = withLevel(reviewed({ hidden: false, off: ["medium", "low"] }), "high");
    expect(last).toEqual({ hidden: true, off: ["medium", "low"] });
    expect(withAll(reviewed(last))).toEqual({ hidden: false, off: ["medium", "low"] });
  });

  it("shows the level picked alone when all are hidden", () => {
    expect(withLevel(reviewed({ hidden: true, off: [] }), "high")).toEqual({ hidden: false, off: ["medium", "low"] });
  });

  it("does not leave the button without an effect when a new result has only levels that are off", () => {
    const only = reviewed({ hidden: false, off: ["low"] }, [ALL[2]!]);
    expect(withAll(only)).toEqual(EVERYTHING);
  });
});
