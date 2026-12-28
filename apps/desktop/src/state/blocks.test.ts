import { describe, expect, it } from "vitest";

import {
  type BlockInfo,
  type Layout,
  arrange,
  blocksIn,
  currentBlockId,
  dropIndex,
  fits,
  isPinned,
  moveBlock,
  parseLayout,
  placementOf,
  resetBlock,
} from "./blocks";

const blocks: BlockInfo[] = [
  { id: "home", scope: "app", placement: { slot: "views", order: 0 } },
  { id: "wall", scope: "app", placement: { slot: "views", order: 5 } },
  { id: "timeline", scope: "thread", placement: { slot: "thread.tabs", order: 0 } },
  { id: "changes", scope: "thread", placement: { slot: "thread.tabs", order: 10 } },
  { id: "usage", scope: "thread", placement: { slot: "thread.panel", order: 0 } },
  { id: "details", scope: "thread", placement: { slot: "thread.panel", order: 20 } },
  { id: "extra", scope: "app", placement: { slot: null, order: 0 } },
];

const ids = (list: readonly BlockInfo[]) => list.map((block) => block.id);

describe("block layout", () => {
  it("puts every block in its default place without a layout", () => {
    const { slots, hidden } = arrange(blocks, {});
    expect(ids(slots.views)).toEqual(["home", "wall"]);
    expect(ids(slots["thread.tabs"])).toEqual(["timeline", "changes"]);
    expect(ids(slots["thread.panel"])).toEqual(["usage", "details"]);
    expect(ids(slots.sidebar)).toEqual([]);
    expect(ids(slots["thread.composer"])).toEqual([]);
    expect(ids(hidden)).toEqual(["extra"]);
  });

  it("lets a block that needs nothing go anywhere, and a thread's block only beside a thread", () => {
    expect(fits("app", "thread.panel")).toBe(true);
    expect(fits("app", "sidebar")).toBe(true);
    expect(fits("thread", "thread.tabs")).toBe(true);
    expect(fits("thread", "thread.composer")).toBe(true);
    expect(fits("thread", "views")).toBe(false);
    expect(fits("thread", "sidebar")).toBe(false);
  });

  it("moves a block to another slot at a position and keeps the order written down", () => {
    const layout = moveBlock(blocks, {}, "changes", "thread.panel", 1);
    expect(ids(blocksIn(blocks, layout, "thread.panel"))).toEqual(["usage", "changes", "details"]);
    expect(ids(blocksIn(blocks, layout, "thread.tabs"))).toEqual(["timeline"]);
  });

  it("pins a block in the side panel, apart from those in its menu", () => {
    const pinned = (layout: Layout) =>
      ids(blocksIn(blocks, layout, "thread.panel").filter((block) => isPinned(placementOf(block, layout))));
    expect(pinned({})).toEqual([]);
    let layout = moveBlock(blocks, {}, "changes", "thread.panel", undefined, true);
    layout = moveBlock(blocks, layout, "details", "thread.panel", 0, true);
    expect(pinned(layout)).toEqual(["details", "changes"]);
    expect(ids(blocksIn(blocks, layout, "thread.panel"))).toEqual(["details", "changes", "usage"]);
    // Nothing is written for one that has not moved.
    expect(layout.usage).toBeUndefined();
    layout = moveBlock(blocks, layout, "changes", "thread.panel", 0);
    expect(pinned(layout)).toEqual(["details"]);
    expect(ids(blocksIn(blocks, layout, "thread.panel"))).toEqual(["details", "changes", "usage"]);
  });

  it("leaves what an earlier version placed in the side panel unpinned", () => {
    const layout = parseLayout({ changes: { slot: "thread.panel", order: 0 } });
    expect(isPinned(placementOf(blocks[3]!, layout))).toBe(false);
  });

  it("reorders within a slot", () => {
    const layout = moveBlock(blocks, {}, "wall", "views", 0);
    expect(ids(blocksIn(blocks, layout, "views"))).toEqual(["wall", "home"]);
    const back = moveBlock(blocks, layout, "wall", "views", 5);
    expect(ids(blocksIn(blocks, back, "views"))).toEqual(["home", "wall"]);
  });

  it("appends when no position is given", () => {
    const layout = moveBlock(blocks, {}, "home", "thread.tabs");
    expect(ids(blocksIn(blocks, layout, "thread.tabs"))).toEqual(["timeline", "changes", "home"]);
  });

  it("hides a block and shows it again", () => {
    const hidden = moveBlock(blocks, {}, "wall", null);
    expect(ids(arrange(blocks, hidden).hidden)).toEqual(["extra", "wall"]);
    const shown = moveBlock(blocks, hidden, "extra", "sidebar");
    expect(ids(blocksIn(blocks, shown, "sidebar"))).toEqual(["extra"]);
  });

  it("refuses to put a thread's block where there is no thread", () => {
    const layout: Layout = {};
    expect(moveBlock(blocks, layout, "timeline", "views", 0)).toBe(layout);
    expect(moveBlock(blocks, layout, "unknown", "views", 0)).toBe(layout);
  });

  it("ignores a stored place that no longer fits the block", () => {
    const layout: Layout = { timeline: { slot: "sidebar", order: 0 } };
    expect(ids(blocksIn(blocks, layout, "thread.tabs"))).toEqual(["timeline", "changes"]);
  });

  it("stores only what differs from the defaults and keeps places of blocks not here now", () => {
    const layout = moveBlock(blocks, { "plugin/board": { slot: "sidebar", order: 0 } }, "wall", "views", 1);
    // `home` stays at its default order, so nothing is written for it.
    expect(layout).toEqual({ "plugin/board": { slot: "sidebar", order: 0 }, wall: { slot: "views", order: 10 } });
    const later = [...blocks, { id: "plugin/board", scope: "app", placement: { slot: "views", order: 100 } } as BlockInfo];
    expect(ids(blocksIn(later, layout, "sidebar"))).toEqual(["plugin/board"]);
  });

  it("puts a block that arrives later at its default place among the user's order", () => {
    const layout = moveBlock(blocks, {}, "wall", "views", 0);
    const later = [...blocks, { id: "metrics", scope: "app", placement: { slot: "views", order: 20 } } as BlockInfo];
    expect(ids(blocksIn(later, layout, "views"))).toEqual(["wall", "home", "metrics"]);
  });

  it("loads a layout that names blocks no module offers any more", () => {
    // `thread.skills` and `thread.mcp` were thread tabs once; a layout from then still loads.
    const layout = parseLayout({
      "thread.skills": { slot: "thread.tabs", order: 5 },
      "thread.mcp": { slot: null, order: 0 },
      changes: { slot: "thread.tabs", order: -1 },
    });
    expect(ids(blocksIn(blocks, layout, "thread.tabs"))).toEqual(["changes", "timeline"]);
    expect(ids(arrange(blocks, layout).hidden)).toEqual(["extra"]);
  });

  it("resets one block", () => {
    const layout = moveBlock(blocks, {}, "usage", null);
    expect(ids(blocksIn(blocks, resetBlock(layout, "usage"), "thread.panel"))).toEqual(["usage", "details"]);
  });

  it("reads back only well-formed entries", () => {
    expect(parseLayout(null)).toEqual({});
    expect(parseLayout([1, 2])).toEqual({});
    expect(
      parseLayout({
        a: { slot: "sidebar", order: 3 },
        b: { slot: null, order: 0 },
        c: { slot: "nowhere", order: 0 },
        d: { slot: "views" },
        e: "views",
      }),
    ).toEqual({ a: { slot: "sidebar", order: 3 }, b: { slot: null, order: 0 } });
  });

  it("forgets retired blocks but keeps unknown ones", () => {
    expect(
      parseLayout({
        "changes.panel": { slot: "thread.tabs", order: 4 },
        overview: { slot: "views", order: 0 },
        live: { slot: "sidebar", order: 3 },
        "plugin:notes/thread": { slot: null, order: 0 },
      }),
    ).toEqual({ "plugin:notes/thread": { slot: null, order: 0 } });
    expect(currentBlockId("changes.panel")).toBe("changes");
    expect(currentBlockId("files.tree")).toBe("files.tree");
  });

  it("finds where a dragged block lands among the others", () => {
    expect(dropIndex([10, 30, 50], 5)).toBe(0);
    expect(dropIndex([10, 30, 50], 31)).toBe(2);
    expect(dropIndex([10, 30, 50], 99)).toBe(3);
    expect(dropIndex([], 99)).toBe(0);
  });
});
