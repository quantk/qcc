import { describe, expect, it } from "vitest";

import { parseFileRef, placeLabel, readPlace, resolveFileRef, toThreadPath, toolFileRef } from "./filePaths";

describe("paths in text", () => {
  it("reads a path and the place in it", () => {
    expect(parseFileRef("src/lib.rs")).toEqual({ path: "src/lib.rs" });
    expect(parseFileRef("src/lib.rs:42")).toEqual({ path: "src/lib.rs", line: 42 });
    expect(parseFileRef("src/lib.rs:42:7")).toEqual({ path: "src/lib.rs", line: 42, column: 7 });
    expect(parseFileRef("src/lib.rs:42-50")).toEqual({ path: "src/lib.rs", line: 42, column: 50 });
    expect(parseFileRef("src/lib.rs#L42")).toEqual({ path: "src/lib.rs", line: 42 });
    expect(parseFileRef("src/lib.rs#L42-L50")).toEqual({ path: "src/lib.rs", line: 42 });
    expect(parseFileRef("src/lib.rs#L4C2")).toEqual({ path: "src/lib.rs", line: 4, column: 2 });
    expect(parseFileRef("  ./Cargo.toml ")).toEqual({ path: "./Cargo.toml" });
    expect(parseFileRef("/home/u/work/a.ts:3")).toEqual({ path: "/home/u/work/a.ts", line: 3 });
    expect(parseFileRef("file:///home/u/my%20file.md")).toBeNull();
    expect(parseFileRef("file:///home/u/notes.md")).toEqual({ path: "/home/u/notes.md" });
  });

  it("takes files without an extension only by their well-known names, and dotfiles", () => {
    expect(parseFileRef("Makefile")).toEqual({ path: "Makefile" });
    expect(parseFileRef("docker/Dockerfile:3")).toEqual({ path: "docker/Dockerfile", line: 3 });
    expect(parseFileRef(".gitignore")).toEqual({ path: ".gitignore" });
    expect(parseFileRef("src/main")).toBeNull();
  });

  it("leaves out what is not a path to a file", () => {
    for (const text of [
      "",
      "https://example.com/a.html",
      "mailto:a@b.c",
      "cargo test",
      "foo()",
      "Vec<String>",
      "std::fs::read",
      "a.b.c()",
      "1.2.3",
      "src/",
      "--flag",
      "~/notes.md",
      "@types/node",
      "x = a.b",
      "$HOME/a.txt",
      "a".repeat(500) + ".rs",
    ]) {
      expect(parseFileRef(text), text).toBeNull();
    }
  });
});

describe("paths of a thread", () => {
  const roots = { cwd: "/data/wt/app/src", source: "/home/u/app/src" };

  it("keeps relative paths inside the directory, tidied", () => {
    expect(toThreadPath("a/./b/../c.rs", roots)).toBe("a/c.rs");
    expect(toThreadPath("./a.rs", roots)).toBe("a.rs");
    expect(toThreadPath("../a.rs", roots)).toBeNull();
    expect(toThreadPath("a/../../b.rs", roots)).toBeNull();
    expect(toThreadPath(".", roots)).toBeNull();
  });

  it("makes absolute paths inside the directory relative, and the source's ones too", () => {
    expect(toThreadPath("/data/wt/app/src/lib.rs", roots)).toBe("lib.rs");
    expect(toThreadPath("/home/u/app/src/ui/a.tsx", roots)).toBe("ui/a.tsx");
    expect(toThreadPath("/w/a.rs", { cwd: "/w/" })).toBe("a.rs");
  });

  it("keeps an absolute path outside the directory absolute, tidied", () => {
    expect(toThreadPath("/etc/passwd", roots)).toBe("/etc/passwd");
    expect(toThreadPath("/data/wt/app/src/../README.md", roots)).toBe("/data/wt/app/README.md");
    expect(toThreadPath("/data/wt/app/srcfoo//./a.rs", roots)).toBe("/data/wt/app/srcfoo/a.rs");
    expect(toThreadPath("/home/u/app/src/a.rs", { cwd: "/w/" })).toBe("/home/u/app/src/a.rs");
  });

  it("names no file by the directory itself, the source's, or the root", () => {
    expect(toThreadPath("/data/wt/app/src", roots)).toBeNull();
    expect(toThreadPath("/data/wt/app/src/", roots)).toBeNull();
    expect(toThreadPath("/home/u/app/src", roots)).toBeNull();
    expect(toThreadPath("/", roots)).toBeNull();
    expect(toThreadPath("/a/../..", roots)).toBeNull();
  });

  it("counts relative paths from a folder inside the directory when given one", () => {
    const docs = { ...roots, base: "docs/guide" };
    expect(toThreadPath("intro.md", docs)).toBe("docs/guide/intro.md");
    expect(toThreadPath("../api.md", docs)).toBe("docs/api.md");
    expect(toThreadPath("../../../x.md", docs)).toBeNull();
    expect(toThreadPath("/data/wt/app/src/a.rs", docs)).toBe("a.rs");
  });

  it("counts relative paths from a folder outside the directory too", () => {
    const notes = { ...roots, base: "/home/u/notes" };
    expect(toThreadPath("a.md", notes)).toBe("/home/u/notes/a.md");
    expect(toThreadPath("../b.md", notes)).toBe("/home/u/b.md");
    expect(toThreadPath("../app/src/c.rs", notes)).toBe("c.rs");
    expect(toThreadPath("../../../../x.md", notes)).toBeNull();
    expect(toThreadPath("a.md", { ...roots, base: "/" })).toBe("/a.md");
  });

  it("resolves a reference against the directory", () => {
    expect(resolveFileRef("/home/u/app/src/lib.rs:9", roots)).toEqual({ path: "lib.rs", line: 9 });
    expect(resolveFileRef("/tmp/a.rs:3", roots)).toEqual({ path: "/tmp/a.rs", line: 3 });
    expect(resolveFileRef("../a.rs", roots)).toBeNull();
    expect(resolveFileRef("not a path", roots)).toBeNull();
  });

  it("finds the file a tool call works on", () => {
    expect(toolFileRef({ file_path: "/w/a.rs", offset: 120, limit: 40 })).toEqual({ path: "/w/a.rs", line: 120, lines: 40 });
    expect(toolFileRef({ path: "src/a.rs", limit: 40 })).toEqual({ path: "src/a.rs" });
    expect(toolFileRef({ filePath: "b.ts" })).toEqual({ path: "b.ts" });
    expect(toolFileRef({ notebook_path: "n.ipynb" })).toEqual({ path: "n.ipynb" });
    expect(toolFileRef({ path: "src/", pattern: "x" })).toBeNull();
    expect(toolFileRef({ command: "ls" })).toBeNull();
    expect(toolFileRef("a.rs")).toBeNull();
    expect(toolFileRef(null)).toBeNull();
    expect(toolFileRef({ file_path: "My Documents/a.txt" })).toEqual({ path: "My Documents/a.txt" });
  });
});

describe("the lines a read covers", () => {
  it("starts at the first line read and counts the lines asked for", () => {
    expect(readPlace(undefined, undefined)).toEqual({});
    expect(readPlace(null, null)).toEqual({});
    expect(readPlace(120, 40)).toEqual({ line: 120, lines: 40 });
    expect(readPlace(120, null)).toEqual({ line: 120 });
    expect(readPlace(null, 30)).toEqual({ line: 1, lines: 30 });
    expect(readPlace(5, 1)).toEqual({ line: 5 });
  });

  it("is labelled the way places in paths are written", () => {
    expect(placeLabel({})).toBe("");
    expect(placeLabel({ line: 120 })).toBe(":120");
    expect(placeLabel({ line: 120, lines: 40 })).toBe(":120-159");
  });
});
