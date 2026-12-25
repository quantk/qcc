import { describe, expect, it } from "vitest";

import { Recent } from "./recent";

describe("what was used last", () => {
  it("lets go of what was used longest ago once it is over the limit", () => {
    const recent = new Recent<number>(10);
    recent.set("a", 1, 4);
    recent.set("b", 2, 4);
    expect(recent.get("a")).toBe(1);
    recent.set("c", 3, 4);
    expect(recent.has("b")).toBe(false);
    expect(recent.get("a")).toBe(1);
    expect(recent.get("c")).toBe(3);
  });

  it("counts a value set again once, and never keeps one over the limit", () => {
    const recent = new Recent<number>(10);
    for (let i = 0; i < 5; i++) recent.set("a", i, 6);
    recent.set("b", 1, 4);
    expect(recent.get("a")).toBe(4);
    recent.set("c", 1, 11);
    expect(recent.has("c")).toBe(false);
    expect(recent.has("a")).toBe(true);
  });
});
