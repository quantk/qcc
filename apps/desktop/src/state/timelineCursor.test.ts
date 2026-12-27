import { describe, expect, it } from "vitest";

import type { Item } from "../api/protocol.gen";
import type { Entry } from "./timeline";
import {
  type CursorRow,
  type TimelineControls,
  goToWaitingCard,
  inView,
  listenTimelineKeys,
  messageFrom,
  placeOf,
  scrollAt,
  scrollOnto,
  scrollWithin,
  stopsOf,
} from "./timelineCursor";
import { groupSteps } from "./traceGroups";

const user = (key: string, extra: object = {}): Entry =>
  ({ kind: "user", key, ts: 0, text: key, notes: [], attachments: [], steered: false, queued: false, ...extra }) as Entry;
const item = (key: string, shape: object): Entry =>
  ({ kind: "item", key, ts: 0, item: { id: key, status: "completed", ...shape } as Item }) as Entry;
const reply = (key: string) => item(key, { type: "agentMessage", text: key });
const command = (key: string) => item(key, { type: "command", command: key, exit_code: 0 });
const rowsOf = (...entries: Entry[]): CursorRow[] => groupSteps(entries, { live: false }).map((entry) => ({ key: entry.key, entry }));

const rows = rowsOf(
  user("1"),
  command("2"),
  item("3", { type: "reasoning", text: "" }),
  command("4"),
  command("5"),
  reply("6"),
  user("7", { origin: { kind: "children_finished", threads: [] } }),
  user("8"),
  reply("9"),
);
const keys = (open: boolean) => stopsOf(rows, () => open).map((stop) => stop.key);

describe("stopsOf", () => {
  it("goes through the steps of an open group, without thinking that shows nothing", () => {
    expect(keys(false)).toEqual(["1", "steps:2", "6", "7", "8", "9"]);
    expect(keys(true)).toEqual(["1", "steps:2", "2", "4", "5", "6", "7", "8", "9"]);
  });

  it("leaves out rows that draw nothing, and knows a card that waits", () => {
    const card = { kind: "interaction", key: "10", ts: 0, id: "i", request: { type: "approval", title: "", options: [] } } as unknown as Entry;
    const stops = stopsOf([...rows, { key: "10", entry: card }, { key: "earlier", entry: null }], () => false, (row) => row !== 0);
    expect(stops.map((stop) => stop.key)).toEqual(["steps:2", "6", "7", "8", "9", "10", "earlier"]);
    expect(stops.filter((stop) => stop.waiting).map((stop) => stop.key)).toEqual(["10"]);
  });

  it("keys the steps from before a fork as the timeline does", () => {
    const forked = rows.map((row) => ({ ...row, key: `origin:${row.key}` }));
    expect(stopsOf(forked, () => true)[2]!.key).toBe("origin:2");
    expect(placeOf(stopsOf(forked, () => false), forked, "origin:4")).toBe(1);
  });
});

it("finds the cursor again when its step was folded away or is gone", () => {
  const folded = stopsOf(rows, () => false);
  expect(placeOf(folded, rows, "6")).toBe(2);
  expect(placeOf(folded, rows, "4")).toBe(1);
  expect(placeOf(folded, rows, "nowhere")).toBe(5);
  expect(placeOf(folded, rows, null)).toBe(5);
});

it("goes between the user's own messages", () => {
  const stops = stopsOf(rows, () => false);
  expect(messageFrom(stops, 5, -1)).toBe(4);
  expect(messageFrom(stops, 5, -2)).toBe(0);
  expect(messageFrom(stops, 0, 1)).toBe(4);
  expect(messageFrom(stops, 4, 1)).toBeNull();
  expect(messageFrom(stops, 4, -2)).toBeNull();
});

describe("scrolling", () => {
  const view = 500;

  it("reads a block taller than the view to its end before leaving it", () => {
    const tall = { top: 16, bottom: 900 };
    expect(scrollWithin(tall, view, 1)).toBe(150);
    expect(scrollWithin({ top: -400, bottom: 484 + 40 }, view, 1)).toBe(40);
    expect(scrollWithin({ top: -400, bottom: 484 }, view, 1)).toBe(0);
    expect(scrollWithin(tall, view, -1)).toBe(0);
    expect(scrollWithin({ top: -84, bottom: 800 }, view, -1)).toBe(-100);
    expect(scrollWithin({ top: 450, bottom: 600 }, view, 1)).toBe(0);
  });

  it("scrolls no more than it takes to see the next one", () => {
    expect(scrollOnto({ top: 100, bottom: 200 }, view, 1)).toBe(0);
    expect(scrollOnto({ top: 450, bottom: 600 }, view, 1)).toBe(116);
    expect(scrollOnto({ top: -50, bottom: 40 }, view, -1)).toBe(-66);
    expect(scrollOnto({ top: 450, bottom: 2000 }, view, 1)).toBe(434);
    expect(scrollOnto({ top: -2000, bottom: 10 }, view, -1)).toBe(-474);
  });

  it("leaves a tall block where the reader has scrolled it", () => {
    expect(scrollAt({ top: -900, bottom: 1200 }, view, 1)).toBe(0);
    expect(scrollAt({ top: 450, bottom: 600 }, view, 1)).toBe(116);
  });

  it("knows a block out of view", () => {
    expect(inView({ top: -100, bottom: 10 }, view)).toBe(false);
    expect(inView({ top: -100, bottom: 100 }, view)).toBe(true);
    expect(inView({ top: 495, bottom: 700 }, view)).toBe(false);
  });
});

it("goes to the waiting card now, or once the thread's timeline is drawn", () => {
  const went: string[] = [];
  const controls = (name: string) => ({ toWaiting: () => went.push(name) }) as unknown as TimelineControls;
  const stop = listenTimelineKeys("a", controls("a"));
  goToWaitingCard("a");
  goToWaitingCard("b");
  expect(went).toEqual(["a"]);
  listenTimelineKeys("b", controls("b"));
  stop();
  expect(went).toEqual(["a", "b"]);
});
