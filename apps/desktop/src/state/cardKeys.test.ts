import { describe, expect, it } from "vitest";

import { cardAction } from "./cardKeys";

const press = (key: string, how: Partial<KeyboardEvent> = {}) =>
  cardAction({ key, code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, repeat: false, ...how });

describe("the keys of a card", () => {
  it("are one to ask, one to comment, one to skip, one to resolve and one to check, in any layout", () => {
    expect(press("a")).toBe("ask");
    expect(press("s")).toBe("skip");
    expect(press("c")).toBe("comment");
    expect(press("с", { code: "KeyC" })).toBe("comment");
    expect(press("ы", { code: "KeyS" })).toBe("skip");
    expect(press("ф", { code: "KeyA" })).toBe("ask");
    expect(press("r")).toBe("resolve");
    expect(press("к", { code: "KeyR" })).toBe("resolve");
    expect(press("v")).toBe("check");
    expect(press("м", { code: "KeyV" })).toBe("check");
    for (const key of ["e", "d", "p", "n", "Enter", " "]) expect(press(key)).toBeNull();
  });

  it("leave the shortcuts alone, and do not skip one card after another while held", () => {
    for (const how of ["ctrlKey", "metaKey", "altKey", "shiftKey", "repeat"]) {
      expect(press("s", { [how]: true })).toBeNull();
      expect(press("c", { [how]: true })).toBeNull();
    }
  });
});
