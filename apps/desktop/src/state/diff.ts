// Parses `git diff` output and the bare hunks agents report.

import type { Gap } from "./diffGaps";

export type DiffLine = {
  kind: "add" | "del" | "context" | "hunk" | "note";
  text: string;
  oldNo?: number;
  newNo?: number;
};

export type DiffFile = {
  path: string;
  /** Where the file was, if the change moved it. */
  oldPath?: string;
  status: "added" | "deleted" | "modified";
  binary: boolean;
  additions: number;
  deletions: number;
  lines: DiffLine[];
  /**
   * Unchanged lines left out of the diff, by the index of the line they are hidden at (a hunk
   * header, or one past the last line); set on a diff prepared to be expanded (`expandFile`).
   */
  gaps?: ReadonlyMap<number, Gap>;
};

export const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/;

const ESCAPES: Record<string, number> = { a: 7, b: 8, t: 9, n: 10, v: 11, f: 12, r: 13 };

/** Git writes a name with anything but plain ASCII in it as a C string of its bytes. */
function unquoted(name: string): string {
  if (name.length < 2 || !name.startsWith('"') || !name.endsWith('"')) return name;
  const bytes: number[] = [];
  for (const [, octal, escaped, plain] of name.slice(1, -1).matchAll(/\\([0-7]{1,3})|\\(.)|([^\\]+)/gsu)) {
    if (octal) bytes.push(parseInt(octal, 8));
    else if (escaped && escaped in ESCAPES) bytes.push(ESCAPES[escaped]!);
    else bytes.push(...new TextEncoder().encode(escaped ?? plain));
  }
  return new TextDecoder().decode(new Uint8Array(bytes));
}

function stripPrefix(path: string): string {
  return unquoted(path).replace(/^[ab]\//, "");
}

/** The new path in `a/<path> b/<path>`; for a file that moved the lines below say it for certain. */
function headerPath(rest: string): string {
  const half = (rest.length - 1) / 2;
  if (Number.isInteger(half) && stripPrefix(rest.slice(0, half)) === stripPrefix(rest.slice(half + 1))) return rest.slice(half + 1);
  return /"(?:[^"\\]|\\.)*"$/.exec(rest)?.[0] ?? rest.slice(rest.lastIndexOf(" b/") + 1);
}

export function parseDiff(text: string, fallbackPath = ""): DiffFile[] {
  const files: DiffFile[] = [];
  let file = null as DiffFile | null;
  let oldNo = 0;
  let newNo = 0;
  // Lines the current hunk still owes, by its header. A hunk that is paid up has
  // ended, so a following `--- a/file` is a header and not a deleted line.
  let oldLeft = 0;
  let newLeft = 0;
  let inHunk = false;
  const open = (path: string): DiffFile => {
    file = { path, status: "modified", binary: false, additions: 0, deletions: 0, lines: [] };
    files.push(file);
    inHunk = false;
    return file;
  };
  const current = (): DiffFile => file ?? open(fallbackPath);

  const lines = text.split("\n");
  if (lines.at(-1) === "") lines.pop();
  for (const line of lines) {
    if (inHunk && oldLeft <= 0 && newLeft <= 0 && !line.startsWith("\\")) inHunk = false;
    if (line.startsWith("diff --git ")) {
      open(stripPrefix(headerPath(line.slice("diff --git ".length))));
      continue;
    }
    if (!inHunk) {
      if (line.startsWith("--- ")) {
        const target = file && file.lines.length === 0 ? file : open(fallbackPath);
        const path = line.slice(4).split("\t")[0]!;
        if (path === "/dev/null") target.status = "added";
        else if (!target.path) target.path = stripPrefix(path);
        continue;
      }
      if (line.startsWith("+++ ")) {
        const target = current();
        const path = line.slice(4).split("\t")[0]!;
        if (path === "/dev/null") target.status = "deleted";
        else target.path = stripPrefix(path);
        continue;
      }
      if (line.startsWith("new file mode")) {
        current().status = "added";
        continue;
      }
      if (line.startsWith("deleted file mode")) {
        current().status = "deleted";
        continue;
      }
      if (line.startsWith("rename from ")) {
        current().oldPath = unquoted(line.slice("rename from ".length));
        continue;
      }
      if (line.startsWith("rename to ")) {
        current().path = unquoted(line.slice("rename to ".length));
        continue;
      }
      if (line.startsWith("Binary files ") || line.startsWith("GIT binary patch")) {
        const target = current();
        target.binary = true;
        target.lines.push({ kind: "note", text: "Binary file" });
        continue;
      }
    }
    const hunk = HUNK.exec(line);
    if (hunk) {
      oldNo = Number(hunk[1]);
      newNo = Number(hunk[3]);
      oldLeft = Number(hunk[2] ?? 1);
      newLeft = Number(hunk[4] ?? 1);
      current().lines.push({ kind: "hunk", text: line });
      inHunk = true;
      continue;
    }
    if (!inHunk) continue; // index lines, modes, similarity headers
    const target = current();
    const body = line.slice(1);
    switch (line[0]) {
      case "+":
        newLeft--;
        target.additions++;
        target.lines.push({ kind: "add", text: body, newNo: newNo++ });
        break;
      case "-":
        oldLeft--;
        target.deletions++;
        target.lines.push({ kind: "del", text: body, oldNo: oldNo++ });
        break;
      case "\\":
        target.lines.push({ kind: "note", text: body.trim() });
        break;
      default:
        oldLeft--;
        newLeft--;
        target.lines.push({ kind: "context", text: body, oldNo: oldNo++, newNo: newNo++ });
    }
  }
  return files;
}

/**
 * One side of a hunk, highlighted as one piece: sides apart, so a deleted line does not leave the
 * grammar in the wrong state, and each hunk afresh, since what lies between hunks is unknown.
 */
export type HighlightRun = { indices: number[]; text: string };

export function highlightRuns(file: DiffFile): HighlightRun[] {
  const runs: HighlightRun[] = [];
  let before: number[] = [];
  let after: number[] = [];
  const flush = () => {
    for (const indices of [before, after]) {
      if (indices.length > 0) runs.push({ indices, text: indices.map((index) => file.lines[index]!.text).join("\n") });
    }
    before = [];
    after = [];
  };
  file.lines.forEach((line, index) => {
    switch (line.kind) {
      case "hunk":
        flush();
        break;
      case "del":
        before.push(index);
        break;
      case "add":
        after.push(index);
        break;
      case "context":
        before.push(index);
        after.push(index);
        break;
      case "note":
        break;
    }
  });
  flush();
  return runs;
}
