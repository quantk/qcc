import { describe, expect, it } from "vitest";

import { cardAction, severityPressed } from "./cardKeys";

const pressed = (key: string, how: Partial<KeyboardEvent>) => ({ key, code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, repeat: false, ...how });
const press = (key: string, how: Partial<KeyboardEvent> = {}) => cardAction(pressed(key, how));
const rate = (key: string, how: Partial<KeyboardEvent> = {}) => severityPressed(pressed(key, how));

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

  it("are a digit for each severity, where a layout has another sign on it too", () => {
    expect(["1", "2", "3", "0"].map((key) => rate(key))).toEqual(["high", "medium", "low", null]);
    expect(rate("&", { code: "Digit1" })).toBe("high");
    expect([rate("4"), rate("a"), rate("1", { altKey: true }), rate("1", { repeat: true })]).toEqual([undefined, undefined, undefined, undefined]);
  });
});
