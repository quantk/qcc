import { describe, expect, it } from "vitest";

import { MAX_DATA_URL, countImages, imageSource, isImagePath, stripPictures } from "./images";

describe("imageSource", () => {
  const local = (path: string) => ({ kind: "local", path });

  it("reads paths, encoded or not", () => {
    expect(imageSource("shot.png")).toEqual(local("shot.png"));
    expect(imageSource("./a/b.png")).toEqual(local("./a/b.png"));
    expect(imageSource("/tmp/my%20shot.png")).toEqual(local("/tmp/my shot.png"));
    expect(imageSource("/tmp/my shot.png")).toEqual(local("/tmp/my shot.png"));
    expect(imageSource("%D1%81%D0%BD%D0%B8%D0%BC%D0%BE%D0%BA.png")).toEqual(local("снимок.png"));
    expect(imageSource("100%.png")).toEqual(local("100%.png"));
    expect(imageSource("a.png?raw=true")).toEqual(local("a.png"));
    expect(imageSource("a%23b.png")).toEqual(local("a#b.png"));
  });

  it("reads file URLs of this machine only", () => {
    expect(imageSource("file:///tmp/a%20b.png")).toEqual(local("/tmp/a b.png"));
    expect(imageSource("file://localhost/tmp/a.png")).toEqual(local("/tmp/a.png"));
    expect(imageSource("file:/tmp/a.png")).toEqual(local("/tmp/a.png"));
    expect(imageSource("file://evil.example/a.png")).toEqual({ kind: "external", href: null });
  });

  it("never takes a picture from the network", () => {
    for (const src of ["http://x.example/a.png", "HTTPS://x.example/a.png"]) {
      expect(imageSource(src)).toEqual({ kind: "external", href: src });
    }
    expect(imageSource("//x.example/a.png")).toEqual({ kind: "external", href: "https://x.example/a.png" });
    expect(imageSource("\\\\x.example\\a.png")).toEqual({ kind: "external", href: "https://x.example/a.png" });
    for (const src of ["ftp://x/a.png", "blob:http://x/1", "javascript:alert(1)", "qcc-plugin://p/a.png", ""]) {
      expect(imageSource(src)).toEqual({ kind: "external", href: null });
    }
  });

  it("takes small data pictures", () => {
    const small = "data:image/png;base64,AAAA";
    expect(imageSource(small)).toEqual({ kind: "data", url: small });
    expect(imageSource("data:text/html,<script>")).toEqual({ kind: "external", href: null });
    expect(imageSource(`data:image/png;base64,${"A".repeat(MAX_DATA_URL)}`)).toEqual({ kind: "external", href: null });
  });
});

describe("pictures in files and replies", () => {
  it("knows them by name", () => {
    expect(isImagePath("/a/B.JPEG")).toBe(true);
    expect(isImagePath("a.svg")).toBe(true);
    expect(isImagePath("a.png.txt")).toBe(false);
  });

  it("counts them in markdown", () => {
    expect(countImages("![a](x.png) and ![](<y z.png>) [b](c.png)")).toBe(2);
  });
});

describe("stripPictures", () => {
  it("keeps one tile per file, the last read last", () => {
    const reads = [
      { path: "/w/a.png", stamp: 1 },
      { path: "b.png", stamp: 2 },
      { path: "/w/src.rs", stamp: 3 },
      { path: "a.png", stamp: 4 },
    ];
    expect(stripPictures(reads, { cwd: "/w" })).toEqual([
      { path: "b.png", stamp: 2 },
      { path: "a.png", stamp: 4 },
    ]);
  });
});
