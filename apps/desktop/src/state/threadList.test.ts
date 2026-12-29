import { describe, expect, it } from "vitest";

import type { Thread } from "../api/protocol.gen";
import { markSeen } from "./reads";
import { threadGroups, threadTree } from "./selectors";
import { threadTone } from "./status";
import {
  activityMark,
  activityOf,
  activityText,
  listPrefs,
  listedThreads,
  nextWaiting,
  pinnedFirst,
  searchThreads,
  showsProjectLabel,
  threadFrom,
  togglePin,
} from "./threadList";

function thread(id: string, extra: Partial<Thread> = {}): Thread {
  return {
    id,
    provider: "echo",
    cwd: "/work/repo",
    parent: null,
    status: "idle",
    created_at: 1,
    updated_at: 1,
    last_seq: 1,
    ...extra,
  } as Thread;
}

const waiting = thread("waiting", { pending_interactions: [{}] } as Partial<Thread>);
const running = thread("running", { status: "active" });
const failed = thread("failed", { last_turn_status: "failed" });
const archived = thread("archived", { archived: true, status: "failed" });

describe("search", () => {
  const threads = [
    thread("a", { title: "Fix the login form", updated_at: 1 }),
    thread("b", { title: "Docs", cwd: "/work/login-service", updated_at: 5 }),
    thread("c", { title: "Old login", archived: true, updated_at: 3 }),
    thread("d", { title: "Unrelated", updated_at: 9 }),
  ];

  it("finds archived threads and paths, titles first", () => {
    expect(searchThreads(threads, "login").map((each) => each.id)).toEqual(["c", "a", "b"]);
  });

  it("takes the words in any order, ignoring case", () => {
    expect(searchThreads(threads, "FORM fix").map((each) => each.id)).toEqual(["a"]);
  });

});

describe("pins", () => {
  it("toggles and forgets what is gone", () => {
    expect([...togglePin(new Set(["gone"]), "a", new Set(["a"]))]).toEqual(["a"]);
    expect([...togglePin(new Set(["a", "b"]), "a", null)]).toEqual(["b"]);
  });

  it("puts pinned groups first, keeping the order of the rest", () => {
    const groups = threadGroups(
      [thread("1", { cwd: "/x", updated_at: 3 }), thread("2", { cwd: "/y", updated_at: 2 }), thread("3", { cwd: "/z", updated_at: 1 })],
      {},
      [],
    );
    expect(pinnedFirst(groups, new Set(["folder:/z"])).map((group) => group.key)).toEqual(["folder:/z", "folder:/x", "folder:/y"]);
  });

  it("puts pinned threads first among their siblings", () => {
    const threads = [
      thread("old", { created_at: 1 }),
      thread("new", { created_at: 2 }),
      thread("kid1", { parent: "new", created_at: 3 }),
      thread("kid2", { parent: "new", created_at: 4 }),
    ];
    expect(threadTree(threads, new Set(), new Set(["old", "kid2"])).map((row) => row.thread.id)).toEqual([
      "old",
      "new",
      "kid2",
      "kid1",
    ]);
  });
});

describe("rows", () => {
  it("leaves out a project label that repeats the group's name", () => {
    expect(showsProjectLabel(thread("a"), { name: "repo", folders: ["/work/repo"] })).toBe(false);
    expect(showsProjectLabel(thread("a"), { name: "Home", folders: ["/work/repo"] })).toBe(false);
    expect(showsProjectLabel(thread("a"), { name: "Home", folders: ["/work/repo", "/work/other"] })).toBe(true);
    expect(showsProjectLabel(thread("a", { cwd: "/elsewhere/x" }), { name: "repo", folders: ["/work/repo"] })).toBe(true);
    expect(showsProjectLabel(thread("a"), null)).toBe(true);
  });

  it("draws a finished turn green only until the thread is opened", () => {
    const finished = thread("finished", { last_turn_status: "completed", last_turn_at: 10 });
    expect(threadTone(finished, {})).toBe("ready");
    expect(threadTone(finished, markSeen({}, finished))).toBe("muted");
    expect(threadTone(thread("new"), {})).toBe("muted");
    expect(threadTone(archived, {})).toBe("muted");
    expect(threadTone(running, {})).toBe("running");
    expect(threadTone(failed, {})).toBe("failed");
  });
});

describe("activity", () => {
  it("lists running and waiting threads, without hidden or archived ones", () => {
    const hidden = thread("hidden", { status: "active", hidden: true });
    const activity = activityOf([waiting, running, failed, hidden, archived]);
    expect(activity.running.map((each) => each.id)).toEqual(["running"]);
    expect(activity.waiting.map((each) => each.id)).toEqual(["waiting"]);
  });

  it("says it in a few words", () => {
    expect(activityText({ running: 2, waiting: 1 })).toBe("2 agents running · 1 waiting");
    expect(activityText({ running: 1, waiting: 0 })).toBe("1 agent running");
    expect(activityText({ running: 0, waiting: 0 })).toBe("");
  });
});

describe("the activity mark", () => {
  it("counts those waiting before it says anyone is at work", () => {
    expect(activityMark({ running: 3, waiting: 2 })).toEqual({ kind: "waiting", count: 2 });
    expect(activityMark({ running: 3, waiting: 0 })).toEqual({ kind: "running" });
    expect(activityMark({ running: 0, waiting: 0 })).toBeNull();
  });
});

describe("a request to focus the search", () => {
  it("is new again after an old one is dropped, and dropping keeps the query", () => {
    listPrefs.openSearch();
    listPrefs.setQuery("csv");
    listPrefs.dropSearchFocus();
    expect(listPrefs.get().focusSearch).toBe(0);
    expect(listPrefs.get().query).toBe("csv");
    listPrefs.openSearch();
    expect(listPrefs.get().focusSearch).toBe(1);
    listPrefs.setQuery(null);
  });
});

describe("going through the list", () => {
  const list = Object.fromEntries(
    [
      thread("a", { cwd: "/one", created_at: 4, updated_at: 9 }),
      thread("b", { cwd: "/one", created_at: 3, pending_interactions: [{}] } as Partial<Thread>),
      thread("b1", { cwd: "/one", parent: "b", created_at: 5 }),
      thread("c", { cwd: "/two", created_at: 2, updated_at: 5, title: "Third" }),
      thread("d", { cwd: "/two", created_at: 1, pending_interactions: [{}] } as Partial<Thread>),
      thread("gone", { cwd: "/two", archived: true }),
      thread("secret", { cwd: "/two", hidden: true }),
    ].map((each) => [each.id, each]),
  );
  const state = {
    threads: list,
    projects: [],
    archivedShown: { all: false, groups: new Set<string>() },
    foldedGroups: new Set<string>(),
    collapsed: new Set<string>(),
    selected: "a",
  };
  const prefs = { pins: { threads: new Set<string>(), groups: new Set<string>() }, query: null };
  const ids = (change: Partial<typeof state> = {}, query: string | null = null) =>
    listedThreads({ ...state, ...change }, "threads", { ...prefs, query }).map((each) => each.id);

  it("has the threads the sidebar shows, in its order", () => {
    expect(ids()).toEqual(["a", "b", "b1", "c", "d"]);
    expect(ids({ collapsed: new Set(["b"]) })).toEqual(["a", "b", "c", "d"]);
    expect(ids({ foldedGroups: new Set(["folder:/one"]) })).toEqual(["a", "c", "d"]);
    expect(ids({ foldedGroups: new Set(["folder:/one"]), selected: "c" })).toEqual(["c", "d"]);
    expect(ids({}, "third")).toEqual(["c"]);
  });

  it("steps down and up to the edges", () => {
    const listed = listedThreads(state, "threads", prefs);
    expect(threadFrom(listed, "a", 1)?.id).toBe("b");
    expect(threadFrom(listed, "a", 3)?.id).toBe("c");
    expect(threadFrom(listed, "a", -1)?.id).toBe("a");
    expect(threadFrom(listed, "c", 9)?.id).toBe("d");
    expect(threadFrom(listed, null, 1)?.id).toBe("a");
    expect(threadFrom(listed, null, -1)?.id).toBe("d");
    expect(threadFrom([], "a", 1)).toBeUndefined();
  });

  it("goes round those that wait, listed or not", () => {
    const listed = listedThreads(state, "threads", prefs);
    const next = (selected: string | null, shown = listed) => nextWaiting(list, shown, selected)?.id;
    expect(next("a")).toBe("b");
    expect(next("b")).toBe("d");
    expect(next("c")).toBe("d");
    expect(next("d")).toBe("b");
    expect(next(null)).toBe("b");
    expect(next("d", listed.slice(0, 1))).toBe("b");
    expect(nextWaiting({}, [], null)).toBeUndefined();
  });
});
