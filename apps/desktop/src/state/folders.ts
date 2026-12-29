// What the project dialog knows about a folder without a file browser of its own. A folder
// is looked at through a thread that works in it or above it (`thread.stat`, by relative
// paths); a folder no thread reaches stays unknown.

import type { Thread, ThreadId } from "../api/protocol.gen";
import { baseName } from "../util/format";
import { isOfReview } from "./startedReviews";

const HOME = /^(\/home\/[^/]+|\/Users\/[^/]+|\/root)(?=\/|$)/;

/** The home directory most of `paths` are in, as far as their form tells. */
export function guessHome(paths: Iterable<string>): string | null {
  const counts = new Map<string, number>();
  for (const path of paths) {
    const home = HOME.exec(path)?.[1];
    if (home) counts.set(home, (counts.get(home) ?? 0) + 1);
  }
  let best: string | null = null;
  for (const [home, count] of counts) if (!best || count > (counts.get(best) ?? 0)) best = home;
  return best;
}

export function tildePath(path: string, home: string | null): string {
  if (!home) return path;
  if (path === home) return "~";
  return path.startsWith(`${home}/`) ? `~${path.slice(home.length)}` : path;
}

/** `~/x` typed by the user, as the daemon needs it: absolute. */
export function expandTilde(path: string, home: string | null): string {
  if (!home) return path;
  if (path === "~") return home;
  return path.startsWith("~/") ? `${home}${path.slice(1)}` : path;
}

/** The directory a thread was started in: for one in a copy of its own, the one it was copied from. */
function folderOf(thread: Thread): string {
  return thread.environment?.source_dir ?? thread.cwd;
}

/**
 * The directories of threads, most recently used first, that are not taken yet and contain
 * `typed` (as a `~` path too). Those of reviews are not among them: qcc made or picked them.
 */
export function recentFolders(
  threads: Readonly<Record<string, Thread>>,
  taken: readonly string[],
  typed: string,
  home: string | null,
  limit = 5,
): string[] {
  const latest = new Map<string, number>();
  for (const thread of Object.values(threads)) {
    // A hidden one works where qcc or a plugin put it.
    if (thread.hidden || isOfReview(thread, threads)) continue;
    const folder = folderOf(thread).replace(/\/+$/, "");
    if (!folder) continue;
    latest.set(folder, Math.max(latest.get(folder) ?? 0, thread.updated_at));
  }
  const query = typed.trim().toLowerCase();
  return [...latest]
    .filter(([folder]) => !taken.includes(folder))
    .filter(
      ([folder]) =>
        !query || folder.toLowerCase().includes(query) || tildePath(folder, home).toLowerCase().includes(query),
    )
    .sort((a, b) => b[1] - a[1])
    .slice(0, limit)
    .map(([folder]) => folder);
}

/** A project's name until the user gives one: its first folder's. */
export function defaultProjectName(folders: readonly string[]): string {
  return folders[0] ? baseName(folders[0]) : "";
}

export type FolderProbe = {
  thread: ThreadId;
  /** The folder relative to the thread's directory, `.` for the directory itself. */
  folder: string;
  /** Where a `.git` would make the folder part of a repository, the folder's own first. */
  gits: string[];
};

/**
 * How to ask about `folder`: through the thread that works in it or above it from the highest
 * directory, which sees the most of the folders above it where a repository may start.
 */
export function folderProbe(folder: string, threads: Iterable<Thread>): FolderProbe | null {
  const target = folder.replace(/\/+$/, "");
  let best: Thread | null = null;
  for (const thread of threads) {
    if (thread.environment) continue;
    const root = thread.cwd.replace(/\/+$/, "");
    const covers = target === root || target.startsWith(`${root}/`);
    if (covers && (!best || root.length < best.cwd.replace(/\/+$/, "").length)) best = thread;
  }
  if (!best) return null;
  const root = best.cwd.replace(/\/+$/, "");
  const relative = target === root ? "" : target.slice(root.length + 1);
  const parts = relative ? relative.split("/") : [];
  const gits: string[] = [];
  for (let depth = parts.length; depth >= 0; depth--) gits.push([...parts.slice(0, depth), ".git"].join("/"));
  return { thread: best.id, folder: relative || ".", gits };
}

export type FolderFacts = { exists: boolean; git: boolean };

/**
 * What the thread found: whether the folder is there and in a repository. A repository whose
 * root is above the thread's directory cannot be seen, so `git: false` means "none seen".
 */
export function folderFacts(probe: FolderProbe, found: readonly { path: string; dir?: boolean }[]): FolderFacts {
  const paths = new Set(found.map((match) => match.path));
  const exists = found.some((match) => match.path === probe.folder && match.dir !== false);
  return { exists, git: exists && probe.gits.some((git) => paths.has(git)) };
}
