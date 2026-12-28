import { describe, expect, it } from "vitest";

import { mediaKind } from "./media";

describe("mediaKind", () => {
  it("tells videos, sounds and models by their names", () => {
    for (const path of ["a.mp4", "/x/b.WEBM", "c.mov", "d.m4v", "e.ogv"]) expect(mediaKind(path)).toBe("video");
    for (const path of ["a.mp3", "b.wav", "c.ogg", "d.opus", "e.m4a", "f.FLAC"]) expect(mediaKind(path)).toBe("audio");
    for (const path of ["a.stl", "b.GLB"]) expect(mediaKind(path)).toBe("model");
    for (const path of ["a.png", "b.blend", "c.step", "d.FCStd", "e.gltf", "mp4", "a.mp4.txt"]) {
      expect(mediaKind(path)).toBeNull();
    }
  });
});
