import { describe, expect, it } from "vitest";

import type { AgentWait, Item, StoppedTask, Thread, ThreadEvent } from "../api/protocol.gen";
import { ranTask, stepStop, stoppedTitle, untoldStops, waitStop } from "./stops";
import { applyEvents, emptyTimeline } from "./timeline";
import { groupSteps } from "./traceGroups";

const thread = (more: Partial<Thread> = {}): Thread => ({ id: "thr_1", status: "idle", ...more }) as Thread;
const command = (more: object = {}): Item =>
  ({ type: "command", id: "c1", command: "make", status: "pending", task: { id: "t1", can_stop: true }, ...more }) as Item;
const subagent = (more: object = {}): Item =>
  ({ type: "tool", id: "a1", name: "Agent", status: "completed", subagent: { description: "Review", wait: "t2" }, ...more }) as Item;
const wait = (id: string, more: Partial<AgentWait> = {}): AgentWait => ({ id, kind: "command", label: id, ...more });
const task = (id: string, more: Partial<StoppedTask> = {}): StoppedTask => ({ id, kind: "command", label: id, background: true, ...more }) as StoppedTask;

describe("stopping a task", () => {
  it("is offered on a step while its task runs and its agent can stop it", () => {
    expect(stepStop(command(), thread())).toEqual({ id: "t1", stopping: false });
    expect(stepStop(command({ task: { id: "t1" } }), thread())).toBeNull();
    expect(stepStop(command({ status: "completed" }), thread())).toBeNull();
    expect(stepStop(command({ task: undefined }), thread())).toBeNull();
  });

  it("follows a step whose task outlives it by the agent's wait", () => {
    expect(stepStop(subagent(), thread())).toBeNull();
    expect(stepStop(subagent(), thread({ waits: [wait("t2")] }))).toBeNull();
    expect(stepStop(subagent(), thread({ waits: [wait("t2", { can_stop: true })] }))).toEqual({ id: "t2", stopping: false });
  });

  it("is under way for the timeline and the bar alike until the task ends", () => {
    const stopping = thread({ stopping: [task("t1")], waits: [wait("t1", { can_stop: true })] });
    expect(stepStop(command(), stopping)).toEqual({ id: "t1", stopping: true });
    expect(waitStop(stopping.waits![0]!, stopping)).toEqual({ id: "t1", stopping: true });
    expect(waitStop(wait("timer"), stopping)).toBeNull();
    // The thread forgets it only after the step settled; the step is not "stopping" by then.
    expect(stepStop(command({ status: "failed" }), thread({ stopping: [task("t1")] }))).toBeNull();
  });

  it("leaves a word on background tasks while the agent rests", () => {
    const stopped = [task("t1"), task("fg", { background: false })];
    expect(untoldStops(thread({ stopped }))).toEqual([stopped[0]]);
    expect(untoldStops(thread({ stopped, status: "active" }))).toEqual([]);
    expect(stoppedTitle([task("npm run dev\nmore")])).toBe("Stopped npm run dev");
    expect(stoppedTitle([task("a"), task("b")])).toBe("Stopped 2 background tasks");
  });

  it("finds the step by its item, else by the task", () => {
    expect(ranTask(command(), task("other", { item_id: "c1" }))).toBe(true);
    expect(ranTask(command(), task("t1", { item_id: "c2" }))).toBe(false);
    expect(ranTask(subagent(), task("t2"))).toBe(true);
  });
});

describe("a stopped step", () => {
  const events = (...list: object[]) => list.map((event, index) => ({ seq: index + 1, ts: (index + 1) * 1000, ...event }) as ThreadEvent);
  const done = (id: string) => command({ id, status: "completed", exit_code: 0, task: undefined });

  it("is marked with when it was stopped, whichever event comes first", () => {
    const settled = { type: "item/completed", item: command({ status: "failed", exit_code: 137 }) };
    const stopped = { type: "task/stopped", task: task("t1", { item_id: "c1" }) };
    for (const order of [[settled, stopped], [stopped, settled]]) {
      const timeline = applyEvents(emptyTimeline, events({ type: "item/started", item: command() }, ...order));
      expect(timeline.entries).toHaveLength(1);
      const entry = timeline.entries[0]!;
      expect(entry.kind === "item" && entry.stoppedTs).toBe((order.indexOf(stopped) + 2) * 1000);
    }
  });

  it("marks the latest step when an id was used twice", () => {
    const timeline = applyEvents(
      emptyTimeline,
      events(
        { type: "item/started", item: subagent() },
        { type: "item/started", item: subagent({ id: "a2" }) },
        { type: "task/stopped", task: task("t2", { kind: "agent" }) },
      ),
    );
    expect(timeline.entries.map((entry) => entry.kind === "item" && entry.stoppedTs !== undefined)).toEqual([false, true]);
  });

  it("is told of by the group it is folded into", () => {
    const entries = ["1", "2", "3", "4"].map((id) => ({ kind: "item" as const, key: id, ts: 1, item: done(id) }));
    const [group] = groupSteps([...entries.slice(0, 3), { ...entries[3]!, stoppedTs: 5 }], { live: false });
    expect(group).toMatchObject({ kind: "steps", steps: 4, marks: { stopped: 1, failed: 0 } });
  });
});
