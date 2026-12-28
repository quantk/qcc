import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { AWAY_AFTER_MS, Attention, type Watching } from "./attention";

describe("Attention", () => {
  let watching: Watching;
  let told: (string | null)[];
  let attention: Attention;

  beforeEach(() => {
    vi.useFakeTimers();
    watching = { shown: "thr_1", focused: true };
    told = [];
    attention = new Attention(() => watching, (thread) => told.push(thread));
    attention.check();
  });

  afterEach(() => {
    attention.stop();
    vi.useRealTimers();
  });

  it("tells the thread on screen once, and when it changes", () => {
    attention.check();
    attention.input();
    expect(told).toEqual(["thr_1"]);
    watching = { ...watching, shown: "thr_2" };
    attention.check();
    watching = { ...watching, shown: null };
    attention.check();
    expect(told).toEqual(["thr_1", "thr_2", null]);
  });

  it("tells when the window is left and come back to", () => {
    watching = { ...watching, focused: false };
    attention.check();
    attention.input();
    expect(told).toEqual(["thr_1", null]);
    watching = { ...watching, focused: true };
    attention.input();
    expect(told).toEqual(["thr_1", null, "thr_1"]);
  });

  it("takes a window nobody touches for one nobody looks at", () => {
    vi.advanceTimersByTime(AWAY_AFTER_MS - 1);
    attention.input();
    vi.advanceTimersByTime(AWAY_AFTER_MS - 1);
    expect(told).toEqual(["thr_1"]);
    vi.advanceTimersByTime(1);
    expect(told).toEqual(["thr_1", null]);
    vi.advanceTimersByTime(AWAY_AFTER_MS);
    attention.input();
    expect(told).toEqual(["thr_1", null, "thr_1"]);
  });

  it("tells again on a new connection", () => {
    attention.reconnected();
    expect(told).toEqual(["thr_1", "thr_1"]);
    watching = { shown: null, focused: true };
    attention.check();
    attention.reconnected();
    expect(told).toEqual(["thr_1", "thr_1", null]);
  });
});
