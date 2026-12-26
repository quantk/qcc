import { mkdirSync, mkdtempSync, rmSync, utimesSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { DatabaseSync } from "node:sqlite";

import { afterEach, beforeEach, expect, it } from "vitest";

import { tauriStorage } from "./tauriStorage.cjs";

let home: string;
beforeEach(() => {
  home = mkdtempSync(join(tmpdir(), "qcc-home-"));
});
afterEach(() => rmSync(home, { recursive: true, force: true }));

/** As WebKit writes it: UTF-16 in blobs. */
function webkit(path: string, items: Record<string, string>, at: number): void {
  mkdirSync(dirname(path), { recursive: true });
  const database = new DatabaseSync(path);
  database.exec("CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB NOT NULL ON CONFLICT FAIL)");
  const insert = database.prepare("INSERT INTO ItemTable VALUES (?, ?)");
  for (const [key, value] of Object.entries(items)) insert.run(key, Buffer.from(value, "utf16le"));
  database.close();
  utimesSync(path, at, at);
}

it("reads what the earlier app's window kept", () => {
  const dir = join(home, ".local/share/dev.qcc.desktop/localstorage");
  webkit(join(dir, "tauri_localhost_0.localstorage"), { "qcc.seen": '{"thr":"прочитано"}', other: "x" }, 1000);
  webkit(join(dir, "http_localhost_1420.localstorage"), { "qcc.seen": "development" }, 2000);
  expect(tauriStorage({}, "linux", home)).toEqual({ "qcc.seen": '{"thr":"прочитано"}' });
});

it("finds it among the origins of macOS", () => {
  const data = join(home, "Library/WebKit/dev.qcc.desktop/WebsiteData/Default");
  webkit(join(data, "a/a/LocalStorage/localstorage.sqlite3"), { "qcc.pinned-threads": "[1]" }, 1000);
  webkit(join(data, "a/b/LocalStorage/localstorage.sqlite3"), { plugin: "its own" }, 2000);
  expect(tauriStorage({}, "darwin", home)).toEqual({ "qcc.pinned-threads": "[1]" });
});

it("is empty when there was no such app", () => {
  expect(tauriStorage({}, "linux", home)).toEqual({});
});
