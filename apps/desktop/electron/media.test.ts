import { describe, expect, it } from "vitest";

import { MediaFiles, PART_BYTES, type ReadPart } from "./media.cjs";

function files(contents: Record<string, Buffer>) {
  const reads: [number, number][] = [];
  const read: ReadPart = async (thread, path, offset, length) => {
    const bytes = contents[`${thread}/${path}`];
    if (!bytes) throw { message: "does not exist" };
    if (length > 0) reads.push([offset, length]);
    const mime = path.endsWith(".mp4") ? "video/mp4" : "model/stl";
    const data = bytes.subarray(offset, offset + length).toString("base64");
    return { size: bytes.length, modified: 7, mime, data };
  };
  return { media: new MediaFiles(read), reads };
}

const film = Buffer.from(Array.from({ length: 3 * PART_BYTES + 10 }, (_, at) => at % 251));
const get = (url: string, range?: string, method = "GET") =>
  new Request(url, { method, headers: range ? { range } : {} });
const bytes = async (response: Response) => Buffer.from(await response.arrayBuffer());

describe("media of a thread", () => {
  it("is named by an address that keeps to its file", async () => {
    const { media } = files({ "t/a.mp4": film, "t/a.stl": film });
    const link = await media.link("t", "a.mp4");
    expect(link).toEqual({ url: expect.stringMatching(/^qcc-media:\/\/file\/[0-9a-f-]{36}$/), size: film.length, modified: 7 });
    expect((await media.link("t", "a.mp4")).url).toBe(link.url);
    await expect(media.link("t", "gone.mp4")).rejects.toBeDefined();
    await expect(media.link("t", "a.stl")).rejects.toContain("not a video");
    expect((await media.serve(get("qcc-media://file/a.mp4"))).status).toBe(404);
    expect((await media.serve(get(link.url.replace("//file/", "//other/")))).status).toBe(404);
    expect((await media.serve(get(link.url, undefined, "POST"))).status).toBe(405);
  });

  it("is served in the ranges asked for", async () => {
    const { media, reads } = files({ "t/a.mp4": film });
    const { url } = await media.link("t", "a.mp4");

    const whole = await media.serve(get(url));
    expect(whole.status).toBe(200);
    expect(whole.headers.get("content-type")).toBe("video/mp4");
    expect((await bytes(whole)).equals(film)).toBe(true);
    expect(Math.max(...reads.map(([, length]) => length))).toBe(PART_BYTES);

    const tail = await media.serve(get(url, `bytes=${film.length - 4}-`));
    expect(tail.status).toBe(206);
    expect(tail.headers.get("content-range")).toBe(`bytes ${film.length - 4}-${film.length - 1}/${film.length}`);
    expect(await bytes(tail)).toEqual(film.subarray(-4));

    const none = await media.serve(get(url, `bytes=${film.length}-`));
    expect(none.status).toBe(416);
    expect((await media.serve(get(url, "bytes=0-", "HEAD"))).body).toBeNull();
  });

  it("is read no further than it is taken", async () => {
    const { media, reads } = files({ "t/a.mp4": film });
    const { url } = await media.link("t", "a.mp4");
    const reader = (await media.serve(get(url, "bytes=0-"))).body!.getReader();
    await reader.read();
    await reader.cancel();
    await new Promise((done) => setTimeout(done, 20));
    expect(reads).toEqual([[0, PART_BYTES]]);
  });
});
