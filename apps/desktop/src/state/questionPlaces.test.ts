import { describe, expect, it } from "vitest";

import type { ChangedFile, CodePlace } from "../api/protocol.gen";
import { type ChangesState, EMPTY, withRevealed } from "./changes";
import { parseDiff } from "./diff";
import { isOutdated, standingOf } from "./questionPlaces";

const HEAD = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n";
const DIFF = parseDiff(`${HEAD}@@ -30,2 +30,3 @@\n fn main() {\n+    new();\n }\n`)[0]!;
const WHOLE = parseDiff(
  `${HEAD}@@ -1,31 +1,32 @@\n${Array.from({ length: 29 }, (_, at) => ` line ${at + 1}`).join("\n")}\n fn main() {\n+    new();\n }\n`,
)[0]!;

const changed = (path: string, additions: number | null = 1): ChangedFile => ({ path, kind: "modified", additions, deletions: 0 });

function state(change: Partial<ChangesState> = {}): ChangesState {
  return {
    ...EMPTY,
    changes: { files: [changed("a.rs"), changed("logo.png", null)] } as ChangesState["changes"],
    diffs: new Map([["a.rs", { state: "read", file: DIFF, truncated: false, stale: false }]]),
    ...change,
  };
}

const place = (text: string, at: { old?: number; new?: number } = { new: 31 }, path = "a.rs"): CodePlace => ({
  path,
  lines: [{ ...at, text }],
});

describe("standingOf", () => {
  it("puts a question under its lines, with the numbers they have now", () => {
    expect(standingOf(state(), place("    new();", { new: 12 }))).toMatchObject({
      at: "lines",
      range: { from: 2, to: 2 },
      lines: [{ new: 31, text: "    new();" }],
    });
  });

  it("keeps one about the whole change, or a file no longer in it, over the diff", () => {
    expect(standingOf(state(), null)).toEqual({ at: "lead", outdated: false });
    expect(standingOf(state(), place("x", { new: 1 }, "gone.rs"))).toEqual({ at: "lead", outdated: true });
    expect(standingOf(state({ changes: null }), place("x"))).toEqual({ at: "lead", outdated: false });
  });

  it("waits for a diff that is not read", () => {
    expect(standingOf(state({ diffs: new Map() }), place("    new();"))).toEqual({ at: "unread" });
  });

  it("looks among the lines the diff leaves out before calling it outdated, and shows them", () => {
    const hidden = place("line 5", { old: 5, new: 5 });
    expect(standingOf(state(), hidden)).toEqual({ at: "folded" });
    const read = state({ wholes: new Map([["a.rs", { state: "read", file: WHOLE }]]) });
    expect(standingOf(read, hidden)).toEqual({ at: "folded", hidden: { from: 5, to: 5 } });
    const shown = withRevealed(read, "a.rs", { from: 5, to: 5 });
    expect(standingOf(shown, hidden)).toMatchObject({ at: "lines" });
    expect(withRevealed(shown, "a.rs", { from: 5, to: 5 })).toBe(shown);
    expect(standingOf(read, place("gone"))).toEqual({ at: "head", why: "outdated" });
  });

  it("keeps one about a file that only moved with the file", () => {
    const only = { ...changed("a.rs", 0), old_path: "b.rs" };
    const standing = standingOf(state({ changes: { files: [only] } as ChangesState["changes"] }), place("fn main() {"));
    expect(standing).toEqual({ at: "head", why: "moved" });
    expect(isOutdated(standing)).toBe(false);
  });

  it("does not call it outdated where the diff is cut short", () => {
    const cut = state({ diffs: new Map([["a.rs", { state: "read", file: DIFF, truncated: true, stale: false }]]) });
    expect(standingOf(cut, place("far below"))).toEqual({ at: "head", why: "cut" });
  });
});
