import { describe, expect, it } from "vitest";

import type { FileContent } from "../api/protocol.gen";
import { PictureCache } from "./pictureCache";

function setup(budget = 1000) {
  const files = new Map<string, { size: number; content: FileContent }>();
  const reads: string[] = [];
  const released: string[] = [];
  let made = 0;
  const cache = new PictureCache(
    async (_, path) => {
      reads.push(path);
      const file = files.get(path);
      if (!file) throw new Error("does not exist");
      return file;
    },
    {
      make: () => {
        const url = `blob:${++made}`;
        return { url, release: () => released.push(url) };
      },
    },
    budget,
  );
  const put = (path: string, data: string, size = 100) =>
    files.set(path, { size, content: { kind: "image", mime: "image/png", data } });
  return { cache, files, reads, released, put };
}

const settle = () => new Promise((resolve) => setTimeout(resolve));
const url = (cache: PictureCache, path: string) => {
  const picture = cache.peek("t", path);
  return picture?.state === "shown" ? picture.url : picture?.reason;
};

describe("PictureCache", () => {
  it("reads a file once for all who show it", async () => {
    const { cache, reads, put } = setup();
    put("a.png", "1");
    cache.want("t", "a.png", 1, () => {});
    cache.want("t", "a.png", 1, () => {});
    await settle();
    cache.want("t", "a.png", 1, () => {});
    await settle();
    expect(reads).toEqual(["a.png"]);
    expect(url(cache, "a.png")).toBe("blob:1");
  });

  it("reads again for a later mention and after the agent stops, keeping the URL of the same bytes", async () => {
    const { cache, reads, released, put } = setup();
    put("a.png", "1");
    cache.settle("t", 5);
    cache.want("t", "a.png", 1, () => {});
    await settle();
    cache.want("t", "a.png", 2, () => {});
    await settle();
    expect([reads.length, url(cache, "a.png")]).toEqual([2, "blob:1"]);
    put("a.png", "2");
    cache.settle("t", 5);
    await settle();
    expect(reads.length).toBe(2);
    cache.settle("t", 6);
    await settle();
    expect([reads.length, url(cache, "a.png"), released]).toEqual([3, "blob:2", ["blob:1"]]);
  });

  it("says why there is no picture and releases the old one", async () => {
    const { cache, files, released, put } = setup();
    put("a.png", "1");
    cache.want("t", "a.png", 1, () => {});
    await settle();
    files.delete("a.png");
    cache.refresh("t");
    await settle();
    expect(url(cache, "a.png")).toBe("the file cannot be read; it may be gone");
    expect(released).toEqual(["blob:1"]);
    files.set("b.png", { size: 3, content: { kind: "text", text: "no" } });
    cache.want("t", "b.png", 1, () => {});
    await settle();
    expect(url(cache, "b.png")).toBe("the file is not a picture");
  });

  it("releases only what nobody shows, oldest first, over the budget", async () => {
    const { cache, released, put } = setup(250);
    for (const name of ["a", "b", "c"]) put(name, name);
    const done = cache.want("t", "a", 1, () => {});
    cache.want("t", "b", 1, () => {});
    await settle();
    cache.want("t", "c", 1, () => {});
    await settle();
    expect(released).toEqual([]);
    done();
    expect(released).toEqual(["blob:1"]);
    expect(cache.peek("t", "a")).toBeNull();
    expect(url(cache, "b")).toBe("blob:2");
  });
});
