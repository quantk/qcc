// Pictures read through the daemon, kept as URLs an <img> takes. A file is read once for
// all who show it, read again when it may have changed, and its object URL is released
// when nobody shows it and the cache is over its budget.

import type { FileContent } from "../api/protocol.gen";
import { formatSize } from "../util/format";

export type Picture =
  | { state: "shown"; url: string; size: number }
  /** `reason` finishes "Picture not shown: …". */
  | { state: "absent"; reason: string };

export type ReadPicture = (threadId: string, path: string) => Promise<{ size: number; content: FileContent }>;

type Entry = {
  picture: Picture | null;
  /** The newest moment the file was asked for at; see `want`. */
  stamp: number;
  stale: boolean;
  reading: boolean;
  /** The base64 the URL was made of, to keep the URL when a re-read finds the same. */
  data: string | null;
  listeners: Set<() => void>;
};

export type Urls = {
  /** A URL of the picture's bytes and, for an object URL, how to release it. */
  make: (mime: string, data: string) => { url: string; release?: () => void };
};

export const PICTURE_BUDGET = 64 * 1024 * 1024;

export class PictureCache {
  /** In the order last used, oldest first. */
  private entries = new Map<string, Entry>();
  private releases = new Map<string, () => void>();
  private settled = new Map<string, number>();

  constructor(
    private readonly read: ReadPicture,
    private readonly urls: Urls,
    private readonly budget = PICTURE_BUDGET,
  ) {}

  peek(threadId: string, path: string): Picture | null {
    return this.entries.get(key(threadId, path))?.picture ?? null;
  }

  /**
   * Shows a picture: `listener` hears when what `peek` gives changes; call the result when
   * done. `stamp` is the daemon's time of what names the file: a later one than any before
   * means the file may have been written anew.
   */
  want(threadId: string, path: string, stamp: number, listener: () => void): () => void {
    const id = key(threadId, path);
    const entry = this.entries.get(id) ?? {
      picture: null,
      stamp,
      stale: true,
      reading: false,
      data: null,
      listeners: new Set<() => void>(),
    };
    this.entries.delete(id);
    this.entries.set(id, entry);
    if (stamp > entry.stamp) {
      entry.stamp = stamp;
      entry.stale = true;
    }
    entry.listeners.add(listener);
    if (entry.stale) void this.load(threadId, path, entry);
    return () => {
      entry.listeners.delete(listener);
      this.trim();
    };
  }

  /** The agent stopped at `seq`: what it wrote meanwhile may differ from what is kept. */
  settle(threadId: string, seq: number): void {
    const before = this.settled.get(threadId);
    this.settled.set(threadId, seq);
    if (before !== undefined && before !== seq) this.refresh(threadId);
  }

  refresh(threadId: string): void {
    for (const [id, entry] of this.entries) {
      if (!id.startsWith(`${threadId}\0`)) continue;
      entry.stale = true;
      if (entry.listeners.size > 0) void this.load(threadId, id.slice(threadId.length + 1), entry);
    }
  }

  private async load(threadId: string, path: string, entry: Entry) {
    if (entry.reading) return;
    entry.reading = true;
    // Asked again while reading: the answer may be from before the change.
    while (entry.stale) {
      entry.stale = false;
      let result: Awaited<ReturnType<ReadPicture>> | null = null;
      try {
        result = await this.read(threadId, path);
      } catch {
        result = null;
      }
      this.keep(key(threadId, path), entry, result);
    }
    entry.reading = false;
    this.trim();
  }

  private keep(id: string, entry: Entry, result: Awaited<ReturnType<ReadPicture>> | null) {
    const content = result?.content;
    if (result && content?.kind === "image") {
      if (entry.data === content.data) return;
      const made = this.urls.make(content.mime, content.data);
      this.drop(id);
      if (made.release) this.releases.set(id, made.release);
      entry.data = content.data;
      entry.picture = { state: "shown", url: made.url, size: result.size };
    } else {
      this.drop(id);
      entry.data = null;
      entry.picture = { state: "absent", reason: absence(result) };
    }
    for (const listener of entry.listeners) listener();
  }

  private drop(id: string) {
    this.releases.get(id)?.();
    this.releases.delete(id);
  }

  private trim() {
    let total = 0;
    for (const entry of this.entries.values()) {
      if (entry.picture?.state === "shown") total += entry.picture.size;
    }
    for (const [id, entry] of this.entries) {
      if (total <= this.budget) return;
      if (entry.listeners.size > 0 || entry.reading || entry.picture?.state !== "shown") continue;
      total -= entry.picture.size;
      this.drop(id);
      this.entries.delete(id);
    }
  }
}

function key(threadId: string, path: string): string {
  return `${threadId}\0${path}`;
}

function absence(result: { size: number; content: FileContent } | null): string {
  if (!result) return "the file cannot be read; it may be gone";
  if (result.content.kind === "too_large") {
    return `${formatSize(result.size)} is more than the ${formatSize(result.content.limit)} shown`;
  }
  return "the file is not a picture";
}
