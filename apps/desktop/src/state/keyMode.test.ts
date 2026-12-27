import { beforeEach, describe, expect, it } from "vitest";

import { keyMode, nextZone } from "./keyMode";

beforeEach(() => keyMode.turn(false));

describe("fieldsMayFocus", () => {
  it("is always so while the mode is off", () => {
    keyMode.go("normal");
    expect(keyMode.fieldsMayFocus()).toBe(true);
  });

  it("goes by what the user last did", () => {
    keyMode.turn(true);
    expect(keyMode.fieldsMayFocus()).toBe(true);
    keyMode.go("normal");
    expect(keyMode.fieldsMayFocus()).toBe(false);
    keyMode.mousePressed();
    expect(keyMode.fieldsMayFocus()).toBe(true);
    keyMode.keyPressed();
    expect(keyMode.fieldsMayFocus()).toBe(false);
    keyMode.follow("insert");
    keyMode.keyPressed();
    expect(keyMode.fieldsMayFocus()).toBe(true);
  });
});

it("forgets half a command with a change of mode or zone, and tells only of changes", () => {
  keyMode.turn(true);
  keyMode.go("normal");
  let told = 0;
  const stop = keyMode.subscribe(() => told++);
  keyMode.pending("3g");
  keyMode.zone("main");
  expect([keyMode.get().pending, told]).toEqual(["3g", 1]);
  keyMode.zone("list");
  expect(keyMode.get().pending).toBe("");
  keyMode.pending("5");
  keyMode.follow("insert");
  expect(keyMode.get()).toEqual({ on: true, mode: "insert", zone: "list", pending: "" });
  stop();
});

it("goes between the zones there are", () => {
  expect(nextZone("main", -1, ["list", "main", "panel"])).toBe("list");
  expect(nextZone("list", 1, ["list", "panel"])).toBe("panel");
  expect(nextZone("list", -1, ["list", "main"])).toBe("list");
  expect(nextZone("main", 1, ["list", "main"])).toBe("main");
  expect(nextZone("panel", 1, ["list", "main"])).toBe("main");
});
