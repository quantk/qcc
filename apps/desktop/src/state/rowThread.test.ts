import { describe, expect, it } from "vitest";

import type { Thread } from "../api/protocol.gen";
import { rowThread } from "./rowThread";

const thread = (changes: Partial<Thread> = {}): Thread => ({
  id: "thr_1",
  provider: "echo",
  cwd: "/w",
  status: "active",
  created_at: 1,
  updated_at: 1,
  last_seq: 1,
  waits: [],
  ...changes,
});

describe("the thread its rows see", () => {
  it("stays the same while an answer is written", () => {
    const before = thread();
    const activity = { kind: "agentMessage", detail: "more", status: "pending" } as const;
    expect(rowThread(before, thread({ last_seq: 9, updated_at: 5, activity }))).toBe(before);
  });

  it("is new once anything a row draws changed", () => {
    const before = thread();
    for (const change of [{ status: "idle" }, { model: "m" }, { stopping: [{ id: "t", name: "sleep" }] }] as Partial<Thread>[]) {
      const next = thread(change);
      expect(rowThread(before, next)).toBe(next);
      expect(rowThread(next, before)).toBe(before);
    }
  });

  it("is another thread when another is shown", () => {
    const next = thread({ id: "thr_2" });
    expect(rowThread(thread(), next)).toBe(next);
    expect(rowThread(null, next)).toBe(next);
  });
});
