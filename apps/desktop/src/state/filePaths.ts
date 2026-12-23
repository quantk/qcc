// Paths in what agents write become links to the file viewer. A file of the thread's
// working directory is named relative to it; any other one only by its absolute path,
// which the daemon reads as it is.

/** `lines`: how many lines from `line` the reference covers (a read of part of a file). */
export type FileRef = { path: string; line?: number; column?: number; lines?: number };

export type FileRoots = {
  cwd: string;
  /** The directory a worktree was made from: its paths are the worktree's too. */
  source?: string | null;
  /** Folder relative paths count from, a thread path (a markdown file's own, for its links). */
  base?: string;
};

const MAX_LENGTH = 400;

const BARE_NAMES = new Set([
  "Makefile",
  "Dockerfile",
  "Containerfile",
  "Justfile",
  "justfile",
  "LICENSE",
  "README",
  "CHANGELOG",
  "Gemfile",
  "Rakefile",
  "Procfile",
  "Vagrantfile",
  "Jenkinsfile",
  "CODEOWNERS",
  "AGENTS",
]);

const NOT_IN_PATHS = /[\s()[\]{}<>|;,"'`$*?!=&^\\]/;

const COLON_PLACE = /^(.+?):(\d+)(?:[:-](\d+))?$/;
const HASH_PLACE = /^(.+?)#L(\d+)(?:C(\d+))?(?:-L?\d+(?:C\d+)?)?$/;

export function parseFileRef(text: string): FileRef | null {
  let value = text.trim();
  if (value.length === 0 || value.length > MAX_LENGTH) return null;
  if (value.startsWith("file://")) {
    value = value.slice("file://".length);
    try {
      value = decodeURI(value);
    } catch {
      return null;
    }
  } else if (/^[a-z][a-z0-9+.-]*:\/\//i.test(value) || value.startsWith("mailto:")) {
    return null;
  }
  let line: number | undefined;
  let column: number | undefined;
  const hash = HASH_PLACE.exec(value);
  const colon = hash ? null : COLON_PLACE.exec(value);
  const place = hash ?? colon;
  if (place) {
    value = place[1] as string;
    line = Number(place[2]);
    column = place[3] !== undefined ? Number(place[3]) : undefined;
  }
  if (!looksLikeFile(value)) return null;
  const ref: FileRef = { path: value };
  if (line !== undefined && line > 0) ref.line = line;
  if (column !== undefined && column > 0 && ref.line !== undefined) ref.column = column;
  return ref;
}

function looksLikeFile(path: string): boolean {
  if (NOT_IN_PATHS.test(path) || path.endsWith("/") || path.includes("://") || path.includes(":")) return false;
  if (path.startsWith("~") || path.startsWith("-") || path.startsWith("@")) return false;
  const name = path.slice(path.lastIndexOf("/") + 1);
  if (name === "" || name === "." || name === "..") return false;
  // An extension starts with a letter: `lib.rs`, not `1.2.3`.
  return /^\.[A-Za-z0-9]/.test(name) || /\.[A-Za-z][A-Za-z0-9_-]{0,15}$/.test(name) || BARE_NAMES.has(name);
}

/** Null when the path climbs above where it starts. */
function normalize(path: string): string | null {
  const parts: string[] = [];
  for (const part of path.split("/")) {
    if (part === "" || part === ".") continue;
    if (part === "..") {
      if (parts.length === 0) return null;
      parts.pop();
    } else {
      parts.push(part);
    }
  }
  return parts.join("/");
}

function under(path: string, dir: string): string | null {
  const root = dir.replace(/\/+$/, "");
  if (root === "" || !path.startsWith(`${root}/`)) return null;
  return path.slice(root.length + 1);
}

/** A file path as the viewer and the daemon have it: absolute only outside the thread's directory. */
export function isOutsideThread(path: string): boolean {
  return path.startsWith("/");
}

/**
 * Relative inside the thread's directory, absolute outside it. An absolute path inside
 * the directory the thread's worktree was made from stands for the same file of the
 * worktree. Null for those two directories themselves, and for a relative path that
 * climbs out: only an absolute one says which file outside it means.
 */
export function toThreadPath(path: string, roots: FileRoots): string | null {
  const based = roots.base && !path.startsWith("/") ? `${roots.base.replace(/\/+$/, "")}/${path}` : path;
  if (!based.startsWith("/")) return normalize(based) || null;
  const absolute = normalize(based);
  if (!absolute) return null;
  const full = `/${absolute}`;
  const dirs = [roots.cwd, roots.source].filter((dir): dir is string => Boolean(dir));
  for (const dir of dirs) {
    const relative = under(full, dir);
    if (relative !== null) return relative;
  }
  return dirs.some((dir) => dir.replace(/\/+$/, "") === full) ? null : full;
}

export function resolveFileRef(text: string, roots: FileRoots): FileRef | null {
  const ref = parseFileRef(text);
  if (!ref) return null;
  const path = toThreadPath(ref.path, roots);
  return path === null ? null : { ...ref, path };
}

const PATH_KEYS = ["file_path", "filePath", "notebook_path", "path", "file", "filename"];

export function toolFileRef(input: unknown): FileRef | null {
  if (!input || typeof input !== "object" || Array.isArray(input)) return null;
  const fields = input as Record<string, unknown>;
  const key = PATH_KEYS.find((name) => typeof fields[name] === "string" && fields[name] !== "");
  if (!key) return null;
  const path = (fields[key] as string).trim();
  if (NOT_IN_PATHS.test(path.replace(/ /g, "")) || path.endsWith("/")) return null;
  const ref: FileRef = { path };
  const line = [fields.line, fields.offset, fields.start_line, fields.startLine].find(
    (value): value is number => typeof value === "number" && Number.isInteger(value) && value > 0,
  );
  if (line !== undefined) ref.line = line;
  // A limit counts lines only from an offset: on its own it may count anything (matches, results).
  const lines = fields.limit;
  if (line !== undefined && typeof lines === "number" && Number.isInteger(lines) && lines > 1) ref.lines = lines;
  return ref;
}

/** The place a read of part of a file covers: from `startLine` (1 if only limited), `lineCount` lines. */
export function readPlace(startLine?: number | null, lineCount?: number | null): Pick<FileRef, "line" | "lines"> {
  const count = lineCount && lineCount > 0 ? lineCount : undefined;
  if (!startLine && !count) return {};
  const line = startLine && startLine > 0 ? startLine : 1;
  return count && count > 1 ? { line, lines: count } : { line };
}

/** `:120-159`, `:120`, or nothing for a whole file. */
export function placeLabel(place: Pick<FileRef, "line" | "lines">): string {
  if (place.line === undefined) return "";
  return place.lines && place.lines > 1 ? `:${place.line}-${place.line + place.lines - 1}` : `:${place.line}`;
}
