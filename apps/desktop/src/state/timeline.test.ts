import { describe, expect, it } from "vitest";

import type { EventPayload, Item, ThreadEvent } from "../api/protocol.gen";
import {
  type Timeline,
  applyEvents,
  conversationStart,
  earlierConversations,
  emptyTimeline,
  forkedEntries,
  queuedMessages,
} from "./timeline";

function events(...payloads: EventPayload[]): ThreadEvent[] {
  return payloads.map((payload, index) => ({ thread_id: "t", seq: index + 1, ts: 1000 + index, ...payload }));
}

const fold = (...payloads: EventPayload[]): Timeline => applyEvents(emptyTimeline, events(...payloads));

const message = (text: string, status: Item["status"] = "pending"): Item => ({
  id: "i1",
  status,
  type: "agentMessage",
  text,
});

describe("timeline", () => {
  it("keeps who wrote a message qcc sent on its own, queued or delivered", () => {
    const origin = { kind: "children_finished" as const, threads: ["c1", "c2"] };
    const timeline = fold(
      { type: "input/queued", queue_id: "q", text: "[qcc] finished", origin },
      { type: "input/submitted", text: "[qcc] finished", queue_id: "q", origin },
      { type: "input/submitted", text: "from the user" },
    );
    const users = timeline.entries.filter((entry) => entry.kind === "user");
    expect(users.map((entry) => entry.kind === "user" && entry.origin)).toEqual([origin, undefined]);
  });

  it("gives a fork the latest conversation of the thread it came from, queue left out", () => {
    const origin = fold(
      { type: "input/submitted", text: "before" },
      { type: "thread/reset" },
      { type: "input/submitted", text: "kept" },
      { type: "input/queued", queue_id: "q", text: "waiting" },
    );
    expect(forkedEntries(origin).map((entry) => entry.kind === "user" && entry.text)).toEqual(["kept"]);
  });

  it("keeps a command the agent left running open past its turn, but not in a fork", () => {
    const command: Item = { id: "c1", status: "pending", type: "command", command: "npm run dev" };
    const task = { id: "t1", background: true };
    const running = fold(
      { type: "turn/started", turn_id: "u" } as EventPayload,
      { type: "item/started", item: command } as EventPayload,
      { type: "item/task", item_id: "c1", task },
      { type: "turn/completed", turn_id: "u", status: "completed" } as EventPayload,
    );
    expect(running.entries).toMatchObject([{ kind: "item", item: { status: "pending", task } }]);
    expect(forkedEntries(running)).toMatchObject([{ kind: "item", item: { status: "completed" } }]);
  });

  it("marks where a new conversation starts and says when the context was compacted", () => {
    const timeline = fold(
      { type: "input/submitted", text: "one" },
      { type: "session/compacted", compaction: { tokens_before: 1200, tokens_after: 300 } },
      { type: "thread/reset" },
      { type: "input/submitted", text: "two" },
    );
    expect(timeline.entries.map((entry) => entry.kind)).toEqual(["user", "notice", "conversation", "user"]);
    expect(timeline.entries[1]).toMatchObject({ text: "Context compacted: 1,200 → 300 tokens" });
    expect(conversationStart(timeline.entries)).toBe(3);
    expect(earlierConversations(timeline.entries)).toBe(1);
    expect(conversationStart(fold({ type: "input/submitted", text: "one" }).entries)).toBe(0);
  });

  it("keeps what qcc told the agent with a message", () => {
    const timeline = fold(
      { type: "input/submitted", text: "hi", notes: ["The user is looking at thread t2."] },
      { type: "input/submitted", text: "again" },
    );
    expect(timeline.entries.map((entry) => (entry.kind === "user" ? entry.notes : null))).toEqual([
      ["The user is looking at thread t2."],
      [],
    ]);
  });

  it("streams text into an item and settles it with the final shape", () => {
    const timeline = fold(
      { type: "input/submitted", text: "hi" },
      { type: "turn/started", turn_id: "u1" },
      { type: "item/started", turn_id: "u1", item: message("") },
      { type: "item/text/delta", item_id: "i1", text: "Hel" },
      { type: "item/text/delta", item_id: "i1", text: "lo" },
    );
    expect(timeline.turnOpen).toBe(true);
    expect(timeline.entries.map((entry) => entry.kind)).toEqual(["user", "item"]);
    expect(timeline.entries[1]).toMatchObject({ item: { text: "Hello", status: "pending" } });

    const settled = applyEvents(timeline, [
      { thread_id: "t", seq: 6, ts: 2000, type: "item/completed", turn_id: "u1", item: message("Hello!", "completed") },
      { thread_id: "t", seq: 7, ts: 2001, type: "turn/completed", turn_id: "u1", status: "completed" },
    ]);
    expect(settled.turnOpen).toBe(false);
    expect(settled.entries).toHaveLength(2);
    expect(settled.entries[1]).toMatchObject({ item: { text: "Hello!", status: "completed" } });
  });

  it("ignores events it has already seen", () => {
    const all = events({ type: "input/submitted", text: "one" }, { type: "input/submitted", text: "two" });
    const once = applyEvents(emptyTimeline, all);
    const twice = applyEvents(once, all);
    expect(twice).toBe(once);
    expect(twice.entries).toHaveLength(2);
  });

  it("moves a queued message to where it was delivered", () => {
    const timeline = fold(
      { type: "input/submitted", text: "first" },
      { type: "input/queued", queue_id: "q1", text: "second" },
      { type: "input/queued", queue_id: "q2", text: "third" },
      { type: "item/started", turn_id: "u1", item: message("answer", "completed") },
      { type: "input/submitted", text: "second", queue_id: "q1" },
      { type: "input/dropped", queue_id: "q2" },
    );
    expect(timeline.entries.map((entry) => (entry.kind === "user" ? entry.text : entry.kind))).toEqual([
      "first",
      "item",
      "second",
    ]);
    expect(timeline.entries.every((entry) => entry.kind !== "user" || !entry.queued)).toBe(true);
  });

  it("tracks interactions until they are resolved", () => {
    const request = { type: "approval" as const, title: "Run ls", options: [] };
    const asked = fold({ type: "interaction/requested", interaction_id: "x1", request });
    expect(asked.entries).toMatchObject([{ kind: "interaction" }]);
    expect(asked.entries[0]).not.toHaveProperty("resolution");
    const answered = applyEvents(asked, [
      {
        thread_id: "t",
        seq: 2,
        ts: 1,
        type: "interaction/resolved",
        interaction_id: "x1",
        resolution: { type: "selected", option_id: "allow" },
      },
    ]);
    expect(answered.entries[0]).toMatchObject({ resolution: { type: "selected", option_id: "allow" } });
  });

  it("reports failures and interruptions as notices", () => {
    const timeline = fold(
      { type: "turn/started", turn_id: "u1" },
      { type: "turn/completed", turn_id: "u1", status: "failed", error: "boom" },
      { type: "turn/started", turn_id: "u2" },
      { type: "turn/completed", turn_id: "u2", status: "interrupted" },
      { type: "environment/failed", message: "not a git repository" },
    );
    expect(timeline.entries).toMatchObject([
      { kind: "notice", level: "error", text: "boom" },
      { kind: "notice", level: "info", text: "Interrupted" },
      { kind: "notice", level: "error", text: "Environment failed: not a git repository" },
    ]);
  });
});

describe("queued messages", () => {
  it("are listed until delivered or dropped", () => {
    const event = (seq: number, payload: object) => ({ thread_id: "t", seq, ts: seq, ...payload }) as ThreadEvent;
    let timeline = applyEvents(emptyTimeline, [
      event(1, { type: "input/queued", queue_id: "a", text: "first" }),
      event(2, { type: "input/queued", queue_id: "b", text: "second" }),
      event(3, { type: "input/queued", queue_id: "c", text: "third" }),
    ]);
    expect(queuedMessages(timeline).map((m) => m.queueId)).toEqual(["a", "b", "c"]);
    timeline = applyEvents(timeline, [
      event(4, { type: "input/submitted", text: "first", queue_id: "a" }),
      event(5, { type: "input/dropped", queue_id: "c" }),
    ]);
    expect(queuedMessages(timeline)).toEqual([{ queueId: "b", text: "second", attachments: [] }]);
    expect(queuedMessages(undefined)).toEqual([]);
  });

  it("keep their attachments, and so do delivered messages", () => {
    const shot = { name: "shot.png", mime: "image/png", path: "/data/attachments/t/1/shot.png", size: 3 };
    const timeline = fold(
      { type: "input/queued", queue_id: "a", text: "look", attachments: [shot] },
      { type: "input/submitted", text: "", attachments: [shot] },
    );
    expect(queuedMessages(timeline)[0]?.attachments).toEqual([shot]);
    const delivered = timeline.entries.find((entry) => entry.kind === "user" && !entry.queued);
    expect(delivered?.kind === "user" && delivered.attachments).toEqual([shot]);
  });
});

describe("whether the agent is heard of", () => {
  const events = (...list: object[]) => list.map((event, index) => ({ seq: index + 1, ts: (index + 1) * 1000, ...event }) as ThreadEvent);
  const state = (...list: object[]) => {
    const { awaited, heardAt } = applyEvents(emptyTimeline, events(...list));
    return { awaited, heardAt };
  };
  const input = { type: "input/submitted", text: "go" };

  it("waits for a turn from the message until the turn begins, or cannot", () => {
    expect(state(input, { type: "environment/preparing" })).toEqual({ awaited: 1000, heardAt: 1000 });
    expect(state(input, { type: "turn/started" }).awaited).toBeUndefined();
    expect(state(input, { type: "provider/error", message: "no" }).awaited).toBeUndefined();
    expect(state(input, { type: "session/ended" }).awaited).toBeUndefined();
    // Steered into a turn, it starts none.
    expect(state({ type: "turn/started" }, { ...input, steered: true }).awaited).toBeUndefined();
  });

  it("hears the agent in what it does, not in what the user sets", () => {
    expect(state({ type: "turn/started" }, { type: "input/queued", queue_id: "q", text: "" }, { type: "thread/permission-mode" }).heardAt).toBe(1000);
    expect(state({ type: "turn/started" }, { type: "item/text/delta", item_id: "a", text: "" }).heardAt).toBe(2000);
  });
});
