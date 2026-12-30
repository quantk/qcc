import { describe, expect, it } from "vitest";

import { findPlace, isSameCode, linesLabel, placeName, placeOf, placeProblem, quotedAt } from "./codePlace";
import { type DiffFile, parseDiff } from "./diff";

const file = (body: string): DiffFile =>
  parseDiff(`diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n${body}`)[0]!;

const BEFORE = file(`@@ -10,5 +10,5 @@
 fn main() {
-    old();
+    new();
     done();
 }
@@ -40,3 +40,3 @@
 fn other() {
     done();
 }
`);

describe("placeOf", () => {
  it("quotes the lines with their numbers on each side and what is around them", () => {
    expect(placeOf(BEFORE, { from: 2, to: 3 })).toEqual({
      path: "src/a.rs",
      lines: [
        { old: 11, text: "    old();" },
        { new: 11, text: "    new();" },
      ],
      before: ["fn main() {"],
      after: ["    done();", "}", "fn other() {"],
    });
  });

  it("leaves out hunk headers, and is null for them alone", () => {
    expect(placeOf(BEFORE, { from: 5, to: 7 })?.lines.map((line) => line.text)).toEqual(["}", "fn other() {"]);
    expect(placeOf(BEFORE, { from: 6, to: 6 })).toBeNull();
  });

  it("keeps the part of a line that was selected, but not the line itself", () => {
    expect(placeOf(BEFORE, { from: 3, to: 3 }, " new ")?.selected).toBe("new");
    expect(placeOf(BEFORE, { from: 3, to: 3 }, "new();")?.selected).toBeUndefined();
    expect(placeOf(BEFORE, { from: 2, to: 3 }, "new")?.selected).toBeUndefined();
  });

  it("says when it is too much for one question", () => {
    const long = file(`@@ -0,0 +1,600 @@\n${Array.from({ length: 600 }, (_, at) => `+line ${at}`).join("\n")}\n`);
    expect(placeProblem(placeOf(long, { from: 1, to: 600 })!)).toMatch(/up to 500/);
    expect(placeProblem(placeOf(long, { from: 1, to: 500 })!)).toBeNull();
  });
});

describe("findPlace", () => {
  it("finds the lines where they were", () => {
    for (const range of [{ from: 1, to: 1 }, { from: 2, to: 3 }, { from: 4, to: 4 }, { from: 8, to: 8 }]) {
      expect(findPlace(BEFORE, placeOf(BEFORE, range)!)).toEqual(range);
    }
  });

  it("follows them once the code above moved them, over a line that reads the same", () => {
    const place = placeOf(BEFORE, { from: 8, to: 8 })!;
    const moved = file(`@@ -10,5 +10,8 @@
 fn main() {
-    old();
+    one();
+    two();
+    new();
     done();
 }
@@ -40,3 +43,3 @@
 fn other() {
     done();
 }
`);
    const found = findPlace(moved, place)!;
    expect(quotedAt(moved, found)).toEqual([{ old: 41, new: 44, text: "    done();" }]);
  });

  it("takes the nearest of places that read the same around", () => {
    const same = file("@@ -1,6 +1,6 @@\n a\n b\n a\n b\n a\n b\n");
    const place = { path: "src/a.rs", lines: [{ old: 3, new: 3, text: "a" }] };
    expect(findPlace(same, place)).toEqual({ from: 3, to: 3 });
  });

  it("keeps to the side: a removed line is not the same one added", () => {
    const place = placeOf(BEFORE, { from: 2, to: 2 })!;
    const back = file("@@ -10,2 +10,3 @@\n fn main() {\n+    old();\n     done();\n");
    expect(findPlace(back, place)).toBeNull();
  });

  it("does not find lines that were changed or torn apart", () => {
    const place = placeOf(BEFORE, { from: 3, to: 4 })!;
    expect(findPlace(file("@@ -10,2 +10,3 @@\n fn main() {\n+    new();\n+    more();\n     done();\n"), place)).toBeNull();
  });
});

describe("a place picked across a fold", () => {
  const place = placeOf(BEFORE, { from: 5, to: 7 })!;

  it("is found with the lines between shown or not", () => {
    expect(findPlace(BEFORE, place)).toEqual({ from: 5, to: 7 });
    const opened = file("@@ -13,4 +13,4 @@\n }\n \n // between\n fn other() {\n");
    expect(findPlace(opened, { ...place, before: [], after: [] })).toEqual({ from: 1, to: 4 });
  });
});

describe("labels", () => {
  it("numbers the lines as they are now, and removed ones as they were", () => {
    expect(linesLabel([{ old: 4, text: "" }, { new: 4, text: "" }, { new: 6, text: "" }])).toBe("4–6");
    expect(linesLabel([{ new: 4, text: "" }])).toBe("4");
    expect(linesLabel([{ old: 4, text: "" }, { old: 5, text: "" }])).toBe("4–5, removed");
    expect(placeName({ path: "src/a.rs", lines: [{ new: 4, text: "" }] })).toBe("a.rs:4");
    expect(placeName(null)).toBe("The whole change");
  });
});

describe("a place in a file that moved", () => {
  const moved: DiffFile = { ...BEFORE, oldPath: "lib/a.rs" };

  it("has both paths", () => {
    expect(placeOf(moved, { from: 2, to: 2 })).toMatchObject({ path: "src/a.rs", old_path: "lib/a.rs", lines: [{ old: 11 }] });
    expect(placeOf(BEFORE, { from: 2, to: 2 })).not.toHaveProperty("old_path");
  });

  it("is found from when the file was shown as deleted and as new", () => {
    const place = (lines: { old?: number; new?: number; text: string }[]) => ({ path: "src/a.rs", lines });
    const gone = place([{ old: 10, text: "fn main() {" }, { old: 11, text: "    old();" }, { old: 12, text: "    done();" }]);
    expect(findPlace(moved, gone)).toEqual({ from: 1, to: 4 });
    expect(findPlace(BEFORE, gone)).toBeNull();
    const fresh = place([{ new: 10, text: "fn main() {" }, { new: 11, text: "    new();" }]);
    expect(findPlace(moved, fresh)).toEqual({ from: 1, to: 3 });
    expect(findPlace(BEFORE, fresh)).toBeNull();
    // A line of the new version is not one that was deleted.
    expect(findPlace(moved, place([{ old: 11, text: "    new();" }]))).toBeNull();
  });
});

describe("isSameCode", () => {
  const at = (texts: string[], first = 1, path = "src/a.rs") => ({ path, lines: texts.map((text, index) => ({ new: first + index, text })) });
  const six = ["fn a() {", "  one();", "  two();", "  three();", "  four();", "}"];

  it("is one place inside the other, wherever the lines went", () => {
    expect(isSameCode(at(six), at(six.slice(1, 3), 40))).toBe(true);
    expect(isSameCode(at(["  two();"]), at(six))).toBe(true);
    expect(isSameCode(at(six), at(six))).toBe(true);
    const moved = { ...at(six, 1, "src/b.rs"), old_path: "src/a.rs" };
    expect(isSameCode(at(six), moved)).toBe(true);
  });

  it("is two places with most of their lines in common", () => {
    expect(isSameCode(at(six), at([...six.slice(1), "", "fn b() {"]))).toBe(true);
    expect(isSameCode(at(six), at([...six.slice(3), "", "fn b() {", "  five();"]))).toBe(false);
  });

  it("is not code that changed, nor that of another file", () => {
    expect(isSameCode(at(six), at(["fn a() {", "  one();", "  other();", "  three();", "  four();", "}"]))).toBe(false);
    expect(isSameCode(at(six), at(six, 1, "src/c.rs"))).toBe(false);
    const removed = { path: "src/a.rs", lines: six.map((text, index) => ({ old: index + 1, text })) };
    expect(isSameCode(at(six), removed)).toBe(false);
  });

  it("is not a brace that both have", () => {
    expect(isSameCode(at(six), at(["}"], 90))).toBe(false);
  });
});
