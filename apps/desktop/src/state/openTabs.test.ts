import { describe, expect, it } from "vitest";

import type { Layout } from "./blocks";
import {
  CLOSED_LIMIT,
  NO_TABS,
  ONLY_PAGE,
  type TabsByThread,
  activate,
  activateCentre,
  blockTab,
  close,
  closeAll,
  closeOthers,
  drop,
  migrateTabs,
  move,
  open,
  openTabId,
  pageTab,
  parseTabs,
  prune,
  serializeTabs,
  tabsOf,
  withKnownKinds,
} from "./openTabs";

const file = (path: string, line?: number) => ({ kind: "file", key: path, params: line ? { path, line } : { path } });
const ids = (state: TabsByThread, thread = "t1") => tabsOf(state, thread).open.map((tab) => tab.key);
const active = (state: TabsByThread, thread = "t1") => tabsOf(state, thread).active;

describe("open tabs", () => {
  it("opens a tab and shows it", () => {
    const state = open({}, "t1", file("a.rs"));
    expect(ids(state)).toEqual(["a.rs"]);
    expect(active(state)).toBe(openTabId("file", "a.rs"));
  });

  it("shows the tab already open for the same key, with the new parameters", () => {
    let state = open({}, "t1", file("a.rs"));
    state = open(state, "t1", file("b.rs"));
    state = open(state, "t1", file("a.rs", 42));
    expect(ids(state)).toEqual(["a.rs", "b.rs"]);
    expect(active(state)).toBe(openTabId("file", "a.rs"));
    const tab = tabsOf(state, "t1").open[0];
    expect(tab?.params).toEqual({ path: "a.rs", line: 42 });
    expect(tab?.opened).toBe(2);
  });

  it("puts a new tab at the end, whichever is shown", () => {
    let state = open({}, "t1", file("a"));
    state = open(state, "t1", file("b"));
    state = activate(state, "t1", openTabId("file", "a"));
    state = open(state, "t1", file("c"));
    expect(ids(state)).toEqual(["a", "b", "c"]);
  });

  it("opens one in the background without changing what is shown", () => {
    let state = open({}, "t1", file("a"));
    state = open(state, "t1", pageTab(ONLY_PAGE), true);
    expect(ids(state)).toEqual(["a", ONLY_PAGE]);
    expect(active(state)).toBe(openTabId("file", "a"));
    expect(open(state, "t1", pageTab(ONLY_PAGE), true)).toBe(state);
    // In a thread without tabs the panel keeps its first page.
    expect(active(open({}, "t2", pageTab("1"), true), "t2")).toBeNull();
  });

  it("may have several of a kind, told apart by their keys", () => {
    let state = open({}, "t1", pageTab(ONLY_PAGE));
    state = open(state, "t1", pageTab("2"));
    expect(ids(state)).toEqual([ONLY_PAGE, "2"]);
  });

  it("drops what cannot be opened again from those closed lately too", () => {
    let state = open(open({}, "t1", pageTab("1")), "t1", pageTab("2"));
    state = close(state, "t1", [openTabId("page", "1")]);
    state = drop(state, "t1", [openTabId("page", "1"), openTabId("page", "2")]);
    expect(tabsOf(state, "t1")).toMatchObject({ open: [], active: null, closed: [] });
  });

  it("keeps each thread's tabs and the tab shown apart", () => {
    let state = open({}, "t1", file("a"));
    state = activate(state, "t2", "thread.summary");
    expect(ids(state, "t2")).toEqual([]);
    expect(active(state, "t2")).toBe("thread.summary");
    expect(active(state)).toBe(openTabId("file", "a"));
  });

  it("keeps the tab over the conversation apart from the panel's", () => {
    let state = activateCentre({}, "t1", "changes");
    state = open(state, "t1", file("a"));
    state = closeAll(state, "t1");
    expect(tabsOf(state, "t1").block).toBe("changes");
  });

  it("shows a neighbour when the tab shown closes, and the first page after the last", () => {
    let state: TabsByThread = {};
    for (const path of ["a", "b", "c"]) state = open(state, "t1", file(path));
    state = activate(state, "t1", openTabId("file", "b"));
    state = close(state, "t1", [openTabId("file", "b")]);
    expect(active(state)).toBe(openTabId("file", "c"));
    state = close(state, "t1", [openTabId("file", "c")]);
    expect(active(state)).toBe(openTabId("file", "a"));
    state = close(state, "t1", [openTabId("file", "a")]);
    expect(active(state)).toBeNull();
    expect(ids(state)).toEqual([]);
  });

  it("remembers the tabs closed lately, the last one first, until they are opened again", () => {
    let state: TabsByThread = {};
    const paths = ["a", "b", "c", "d", "e", "f"];
    for (const path of paths) state = open(state, "t1", file(path));
    for (const path of paths) state = close(state, "t1", [openTabId("file", path)]);
    const closed = () => tabsOf(state, "t1").closed.map((tab) => tab.key);
    expect(closed()).toEqual(["f", "e", "d", "c", "b"]);
    expect(closed()).toHaveLength(CLOSED_LIMIT);
    state = open(state, "t1", file("d"));
    expect(closed()).toEqual(["f", "e", "c", "b"]);
    // Sections are always in the menu above.
    state = open(state, "t1", blockTab("changes"));
    state = close(state, "t1", [openTabId("block", "changes")]);
    expect(closed()).toEqual(["f", "e", "c", "b"]);
  });

  it("moves a tab before another or to the end", () => {
    let state: TabsByThread = {};
    for (const path of ["a", "b", "c"]) state = open(state, "t1", file(path));
    const id = (path: string) => openTabId("file", path);
    expect(ids(move(state, "t1", id("c"), id("a")))).toEqual(["c", "a", "b"]);
    expect(ids(move(state, "t1", id("a"), id("c")))).toEqual(["b", "a", "c"]);
    expect(ids(move(state, "t1", id("a"), null))).toEqual(["b", "c", "a"]);
    expect(active(move(state, "t1", id("a"), null))).toBe(id("c"));
    expect(move(state, "t1", id("a"), id("b"))).toBe(state);
    expect(move(state, "t1", id("a"), id("a"))).toBe(state);
    expect(move(state, "t1", id("gone"), null)).toBe(state);
  });

  it("closes a tab not shown without changing what is shown", () => {
    let state = open({}, "t1", file("a"));
    state = open(state, "t1", file("b"));
    state = close(state, "t1", [openTabId("file", "a")]);
    expect(active(state)).toBe(openTabId("file", "b"));
    expect(close(state, "t1", ["tab:file:nothing"])).toBe(state);
  });

  it("closes the others and all", () => {
    let state = open({}, "t1", file("a"));
    state = open(state, "t1", file("b"));
    state = open(state, "t1", file("c"));
    const others = closeOthers(state, "t1", openTabId("file", "a"));
    expect(ids(others)).toEqual(["a"]);
    expect(active(others)).toBe(openTabId("file", "a"));
    const none = closeAll(state, "t1");
    expect(ids(none)).toEqual([]);
    expect(active(none)).toBeNull();
    expect(tabsOf(none, "t1").closed).toHaveLength(3);
  });

  it("lets go of threads that are gone", () => {
    let state = open({}, "t1", file("a"));
    state = open(state, "t2", file("b"));
    state = prune(state, (thread) => thread === "t2");
    expect(Object.keys(state)).toEqual(["t2"]);
  });

  it("drops tabs of kinds nobody draws", () => {
    let state = activate({}, "t1", "changes");
    state = open(state, "t1", { kind: "gone", key: "x", params: {} });
    state = open(state, "t1", file("a"));
    state = activate(state, "t1", openTabId("gone", "x"));
    state = withKnownKinds(state, (kind) => kind === "file");
    expect(ids(state)).toEqual(["a"]);
    expect(active(state)).toBeNull();
  });

  it("round-trips through storage and leaves out what is malformed", () => {
    let state = activate({}, "t1", "changes");
    state = open(state, "t1", file("a.rs", 3));
    state = open(state, "t1", file("b.rs"));
    state = close(state, "t1", [openTabId("file", "b.rs")]);
    state = activateCentre(state, "t2", "plugin/board");
    const read = parseTabs(JSON.parse(JSON.stringify(serializeTabs(state))));
    expect(read).toEqual({
      t1: { ...tabsOf(state, "t1"), open: tabsOf(state, "t1").open.map((tab) => ({ ...tab, opened: 1 })) },
      t2: state.t2,
    });

    const messy = parseTabs({
      t1: {
        open: [
          { kind: "file", key: "a", params: { path: "a" } },
          { kind: "file", key: "a", params: { path: "a" } },
          { kind: 3, key: "b", params: {} },
          { kind: "file", key: "c", params: "no" },
          null,
        ],
        active: "tab:file:missing",
        block: 7,
      },
      t2: "nonsense",
      t3: { open: [], active: null, block: null },
    });
    expect(Object.keys(messy)).toEqual(["t1"]);
    expect(ids(messy)).toEqual(["a"]);
    expect(tabsOf(messy, "t1")).toMatchObject({ active: null, block: null, closed: [] });
    expect(parseTabs(null)).toEqual({});
    expect(parseTabs([1, 2])).toEqual({});
  });
});

describe("tabs kept by a version that had them over the conversation", () => {
  const saved = (active: string | null, block: string | null, ...paths: string[]) => ({ open: paths.map((path) => file(path)), active, block });
  const migrated = (entry: unknown, layout: Layout = {}) => tabsOf(migrateTabs({ t1: entry }, layout), "t1");

  it("go to the panel in their order, with the one that was shown", () => {
    const tabs = migrated(saved(openTabId("file", "a"), "timeline", "a", "b"));
    expect(tabs.open.map((tab) => tab.key)).toEqual(["a", "b"]);
    expect(tabs).toMatchObject({ active: openTabId("file", "a"), block: null });
  });

  it("take the section that was shown there along", () => {
    const tabs = migrated(saved("changes", "changes", "a"));
    expect(tabs.open.map((tab) => tab.id)).toEqual([openTabId("file", "a"), openTabId("block", "changes")]);
    expect(tabs.active).toBe(openTabId("block", "changes"));
    // Behind the file, when the file was shown.
    expect(migrated(saved(openTabId("file", "a"), "changes", "a")).active).toBe(openTabId("file", "a"));
  });

  it("leave a section over the conversation where the user has put it", () => {
    const layout: Layout = { changes: { slot: "thread.tabs", order: 10 } };
    const tabs = migrated(saved("changes", "changes", "a"), layout);
    expect(tabs.open.map((tab) => tab.key)).toEqual(["a"]);
    expect(tabs.block).toBe("changes");
  });

  it("open nothing for the conversation or a section the user has hidden", () => {
    expect(migrated(saved("timeline", "timeline"))).toBe(NO_TABS);
    expect(migrated(saved("changes", "changes"), { changes: { slot: null, order: 0 } })).toBe(NO_TABS);
    expect(migrateTabs(null, {})).toEqual({});
  });
});
