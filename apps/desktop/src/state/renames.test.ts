import { describe, expect, it } from "vitest";

import type { ChangedFile, Finding, Thread } from "../api/protocol.gen";
import { briefPathLabel, fileNow, onlyMoved, pathLabel, pathLabelIn, pathNow, placeNow, questionsNow, reviewNow, shortPathLabel } from "./renames";

const changed = (path: string, old_path?: string, fields: Partial<ChangedFile> = {}): ChangedFile => ({
  path,
  old_path,
  kind: "modified",
  additions: 1,
  deletions: 1,
  ...fields,
});

const files = [changed("lib/a.rs", "src/a.rs"), changed("b.rs")];
const place = (path: string, old_path?: string) => ({ path, old_path, lines: [{ new: 1, text: "x" }] });

describe("how a file that moved is called", () => {
  it("has both paths, or the only one", () => {
    expect(files.map(pathLabel)).toEqual(["src/a.rs → lib/a.rs", "b.rs"]);
  });

  it("is shortened by the folders both paths share", () => {
    const short = (old_path: string, path: string) => shortPathLabel({ path, old_path });
    expect(short("src/chat/Card.tsx", "src/features/chat/ui/Card.tsx")).toBe("src/{chat → features/chat/ui}/Card.tsx");
    expect(short("src/a.rs", "src/b.rs")).toBe("src/{a.rs → b.rs}");
    expect(short("src/a.rs", "lib/a.rs")).toBe("{src → lib}/a.rs");
    expect(short("a.rs", "src/a.rs")).toBe("{ → src}/a.rs");
    expect(short("x/x/a.rs", "x/a.rs")).toBe("x/{x → }/a.rs");
    expect(short("a.rs", "b.rs")).toBe("a.rs → b.rs");
    expect(shortPathLabel({ path: "a.rs" })).toBe("a.rs");
  });

  it("is shortened to what tells the paths apart, by the room there is", () => {
    const brief = (old_path: string, path: string) => briefPathLabel({ path, old_path });
    expect(brief("src/services/receiving.ts", "src/features/receive.ts")).toBe("receiving.ts → receive.ts");
    expect(brief("src/util/csv.ts", "src/shared/csv.ts")).toBe("util/csv.ts → shared/csv.ts");
    expect(brief("csv.ts", "src/shared/csv.ts")).toBe("csv.ts → shared/csv.ts");
    expect(brief("a/x/i.ts", "b/x/i.ts")).toBe("a/x/i.ts → b/x/i.ts");
    const file = { path: "src/shared/deep/csv.ts", old_path: "src/util/deep/csv.ts" };
    expect([50, 40, 32, 5].map((columns) => pathLabelIn(columns, file))).toEqual([
      "src/util/deep/csv.ts → src/shared/deep/csv.ts",
      "src/{util → shared}/deep/csv.ts",
      "src/{util → shared}/deep/csv.ts",
      "util/deep/csv.ts → shared/deep/csv.ts",
    ]);
  });

  it("only moved when no line changed", () => {
    expect(onlyMoved(changed("b", "a", { additions: 0, deletions: 0 }))).toBe(true);
    expect(onlyMoved(changed("b", "a"))).toBe(false);
    // A mode, and a binary file.
    expect(onlyMoved(changed("b", undefined, { additions: 0, deletions: 0 }))).toBe(false);
    expect(onlyMoved(changed("b", "a", { additions: null, deletions: null }))).toBe(false);
  });
});

describe("the file something was said about", () => {
  it("is found by either path, and by the path it had before in both changes", () => {
    const at = (path: string, old_path?: string) => fileNow(files, { path, old_path })?.path;
    expect(at("lib/a.rs")).toBe("lib/a.rs");
    expect(at("src/a.rs")).toBe("lib/a.rs");
    expect(at("other/a.rs", "src/a.rs")).toBe("lib/a.rs");
    // It is not moved any more.
    expect(at("moved/b.rs", "b.rs")).toBe("b.rs");
    expect(at("gone.rs", "gone/too.rs")).toBeUndefined();
    expect(pathNow(files, "gone.rs")).toBe("gone.rs");
  });

  it("is the one of that name when another has it now", () => {
    const taken = [changed("b.rs", "a.rs"), changed("a.rs", undefined, { kind: "untracked" })];
    expect(pathNow(taken, "a.rs")).toBe("a.rs");
  });

  it("gives a place both paths, and the same object when it has them", () => {
    expect(placeNow(files, place("src/a.rs"))).toEqual(place("lib/a.rs", "src/a.rs"));
    for (const kept of [place("lib/a.rs", "src/a.rs"), place("b.rs"), place("gone.rs"), null]) expect(placeNow(files, kept)).toBe(kept);
  });

  it("moves findings and questions along, leaving alone what stays", () => {
    const finding = (id: string, path: string) => ({ id, place: place(path) }) as Finding;
    const review = { id: "r", prereview: { report: { findings: [finding("1", "src/a.rs"), finding("2", "b.rs")] } } } as unknown as Thread;
    const now = reviewNow(files, review).prereview!.report!.findings!;
    expect(now.map(({ place }) => place?.path)).toEqual(["lib/a.rs", "b.rs"]);
    expect(now[1]).toBe(review.prereview!.report!.findings![1]);
    expect(reviewNow([], review)).toBe(review);
    const bare = { id: "r" } as Thread;
    expect(reviewNow(files, bare)).toBe(bare);

    const question = (path: string) => ({ id: path, question: { place: place(path) } }) as unknown as Thread;
    const asked = [question("src/a.rs"), question("b.rs")];
    expect(questionsNow(files, asked).map(({ question }) => question?.place?.path)).toEqual(["lib/a.rs", "b.rs"]);
    expect(questionsNow([], asked)).toBe(asked);
  });
});
