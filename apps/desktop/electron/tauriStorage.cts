// Earlier versions of the app ran in the system's webview (Tauri), which kept the page's local
// storage in a database of its own. The settings live in the daemon, but pinned threads, what
// was read, open tabs and folded groups were only there: they are read once, for a window that
// has nothing yet.

import { copyFileSync, existsSync, mkdtempSync, readdirSync, rmSync, statSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";

const APP_ID = "dev.qcc.desktop";
const PREFIX = "qcc.";
/** WebKit's layouts, old and new; the origin is in the name of the old one. */
const DATABASE = /^(tauri_localhost_0\.localstorage|localstorage\.sqlite3)$/;
const MAX_DEPTH = 8;

function storageRoot(env: NodeJS.ProcessEnv, platform: NodeJS.Platform, home: string): string {
  if (platform === "darwin") return join(home, "Library/WebKit", APP_ID);
  return join(env.XDG_DATA_HOME || join(home, ".local/share"), APP_ID);
}

function databases(dir: string, depth = 0): string[] {
  if (depth > MAX_DEPTH) return [];
  try {
    return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) return databases(path, depth + 1);
      return DATABASE.test(entry.name) ? [path] : [];
    });
  } catch {
    return [];
  }
}

function read(path: string): Record<string, string> {
  // A copy: opening a database with a write-ahead log writes beside it.
  const dir = mkdtempSync(join(tmpdir(), "qcc-storage-"));
  try {
    const copy = join(dir, "storage");
    for (const suffix of ["", "-wal"]) if (existsSync(path + suffix)) copyFileSync(path + suffix, copy + suffix);
    const database = new DatabaseSync(copy);
    try {
      const rows = database.prepare("SELECT key, value FROM ItemTable").all() as { key: string; value: Uint8Array | string }[];
      return Object.fromEntries(
        rows
          .filter(({ key }) => key.startsWith(PREFIX))
          .map(({ key, value }) => [key, typeof value === "string" ? value : Buffer.from(value).toString("utf16le")]),
      );
    } finally {
      database.close();
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** What the last used of them held; empty when there was no such window or it cannot be read. */
export function tauriStorage(env = process.env, platform = process.platform, home = homedir()): Record<string, string> {
  const newestFirst = databases(storageRoot(env, platform, home))
    .map((path) => ({ path, at: statSync(path).mtimeMs }))
    .sort((a, b) => b.at - a.at);
  for (const { path } of newestFirst) {
    try {
      const found = read(path);
      if (Object.keys(found).length > 0) return found;
    } catch (error) {
      console.error(`cannot read what the earlier app kept in ${path}:`, error);
    }
  }
  return {};
}
