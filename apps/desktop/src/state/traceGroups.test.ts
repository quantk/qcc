import { describe, expect, it } from "vitest";

import type { Item, ItemShape, ItemStatus } from "../api/protocol.gen";
import type { Entry } from "./timeline";
import { type StepCounts, type TimelineRow, groupSteps, stepsSummary } from "./traceGroups";

const THREAD = "thr_0123456789abcdef0123456789abcdef";

let seq = 0;
function item(shape: ItemShape, options: { status?: ItemStatus; ts?: number; endTs?: number; key?: string } = {}): Entry {
  const key = options.key ?? String(++seq);
  const ts = options.ts ?? 1000;
  return {
    kind: "item",
    key,
    ts,
    endTs: options.endTs ?? ts,
    item: { id: key, status: options.status ?? "completed", ...shape } as Item,
  };
}

const command = (options?: Parameters<typeof item>[1], extra: Partial<{ exit_code: number; output: string }> = {}) =>
  item({ type: "command", command: "ls", ...extra }, options);
const read = (options?: Parameters<typeof item>[1]) => item({ type: "fileRead", path: "/a.rs" }, options);
const thought = (text = "Hmm", options?: Parameters<typeof item>[1]) => item({ type: "reasoning", text }, options);
const reply = (text = "Done") => item({ type: "agentMessage", text });
const user = (): Entry => ({ kind: "user", key: String(++seq), ts: 0, text: "go", notes: [], attachments: [], steered: false, queued: false });

/** Each row as the keys it holds: a string for an entry, an array for a group. */
function shape(rows: readonly TimelineRow[]): (string | string[])[] {
  return rows.map((row) => (row.kind === "steps" ? row.entries.map((entry) => entry.key) : row.key));
}

const keys = (entries: readonly Entry[]) => entries.map((entry) => entry.key);

describe("step groups", () => {
  it("folds three or more finished steps between replies", () => {
    const steps = [command(), read(), thought()];
    const entries = [user(), ...steps, reply()];
    expect(shape(groupSteps(entries, { live: false }))).toEqual([entries[0]!.key, keys(steps), entries[4]!.key]);
  });

  it("gives the same group again until its steps change", () => {
    const entries = [user(), command(), read(), thought(), reply("Do")];
    const [, group] = groupSteps(entries, { live: true });
    const [, again] = groupSteps([...entries.slice(0, -1), reply("Done")], { live: true });
    expect(again).toBe(group);
    const [, more] = groupSteps([...entries.slice(0, -1), command(), reply()], { live: true });
    expect(more).not.toBe(group);
    const [, open] = groupSteps(entries.slice(0, -1), { live: true });
    expect(open).toMatchObject({ kind: "steps", live: true });
  });

  it("leaves one or two steps as they are", () => {
    const entries = [user(), command(), read(), reply(), read()];
    expect(shape(groupSteps(entries, { live: false }))).toEqual(keys(entries));
  });

  it("keeps running, failed and declined steps out, where they were", () => {
    const failed = command(undefined, { exit_code: 1 });
    const declined = command({ status: "declined" });
    const running = read({ status: "pending" });
    const before = [read(), read(), read()];
    const after = [read(), read(), read()];
    const entries = [...before, failed, declined, ...after, running];
    expect(shape(groupSteps(entries, { live: true }))).toEqual([
      keys(before),
      failed.key,
      declined.key,
      keys(after),
      running.key,
    ]);
  });

  it("keeps edits, sub-agents and whatever names a thread apart", () => {
    const edit = item({ type: "fileChange", path: "/a.rs" });
    const agent = item({ type: "tool", name: "Agent", subagent: { description: "Look" } });
    const spawn = command(undefined, { output: `${THREAD}\n` });
    const mention = thought(`Wait for ${THREAD}`);
    const toolCall = item({ type: "tool", name: "wait", input: { thread: THREAD } });
    const entries = [read(), read(), edit, read(), agent, spawn, mention, toolCall];
    expect(shape(groupSteps(entries, { live: false }))).toEqual(keys(entries));
  });

  it("keeps out what it is told to", () => {
    const noted = read();
    const entries = [read(), read(), noted, read()];
    expect(shape(groupSteps(entries, { live: false, apart: (entry) => entry === noted }))).toEqual(keys(entries));
  });

  it("does not count thinking without text, but folds it with the steps around it", () => {
    const silent = thought("");
    const entries = [read(), silent, read()];
    expect(shape(groupSteps(entries, { live: false }))).toEqual(keys(entries));
    const more = [read(), silent, read(), read()];
    const [group] = groupSteps(more, { live: false });
    expect(group?.kind === "steps" && group.counts).toEqual({ command: 0, read: 3, search: 0, tool: 0, thought: 0 });
    expect(shape(groupSteps(more, { live: false }))).toEqual([keys(more)]);
  });

  it("times a group by the wall clock, not the sum of its steps", () => {
    const entries = [
      read({ ts: 1000, endTs: 5000 }),
      read({ ts: 1500, endTs: 4000 }),
      command({ ts: 2000, endTs: 9000 }),
      read({ ts: 8000 }),
    ];
    const [group] = groupSteps(entries, { live: false });
    expect(group?.kind === "steps" && group.timing).toEqual({ startedAt: 1000, endedAt: 9000 });
  });

  it("is live until the agent answers after it, while the turn is under way", () => {
    const steps = [read(), read(), read()];
    const live = (entries: Entry[], open: boolean) =>
      groupSteps(entries, { live: open }).flatMap((row) => (row.kind === "steps" ? [row.live] : []));
    expect(live([user(), ...steps], true)).toEqual([true]);
    // A step still running does not end the series; it only stands apart from it.
    expect(live([user(), ...steps, command({ status: "pending" })], true)).toEqual([true]);
    expect(live([user(), ...steps, reply()], true)).toEqual([false]);
    expect(live([user(), ...steps], false)).toEqual([false]);
  });

  it("keys a group by its first step, so it stays the same row as it grows", () => {
    const steps = [read(), read(), read()];
    const [before] = groupSteps(steps, { live: true });
    const [after] = groupSteps([...steps, read()], { live: true });
    expect(before?.key).toBe(after?.key);
  });
});

describe("step summaries", () => {
  const counts = (some: Partial<StepCounts>): StepCounts => ({
    command: 0,
    read: 0,
    search: 0,
    tool: 0,
    thought: 0,
    ...some,
  });

  it("counts steps by kind", () => {
    expect(stepsSummary(counts({ command: 2, read: 2, thought: 2 }))).toEqual({
      title: "6 steps",
      detail: "2 commands · 2 reads · 2 thoughts",
    });
    expect(stepsSummary(counts({ command: 1, search: 1, tool: 1 }))).toEqual({
      title: "3 steps",
      detail: "1 command · 1 search · 1 tool call",
    });
  });

  it("names steps of one kind alone", () => {
    expect(stepsSummary(counts({ read: 4 }))).toEqual({ title: "4 reads", detail: null });
    expect(stepsSummary(counts({ search: 3 }))).toEqual({ title: "3 searches", detail: null });
  });
});
