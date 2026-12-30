import { describe, expect, it } from "vitest";

import type { Item, ItemShape, ItemStatus } from "../api/protocol.gen";
import type { Entry, ItemEntry } from "./timeline";
import {
  type StepCounts,
  type StepGroup,
  type TimelineRow,
  groupSteps,
  markTexts,
  rowIndexOf,
  stepsSummary,
  unfoldedSince,
} from "./traceGroups";

const THREAD = "thr_0123456789abcdef0123456789abcdef";

let seq = 0;
function item(shape: ItemShape, options: { status?: ItemStatus; ts?: number; endTs?: number; key?: string } = {}): ItemEntry {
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

const pending = { status: "pending" } as const;
const running = (options?: Parameters<typeof item>[1]) => command({ ...pending, ...options });
const background = (options?: Parameters<typeof item>[1]) => task(command({ ...pending, ...options }));
const task = (entry: ItemEntry): ItemEntry => ({ ...entry, item: { ...entry.item, task: { id: "t", background: true } } });
const question = (resolved = false): Entry =>
  ({
    kind: "interaction",
    key: String(++seq),
    ts: 0,
    id: "i",
    request: { type: "approval", title: "", options: [] },
    ...(resolved && { resolution: { type: "text", text: "yes" } }),
  }) as Entry;

const done = (...entries: Entry[]) => groupSteps(entries, { live: false });
const live = (...entries: Entry[]) => groupSteps(entries, { live: true });
const groupsIn = (rows: readonly TimelineRow[]) => rows.filter((row): row is StepGroup => row.kind === "steps");
/** The phase of each group; an empty one is `next`. */
const phases = (rows: readonly TimelineRow[]) => groupsIn(rows).map((group) => (group.steps === 0 ? "next" : group.phase));

describe("what a group holds", () => {
  it("is all the agent did between two replies", () => {
    const edit = item({ type: "fileChange", path: "/a.rs", diff: "+a" });
    const todos = item({ type: "todos", todos: [] });
    const steps = [command(), read(), thought(), edit, todos, command({}, { exit_code: 1 }), command({ status: "declined" })];
    const entries = [user(), ...steps, reply(), read(), read(), reply()];
    expect(shape(done(...entries))).toEqual([entries[0]!.key, keys(steps), entries[8]!.key, keys(entries.slice(9, 11)), entries[11]!.key]);
  });

  it("is never one finished step alone, whatever it is", () => {
    for (const step of [read(), command({}, { exit_code: 1 }), background(), item({ type: "fileChange", path: "/a.rs", diff: "+a" })]) {
      expect(shape(done(user(), step, reply()))[1]).toBe(step.key);
    }
    const alone = command();
    expect(shape(done(thought(""), alone, thought(""), reply()))[0]).toBe(alone.key);
  });

  it("is not sub-agents, subthreads, the wait for them, questions and notices", () => {
    const agent = item({ type: "tool", name: "Agent", subagent: { description: "Look" } });
    const spawn = item({ type: "command", command: "qcc thread spawn --prompt x" }, pending);
    const wait = item({ type: "command", command: `qcc thread wait ${THREAD}` });
    const notice: Entry = { kind: "notice", key: "n", ts: 0, level: "error", text: "The turn failed" };
    const entries = [read(), agent, read(), spawn, wait, question(true), notice];
    expect(shape(done(...entries))).toEqual(keys(entries));
  });

  it("is also what only names a thread", () => {
    const steps = [
      command(undefined, { output: `${THREAD}\n` }),
      item({ type: "command", command: `qcc thread diff ${THREAD}` }),
      item({ type: "command", command: "qcc thread spawn --help", output: `[env: QCC_THREAD_ID=${THREAD}]` }),
      thought(`Look at ${THREAD}`),
      item({ type: "tool", name: "show", input: { thread: THREAD } }),
    ];
    expect(shape(done(...steps, reply()))[0]).toEqual(keys(steps));
  });

  it("is not what it is told to leave out", () => {
    const noted = read();
    const entries = [read(), read(), noted, read()];
    expect(shape(groupSteps(entries, { live: false, apart: (entry) => entry === noted }))).toEqual([
      keys(entries.slice(0, 2)),
      noted.key,
      entries[3]!.key,
    ]);
  });

  it("counts no thinking without text, though it is among the steps", () => {
    const entries = [read(), thought(""), read()];
    const [group] = groupsIn(done(...entries));
    expect(group).toMatchObject({ steps: 2, counts: { read: 2, thought: 0 } });
    expect(shape([group!])).toEqual([keys(entries)]);
  });

  it("times it by the wall clock, without what went on in the background", () => {
    const [group] = groupsIn(
      done(read({ ts: 1000, endTs: 5000 }), task(command({ ts: 1500, endTs: 90_000 })), command({ ts: 2000, endTs: 9000 }), read({ ts: 8000 })),
    );
    expect(group!.timing).toEqual({ startedAt: 1000, endedAt: 9000 });
  });
});

describe("what a finished group tells of", () => {
  const marks = (...entries: Entry[]) => markTexts(groupsIn(done(...entries))[0]!.marks).map(({ text }) => text);

  it("is what failed, was declined or was stopped", () => {
    expect(marks(read(), command())).toEqual([]);
    expect(marks(read({ status: "failed" }), command({}, { exit_code: 2 }), command({ status: "declined" }))).toEqual(["2 failed", "1 declined"]);
    // Its exit code says nothing: the user killed it.
    expect(marks(read(), { ...command({ status: "failed" }, { exit_code: 137 }), stoppedTs: 5 })).toEqual(["1 stopped by you"]);
    expect(marks(read(), command({ status: "interrupted" }))).toEqual(["1 interrupted"]);
  });

  it("is a command left in the background until it ends", () => {
    expect(marks(read(), background(), reply())).toEqual(["1 in the background"]);
    expect(marks(read(), task(command()), reply())).toEqual([]);
  });
});

describe("the work under way", () => {
  it("is the last group, from its first step on, until the agent replies", () => {
    expect(phases(live(user(), running()))).toEqual(["working"]);
    expect(phases(live(user(), read(), reply(), read()))).toEqual(["working"]);
    expect(phases(live(user(), read(), read(), reply()))).toEqual(["done", "next"]);
    expect(phases(done(user(), read(), read()))).toEqual(["done"]);
  });

  it("is said even where there is no step yet", () => {
    expect(phases(live(user()))).toEqual(["next"]);
    expect(phases(live(user(), thought("", pending)))).toEqual(["next"]);
    expect(phases(live())).toEqual(["next"]);
    expect(phases(live(user(), read(), reply()))).toEqual(["next"]);
    // Steered into the turn: what is at the end says it was heard.
    expect(phases(live(user(), running(), user()))).toEqual(["next"]);
    expect(phases(done(user()))).toEqual([]);
  });

  it("counts the time from what the agent works on after", () => {
    const [group] = groupsIn(live({ ...reply(), ts: 1000, endTs: 4000 } as Entry));
    expect(group!.timing).toEqual({ startedAt: 4000 });
  });

  it("is not said twice while something at the end shows it", () => {
    const writing = item({ type: "agentMessage", text: "So" }, pending);
    const agent = item({ type: "tool", name: "Agent", subagent: { description: "Look" } }, pending);
    expect(phases(live(user(), writing))).toEqual([]);
    expect(phases(live(user(), agent))).toEqual([]);
    expect(phases(live(user(), task(agent)))).toEqual(["next"]);
    expect(phases(groupSteps([user(), writing], { live: true, stalled: true }))).toEqual(["next"]);
  });

  it("goes on while a reply has no words yet", () => {
    const blank = item({ type: "agentMessage", text: "" }, pending);
    const entries = [user(), read(), read(), blank];
    expect(shape(live(...entries))).toEqual([entries[0]!.key, keys(entries.slice(1, 3))]);
    expect(phases(live(...entries))).toEqual(["working"]);
  });

  it("waits while the user is asked, and goes on where the step they allowed is", () => {
    expect(phases(live(user(), read(), running(), question()))).toEqual(["waiting"]);
    expect(phases(live(user(), reply(), question()))).toEqual([]);
    expect(phases(live(user(), read(), running(), question(true)))).toEqual(["working"]);
    expect(phases(live(user(), read(), command(), question(true)))).toEqual(["done", "next"]);
  });

  it("knows of what runs beside it", () => {
    const agent = item({ type: "tool", name: "Agent", subagent: { description: "Look" } }, pending);
    expect(groupsIn(live(user(), agent, read()))[0]!.elsewhere).toBe(true);
    expect(groupsIn(live(agent, user(), read()))[0]!.elsewhere).toBe(false);
  });

  it("is the same row, and the same object, until something in it changes", () => {
    const entries = [user(), read(), read()];
    const [group] = groupsIn(live(...entries));
    expect(groupsIn(live(...entries))[0]).toBe(group);
    const [more] = groupsIn(live(...entries, read()));
    expect(more).not.toBe(group);
    expect(more!.key).toBe(group!.key);
    const [over] = groupsIn(live(...entries, reply()));
    expect(over).toMatchObject({ key: group!.key, phase: "done" });
    expect(groupsIn(live(...entries, reply("More")))[0]).toBe(over);
    const said = reply();
    expect(live(user(), said).at(-1)).toBe(live(user(), said).at(-1));
  });
});

describe("what the user unfolded", () => {
  const rowsOf = (rows: readonly TimelineRow[], prefix = "") => rows.map((entry) => ({ key: prefix + entry.key, entry }));
  const [a, b, c, d, e] = [read(), read(), read(), read(), read()];
  const open = (...keys: string[]) => (key: string) => (keys.includes(key) ? true : null);

  it("stays so when the group is done: it is the same row", () => {
    expect(unfoldedSince(rowsOf(live(a, b)), rowsOf(live(a, b, reply())), open(`steps:${a.key}`))).toEqual([]);
    expect(live(a, b)[0]!.key).toBe(live(a, b, reply())[0]!.key);
  });

  it("stays so in the parts a note splits it into", () => {
    const whole = rowsOf(done(a, b, c, d, e));
    const split = rowsOf(groupSteps([a, b, c, d, e], { live: false, apart: (entry) => entry === c }));
    expect(unfoldedSince(whole, split, open(`steps:${a.key}`))).toEqual([`steps:${d.key}`]);
    expect(unfoldedSince(whole, split, () => null)).toEqual([]);
    expect(unfoldedSince(rowsOf(done(a, b, c, d, e), "origin:"), split.map((row) => ({ ...row, key: `origin:${row.key}` })), open(`origin:steps:${a.key}`))).toEqual([
      `origin:steps:${d.key}`,
    ]);
  });

  it("stays in view when a step gets company", () => {
    expect(unfoldedSince(rowsOf(done(a)), rowsOf(done(a, b)), open(a.key))).toEqual([`steps:${a.key}`]);
    // A folded one stays folded, and so does what the user folded.
    expect(unfoldedSince(rowsOf(done(a)), rowsOf(done(a, b)), () => null)).toEqual([]);
    expect(unfoldedSince(rowsOf(done(a)), rowsOf(done(a, b)), (key) => key === a.key)).toEqual([]);
  });

  it("is found by the key of a step or of the group it was in", () => {
    const rows = rowsOf(done(user(), a, b, reply(), c));
    expect(rowIndexOf(rows, b.key)).toBe(1);
    expect(rowIndexOf(rows, `steps:${b.key}`)).toBe(1);
    expect(rowIndexOf(rows, `steps:${c.key}`)).toBe(3);
    expect(rowIndexOf(rowsOf(done(a, b), "origin:"), `origin:${b.key}`)).toBe(0);
    expect(rowIndexOf(rows, "nowhere")).toBe(-1);
  });
});

describe("step summaries", () => {
  const counts = (some: Partial<StepCounts>): StepCounts => ({ edit: 0, command: 0, read: 0, search: 0, tool: 0, todos: 0, thought: 0, ...some });

  it("counts steps by kind", () => {
    expect(stepsSummary(counts({ command: 4, read: 3, edit: 2 }))).toEqual({ title: "9 steps", detail: "2 edits · 4 commands · 3 reads" });
    expect(stepsSummary(counts({ command: 1, search: 1, tool: 1 }))).toEqual({ title: "3 steps", detail: "1 command · 1 search · 1 tool call" });
  });

  it("names steps of one kind alone", () => {
    expect(stepsSummary(counts({ read: 4 }))).toEqual({ title: "4 reads", detail: null });
    expect(stepsSummary(counts({ search: 3 }))).toEqual({ title: "3 searches", detail: null });
  });
});
