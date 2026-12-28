// The videos and sounds of threads as the window plays them: `qcc-media://file/<id>`, read
// from the daemon in parts as the player asks for bytes, so that a large file is held
// whole neither here nor by the daemon.
//
// An address is given only to the app's own page, and names one file. Whoever else is in
// the window (a plugin's view, a preview) cannot guess one.

import { randomUUID } from "node:crypto";

import type { MediaLink } from "./bridge.cjs";
import { parseRange } from "./fileServers.cjs";
import { MEDIA_SCHEME } from "./policy.cjs";

/** What `thread.read_file_range` of the daemon gives. */
export type Part = { size: number; modified: number; mime: string; data: string };
export type ReadPart = (thread: string, path: string, offset: number, length: number) => Promise<Part>;

/** How much is asked of the daemon at once. */
export const PART_BYTES = 1024 * 1024;

const PLAYED = /^(video|audio)\//;

type File = { thread: string; path: string };

export class MediaFiles {
  private readonly files = new Map<string, File>();
  private readonly ids = new Map<string, string>();

  constructor(private readonly read: ReadPart) {}

  /** Rejects when the file cannot be read or is not one that is played. */
  async link(thread: string, path: string): Promise<MediaLink> {
    const { size, modified, mime } = await this.read(thread, path, 0, 0);
    if (!PLAYED.test(mime)) throw `${path} is not a video or a sound`;
    const file = JSON.stringify([thread, path]);
    let id = this.ids.get(file);
    if (!id) {
      id = randomUUID();
      this.ids.set(file, id);
      this.files.set(id, { thread, path });
    }
    return { url: `${MEDIA_SCHEME}://file/${id}`, size, modified };
  }

  async serve(request: Request): Promise<Response> {
    const refuse = (status: number, headers: Record<string, string> = {}) => new Response(null, { status, headers });
    if (request.method !== "GET" && request.method !== "HEAD") return refuse(405, { allow: "GET, HEAD" });
    const url = new URL(request.url);
    const file = url.host === "file" ? this.files.get(url.pathname.slice(1)) : undefined;
    if (!file) return refuse(404);
    let about: Part;
    try {
      about = await this.read(file.thread, file.path, 0, 0);
    } catch {
      return refuse(404);
    }
    const { size, mime } = about;
    if (!PLAYED.test(mime)) return refuse(404);
    const range = parseRange(request.headers.get("range") ?? undefined, size);
    if (range === "none") return refuse(416, { "content-range": `bytes */${size}` });
    const { start, end } = range ?? { start: 0, end: size - 1 };
    const headers: Record<string, string> = {
      "content-type": mime,
      "content-length": String(end - start + 1),
      "accept-ranges": "bytes",
      "cache-control": "no-store",
      "x-content-type-options": "nosniff",
      "content-security-policy": "sandbox",
    };
    if (range) headers["content-range"] = `bytes ${start}-${end}/${size}`;
    const body = request.method === "HEAD" || end < start ? null : this.stream(file, start, end);
    return new Response(body, { status: range ? 206 : 200, headers });
  }

  /** Bytes `start` to `end`, a part of the file read only when the player takes it. */
  private stream({ thread, path }: File, start: number, end: number): ReadableStream<Uint8Array> {
    let position = start;
    let left = false;
    return new ReadableStream<Uint8Array>(
      {
        pull: async (controller) => {
          const part = await this.read(thread, path, position, Math.min(PART_BYTES, end - position + 1));
          // A player that seeks drops the request while its part is on the way.
          if (left) return;
          const bytes = Buffer.from(part.data, "base64");
          if (bytes.length === 0) throw new Error(`${path} got shorter while it was read`);
          position += bytes.length;
          controller.enqueue(bytes);
          if (position > end) controller.close();
        },
        cancel: () => {
          left = true;
        },
      },
      { highWaterMark: 0 },
    );
  }
}
