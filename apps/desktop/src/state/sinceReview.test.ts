import { describe, expect, it } from "vitest";

import type { ChangedFile } from "../api/protocol.gen";
import { type ChangesState, EMPTY, reading, withChanges, withDiff } from "./changes";
import { type LineRange, placeOf } from "./codePlace";
import { type DiffFile, parseDiff } from "./diff";
import type { Standing } from "./questionPlaces";
import { newLine, placeInWhole, reviewedAt, standingInView } from "./sinceReview";

const text = (body: string) => `diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n${body}`;
const file = (body: string): DiffFile => parseDiff(text(body))[0]!;

/** The author added `one` and `two` over a file of the base, and `three` further down. */
const WHOLE = `@@ -1,4 +1,5 @@
 top
-gone
+one
+two
 a
 b
@@ -20,3 +21,4 @@
 x
+three
 y
 z
`;
/** Since the review `two` came in place of `draft`, and something was said at a line the change leaves alone. */
const SINCE = `@@ -1,5 +1,5 @@
 top
 one
-draft
+two
 a
 b
@@ -10,3 +10,2 @@
 k
-extra
 l
`;
const at = (file: DiffFile, line: string): LineRange => {
  const index = file.lines.findIndex((one) => one.text === line);
  return { from: index, to: index };
};
const pick = (line: string, whole: DiffFile | undefined = file(WHOLE)) => placeInWhole(file(SINCE), at(file(SINCE), line), whole)?.lines;

describe("lines picked in what is new", () => {
  it("get the numbers they have in the whole change", () => {
    expect(pick("two")).toEqual([{ new: 3, text: "two" }]);
    // Of the author's too, though the view has it as it was.
    expect(pick("one")).toEqual([{ new: 2, text: "one" }]);
    expect(pick("a")).toEqual([{ old: 3, new: 4, text: "a" }]);
    const both = placeInWhole(file(SINCE), { from: 2, to: 5 }, file(WHOLE));
    expect(both?.lines.map((line) => line.text)).toEqual(["one", "two", "a"]);
  });

  it("are counted where the whole diff leaves them out", () => {
    expect(pick("k")).toEqual([{ old: 9, new: 10, text: "k" }]);
    expect(placeInWhole(file(SINCE), at(file(SINCE), "l"), file(WHOLE))).toMatchObject({ lines: [{ old: 10, new: 11 }], before: ["a", "b", "k"] });
  });

  it("have no other numbers when the author took them away again, or the whole is not known", () => {
    expect(pick("draft")).toEqual([{ old: 3, text: "draft" }]);
    expect(placeInWhole(file(SINCE), at(file(SINCE), "a"), undefined)?.lines).toEqual([{ new: 4, text: "a" }]);
  });

  it("are the removed ones of the whole change if they surely are", () => {
    const view = file("@@ -1,3 +1,2 @@\n top\n-gone\n one\n");
    expect(placeInWhole(view, at(view, "gone"), file(WHOLE))?.lines).toEqual([{ old: 2, text: "gone" }]);
    const twice = file("@@ -1,4 +1,2 @@\n top\n-gone\n-gone\n one\n");
    expect(placeInWhole(view, at(view, "gone"), twice)?.lines).toEqual([{ old: 2, text: "gone" }]);
  });
});

function state(body: string, path = "a.ts"): ChangesState {
  const changed: ChangedFile = { path, kind: "modified", additions: 1, deletions: 1 };
  const listed = withChanges(EMPTY, { files: [changed] });
  return withDiff(reading(listed, [path]), [path], { diff: text(body) });
}
const view = state(SINCE);
const lines = (line: string): Standing => {
  const whole = file(WHOLE);
  const range = at(whole, line);
  return { at: "lines", range, lines: placeOf(whole, range)!.lines };
};
const place = (line: string) => placeOf(file(WHOLE), at(file(WHOLE), line));

describe("a thread in what is new", () => {
  it("stands under its lines, by the numbers they have", () => {
    expect(standingInView(view, "a.ts", place("two"), lines("two"), null)).toMatchObject({ at: "lines", lines: [{ new: 3 }] });
    expect(standingInView(view, "a.ts", place("one"), lines("one"), null)).toMatchObject({ at: "lines", lines: [{ new: 2 }] });
  });

  it("is not there when its lines or its file are not", () => {
    expect(standingInView(view, "a.ts", place("three"), lines("three"), "now")).toBeNull();
    expect(standingInView(view, "a.ts", place("gone"), lines("gone"), "now")).toBeNull();
    expect(standingInView(view, "b.ts", place("two"), lines("two"), "now")).toBeNull();
    expect(standingInView(view, null, null, { at: "lead", outdated: false }, "now")).toBeNull();
  });

  it("stands under its lines as the author took them away", () => {
    const outdated: Standing = { at: "head", why: "outdated" };
    const said = (line: string, number: number) => ({ path: "a.ts", lines: [{ new: number, text: line }] });
    const range = at(file(SINCE), "draft");
    expect(standingInView(view, "a.ts", said("draft", 3), outdated, "then")).toMatchObject({ at: "lines", range, lines: [{ old: 3 }] });
    expect(standingInView(view, "a.ts", said("draft", 3), { at: "lead", outdated: true }, "then")).toMatchObject({ at: "lines", range });
    // By another commit the numbers say nothing, and another text is another line.
    expect(standingInView(view, "a.ts", said("draft", 3), outdated, null)).toEqual(outdated);
    expect(standingInView(view, "a.ts", said("other", 3), outdated, "then")).toEqual(outdated);
  });

  it("stands over the file when it is about lines that are no more", () => {
    const outdated: Standing = { at: "head", why: "outdated" };
    expect(standingInView(view, "a.ts", place("three"), outdated, null)).toEqual(outdated);
  });

  it("is under a line of the view alone if it was said of this commit", () => {
    const said = { path: "a.ts", lines: [{ new: 4, text: "a" }] };
    expect(standingInView(view, "a.ts", said, { at: "lead", outdated: true }, "now")).toMatchObject({ at: "lines" });
    expect(standingInView(view, "a.ts", said, { at: "lead", outdated: true }, null)).toBeNull();
  });
});

describe("what is new", () => {
  it("is counted from the last word of the user, or from where they began", () => {
    expect(reviewedAt({ head: "c" })).toBeNull();
    expect(reviewedAt({ head: "c", started: "a" })).toEqual({ commit: "a", how: "began" });
    expect(reviewedAt({ head: "c", started: "a", reviewed: "b" })).toEqual({ commit: "b", how: "said" });
    expect(reviewedAt({ head: "c", started: "a", reviewed: "c" })).toBeNull();
  });

  it("is told in a line", () => {
    const files = [{ path: "a.ts", kind: "modified" as const }];
    const by = (...authors: string[]) => authors.map((author, index) => ({ id: String(index), title: "t", at: 1, author }));
    expect(newLine({ files, revisions: by("tomas", "tomas") })).toBe("1 file, 2 commits by tomas");
    expect(newLine({ files, revisions: by("tomas", "priya") })).toBe("1 file, 2 commits");
    expect(newLine({ files })).toBe("1 file");
  });
});
