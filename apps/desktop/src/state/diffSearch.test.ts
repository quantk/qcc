import { describe, expect, it } from "vitest";

import type { ChangedFile } from "../api/protocol.gen";
import type { FileDiff } from "./changes";
import { parseDiff } from "./diff";
import {
  hitMarks,
  hitRow,
  keepCurrent,
  markedPieces,
  searchChanges,
  searchPattern,
  spansIn,
  stepHit,
} from "./diffSearch";

function changed(path: string, fields: Partial<ChangedFile> = {}): ChangedFile {
  return { path, kind: "modified", additions: 1, deletions: 1, ...fields };
}

function read(text: string): FileDiff {
  return { state: "read", file: parseDiff(text)[0]!, truncated: false, stale: false };
}

const files = [changed("src/Foo.ts"), changed("big.ts"), changed("img.png", { additions: null, deletions: null }), changed("b.ts")];
const diffs = new Map<string, FileDiff>([
  ["src/Foo.ts", read("--- a/src/Foo.ts\n+++ b/src/Foo.ts\n@@ -1,2 +1,2 @@ foo\n-const foo = 1;\n+const FOO = foo;\n keep\n")],
  ["b.ts", read("--- a/b.ts\n+++ b/b.ts\n@@ -3 +3 @@\n-x\n+food\n")],
]);

describe("searchChanges", () => {
  it("finds a file that moved by where it was", () => {
    const moved = changed("lib/a.ts", { old_path: "src/a.ts", additions: 0, deletions: 0 });
    const { hits } = searchChanges("a.ts", [moved], new Map([["lib/a.ts", read("--- a/lib/a.ts\n+++ b/lib/a.ts\n")]]));
    // As `src/a.ts → lib/a.ts` is drawn.
    expect(hits).toEqual([
      { path: "lib/a.ts", index: null, start: 4, end: 8 },
      { path: "lib/a.ts", index: null, start: 15, end: 19 },
    ]);
  });

  it("finds the query in paths and lines, ignoring case, in the order shown", () => {
    const { hits, unread, capped } = searchChanges("foo", files, diffs);
    expect(hits).toEqual([
      { path: "src/Foo.ts", index: null, start: 4, end: 7 },
      { path: "src/Foo.ts", index: 1, start: 6, end: 9 },
      { path: "src/Foo.ts", index: 2, start: 6, end: 9 },
      { path: "src/Foo.ts", index: 2, start: 12, end: 15 },
      { path: "b.ts", index: 2, start: 0, end: 3 },
    ]);
    // big.ts is not read; a binary file has no lines to read.
    expect(unread).toBe(1);
    expect(capped).toBe(false);
  });

  it("skips hunk headers and takes the query literally", () => {
    expect(searchChanges("@@", files, diffs).hits).toEqual([]);
    expect(searchChanges("o.", files, diffs).hits.map(hitRow)).toEqual(["f:src/Foo.ts"]);
    expect(searchChanges("", files, diffs).hits).toEqual([]);
  });
});

describe("searchPattern", () => {
  it("matches every occurrence, across case and in Unicode", () => {
    expect(spansIn(searchPattern("ab")!, "AB ab aB")).toEqual([
      { start: 0, end: 2 },
      { start: 3, end: 5 },
      { start: 6, end: 8 },
    ]);
    expect(spansIn(searchPattern("привет")!, "Привет, ПРИВЕТ")).toHaveLength(2);
    expect(searchPattern("")).toBeNull();
  });
});

describe("going through hits", () => {
  const order = files.map((file) => file.path);
  const hits = searchChanges("foo", files, diffs).hits;

  it("steps around both ways", () => {
    expect(stepHit(4, 5, 1)).toBe(0);
    expect(stepHit(0, 5, -1)).toBe(4);
    expect(stepHit(0, 0, 1)).toBe(0);
  });

  it("keeps the hit gone to, or goes to the next one after it", () => {
    expect(keepCurrent(hits[3]!, hits, order)).toBe(3);
    expect(keepCurrent({ path: "src/Foo.ts", index: 2, start: 9, end: 12 }, hits, order)).toBe(3);
    expect(keepCurrent({ path: "big.ts", index: 4, start: 0, end: 1 }, hits, order)).toBe(4);
    expect(keepCurrent({ path: "b.ts", index: 9, start: 0, end: 1 }, hits, order)).toBe(0);
    expect(keepCurrent(null, hits, order)).toBe(0);
  });

  it("marks the hits by line and path, the current one apart", () => {
    const marks = hitMarks(hits, 3);
    expect(marks.paths.get("src/Foo.ts")).toEqual([{ start: 4, end: 7, current: false }]);
    expect(marks.lines.get("src/Foo.ts")?.get(2)).toEqual([
      { start: 6, end: 9, current: false },
      { start: 12, end: 15, current: true },
    ]);
    expect(markedPieces("src/Foo.ts", marks.paths.get("src/Foo.ts")!)).toEqual([
      { text: "src/", mark: null },
      { text: "Foo", mark: "hit" },
      { text: ".ts", mark: null },
    ]);
  });
});
