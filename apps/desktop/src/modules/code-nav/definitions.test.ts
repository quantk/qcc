import { describe, expect, it } from "vitest";

import type { SearchMatch } from "../../api/protocol.gen";
import type { Tag } from "@/lib/tagsProtocol";
import { type Lookup, MAX_FILES, candidateFiles, definitionsNamed, findDefinitions, sameFamilyFirst } from "./definitions";

const tag = (name: string, line: number, kind = "function", start = 3): Tag => ({
  name,
  kind,
  line,
  start,
  end: start + name.length,
  first: line,
  last: line,
  depth: 0,
});

const match = (path: string, line = 1): SearchMatch => ({ path, line, column: 1, length: 1, line_text: "" });

const parsesAll = (language: string | null) => ["rust", "typescript", "tsx", "kotlin", "java", "python"].includes(language ?? "");

describe("definitionsNamed", () => {
  it("keeps the definitions of the name, not the blocks that only hold others", () => {
    const tags = [tag("Shape", 1, "struct"), tag("Shape", 5, "impl"), tag("area", 6, "method"), tag("Shape", 9, "trait")];
    expect(definitionsNamed(tags, "Shape").map((one) => one.line)).toEqual([1, 9]);
  });
});

describe("candidateFiles", () => {
  it("puts the language looked from first, then its family, nearer paths before farther", () => {
    const matches = [
      match("docs/notes.md"),
      match("web/src/app.tsx"),
      match("crates/b/src/lib.rs"),
      match("crates/b/src/lib.rs", 4),
      match("crates/a/src/deep/x.rs"),
      match("web/src/util.ts"),
    ];
    const from = { path: "crates/a/src/main.rs", language: "rust" };
    expect(candidateFiles(matches, from, parsesAll, null)).toEqual([
      "crates/a/src/deep/x.rs",
      "crates/b/src/lib.rs",
      "web/src/app.tsx",
      "web/src/util.ts",
    ]);
    expect(candidateFiles(matches, { path: "web/src/view.tsx", language: "tsx" }, parsesAll, "web/src/app.tsx")).toEqual([
      "web/src/util.ts",
      // Equally far: in the order the search gave them.
      "crates/b/src/lib.rs",
      "crates/a/src/deep/x.rs",
    ]);
  });

  it("looks in at most so many files", () => {
    const matches = Array.from({ length: 100 }, (_, at) => match(`src/f${at}.rs`));
    expect(candidateFiles(matches, { path: "src/main.rs", language: "rust" }, parsesAll, null)).toHaveLength(MAX_FILES);
  });
});

describe("sameFamilyFirst", () => {
  it("drops other languages' definitions only when the family has some", () => {
    const definition = (path: string) => ({ path, name: "x", kind: "function", line: 1, start: 0, end: 1, text: "" });
    const found = [definition("a.kt"), definition("b.py"), definition("c.java")];
    expect(sameFamilyFirst(found, "kotlin").map((one) => one.path)).toEqual(["a.kt", "c.java"]);
    expect(sameFamilyFirst(found, "rust").map((one) => one.path)).toEqual(["a.kt", "b.py", "c.java"]);
  });
});

function world(files: Record<string, { text: string; tags: Tag[] }>, seen: string[] = []): Lookup {
  return {
    parses: parsesAll,
    tags: async (_, path) => files[path]?.tags ?? null,
    search: async (name) => ({
      matches: Object.entries(files)
        .filter(([, file]) => file.text.includes(name))
        .map(([path]) => match(path)),
    }),
    read: async (path) => {
      seen.push(path);
      return files[path]?.text ?? null;
    },
  };
}

describe("findDefinitions", () => {
  const files = {
    "src/main.rs": { text: "use lib::run;\nfn main() { run(); helper(); }\nfn helper() {}", tags: [tag("main", 2), tag("helper", 3)] },
    "src/lib.rs": { text: "pub fn run() {}\nstruct Run;", tags: [tag("run", 1, "function", 7), tag("Run", 2, "struct")] },
    "src/other.rs": { text: "fn run() {}", tags: [tag("run", 1)] },
    "web/run.ts": { text: "export function run() {}", tags: [tag("run", 1)] },
  };
  const main = files["src/main.rs"];
  const lines = main.text.split("\n");

  it("takes a definition in the file looked from first, without reading others", async () => {
    const seen: string[] = [];
    const found = await findDefinitions(
      "helper",
      { path: "src/main.rs", language: "rust", lines, line: 2, start: 20 },
      world(files, seen),
    );
    expect(found.definitions).toEqual([
      { path: "src/main.rs", name: "helper", kind: "function", line: 3, start: 3, end: 9, text: "fn helper() {}" },
    ]);
    expect(seen).toEqual([]);
  });

  it("looks in no other file from one outside the thread's directory", async () => {
    const seen: string[] = [];
    const from = { path: "/tmp/notes.rs", language: "rust", lines, line: 2, start: 12 };
    const found = await findDefinitions("run", from, world(files, seen));
    expect(found).toEqual({ definitions: [], incomplete: false });
    expect(seen).toEqual([]);
  });

  it("looks in the files the search finds, the same family's only", async () => {
    const found = await findDefinitions("run", { path: "src/main.rs", language: "rust", lines, line: 2, start: 12 }, world(files));
    expect(found.definitions.map((one) => `${one.path}:${one.line}`)).toEqual(["src/lib.rs:1", "src/other.rs:1"]);
    expect(found.incomplete).toBe(false);
  });

  it("goes elsewhere from the definition clicked on itself", async () => {
    const found = await findDefinitions(
      "helper",
      { path: "src/main.rs", language: "rust", lines, line: 3, start: 3 },
      world({ ...files, "src/b.rs": { text: "fn helper() {}", tags: [tag("helper", 1)] } }),
    );
    expect(found.definitions.map((one) => one.path)).toEqual(["src/b.rs"]);
  });

  it("from a diff, reads the file itself as it is now", async () => {
    const found = await findDefinitions("helper", { path: "src/main.rs", language: "rust", lines: null, line: 7, start: 3 }, world(files));
    expect(found.definitions.map((one) => `${one.path}:${one.line}`)).toEqual(["src/main.rs:3"]);
  });

  it("stops when no longer wanted", async () => {
    const seen: string[] = [];
    const found = await findDefinitions(
      "run",
      { path: "src/main.rs", language: "rust", lines, line: 2, start: 12 },
      world(files, seen),
      () => true,
    );
    expect(found.definitions).toEqual([]);
    expect(seen).toEqual([]);
  });
});
