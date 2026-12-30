// The threads arrive in two answers: the live ones first, then the archived ones cut down.
// These are the ways the second can fall out of step with what the window already holds.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Api, ApiError, type DaemonState, type Notification, codes } from "../api/api";
import type { Thread } from "../api/protocol.gen";
import { AppStore } from "./store";

function thread(id: string, extra: Partial<Thread> = {}): Thread {
  return { id, provider: "echo", cwd: "/work", status: "idle", created_at: 1, updated_at: 1, last_seq: 1, ...extra } as Thread;
}

/** As `thread.get` and `thread.updated` give an archived thread, and as the listing cuts it. */
const whole = (id: string, extra: Partial<Thread> = {}) =>
  thread(id, { archived: true, usage: { context_used: 7 } as Thread["usage"], ...extra });
const short = (id: string, extra: Partial<Thread> = {}) => thread(id, { archived: true, ...extra });

type Call = { method: string; params: Record<string, unknown> };

function fakeDaemon() {
  let notify: (notification: Notification) => void = () => {};
  let state: (state: DaemonState) => void = () => {};
  const calls: Call[] = [];
  const held = new Map<string, { resolve: (value: unknown) => void; reject: (error: unknown) => void }[]>();
  const gated = new Set<string>();
  const data = {
    live: [] as Thread[],
    archived: [] as Thread[],
    revision: "r1",
    whole: new Map<string, Thread>(),
  };
  const answers: Record<string, (params: Record<string, unknown>) => unknown> = {
    "thread.watch": () => ({ threads: data.live }),
    "thread.list_archived": ({ have }) =>
      have === data.revision ? { revision: data.revision } : { revision: data.revision, threads: data.archived },
    "thread.get": ({ thread_id }) => ({ thread: data.whole.get(thread_id as string) }),
    "thread.events": () => ({ events: [] }),
    "thread.unsubscribe": () => ({}),
    "plugin.list": () => ({ plugins: [] }),
    "project.list": () => ({ projects: [] }),
    "settings.get": () => ({ settings: {}, programs: [] }),
    "agent.list": () => ({ agents: [] }),
    "skill.list": () => ({ skills: [] }),
    "automation.list": () => ({ automations: [] }),
    "provider.limits": () => ({ limits: [], errors: [] }),
    "secret.list": () => ({ backend: { kind: "file" }, secrets: [] }),
    "mcp.status": () => ({ servers: {} }),
    "desktop.get": () => ({ settings: {} }),
    "desktop.set": () => ({ settings: {} }),
    "desktop.publish": () => ({}),
  };
  const api: Api = {
    call: (async (method: string, params: Record<string, unknown>) => {
      calls.push({ method, params });
      const answer = answers[method];
      if (!answer) throw new Error(`unexpected ${method}`);
      // What the daemon would say is fixed when it is asked, however late it arrives.
      const value = answer(params);
      if (!gated.has(method)) return value;
      return new Promise<unknown>((resolve, reject) => {
        const waiting = held.get(method) ?? [];
        held.set(method, [...waiting, { resolve: () => resolve(value), reject }]);
      });
    }) as Api["call"],
    onNotification: (handler) => {
      notify = handler;
      return () => {};
    },
    onDaemonState: (handler) => {
      state = handler;
      return () => {};
    },
    daemonState: () => new Promise(() => {}),
  };
  return {
    api,
    data,
    /** Answers of `method` wait for `answer`. */
    gate: (method: string) => gated.add(method),
    answer: (method: string) => held.get(method)?.shift()?.resolve(undefined),
    drop: (method: string) => held.get(method)?.shift()?.reject(new ApiError(codes.notConnected, "gone")),
    asked: (method: string) => calls.filter((call) => call.method === method).map((call) => call.params),
    connect: () => state({ status: "connected", socket: "/tmp/qccd.sock" }),
    disconnect: () => state({ status: "disconnected", error: "gone" }),
    /** `thread.updated`, to the latest subscription. */
    updated: (next: Thread) => {
      const watch = calls.findLast((call) => call.method === "thread.watch")!.params.subscription as number;
      notify({ method: "thread.updated", params: { subscription: watch, thread: next } });
    },
  };
}

/** The answers, and the archive asked for after them. */
async function settle() {
  for (let turn = 0; turn < 3; turn++) await new Promise((resolve) => setTimeout(resolve, 0));
}

function started(daemon: ReturnType<typeof fakeDaemon>): AppStore {
  const store = new AppStore(daemon.api, (run) => run());
  store.start();
  return store;
}

beforeEach(() => {
  const values = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
    removeItem: (key: string) => void values.delete(key),
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("the archived threads, listed after the others", () => {
  it("asks for them once the others are in, and says so until then", async () => {
    const daemon = fakeDaemon();
    daemon.data.live = [thread("live")];
    daemon.data.archived = [short("old")];
    daemon.gate("thread.list_archived");
    const store = started(daemon);
    daemon.connect();
    await settle();
    expect(Object.keys(store.getState().threads)).toEqual(["live"]);
    expect(store.getState().archivePending).toBe(true);
    expect(daemon.asked("thread.list_archived")).toEqual([{ have: null }]);

    daemon.answer("thread.list_archived");
    await settle();
    expect(Object.keys(store.getState().threads).sort()).toEqual(["live", "old"]);
    expect(store.getState().archivePending).toBe(false);
  });

  it("keeps a whole projection that a cut down one is no newer than", async () => {
    const daemon = fakeDaemon();
    // An archived ancestor of a live thread comes whole with the first listing.
    daemon.data.live = [whole("parent"), thread("child", { parent: "parent" })];
    daemon.data.archived = [short("parent")];
    const store = started(daemon);
    daemon.connect();
    await settle();
    expect(store.getState().threads.parent?.usage).toEqual({ context_used: 7 });
  });

  it("keeps what an update said while the listing was on its way", async () => {
    const daemon = fakeDaemon();
    daemon.data.live = [thread("leaving", { last_seq: 1 })];
    daemon.data.archived = [short("leaving", { last_seq: 4, title: "as listed" })];
    daemon.gate("thread.list_archived");
    const store = started(daemon);
    daemon.connect();
    await settle();

    // Archived between the two answers, and renamed after the second was made.
    daemon.updated(whole("leaving", { last_seq: 6, title: "renamed" }));
    daemon.answer("thread.list_archived");
    await settle();
    expect(store.getState().threads.leaving).toMatchObject({ archived: true, title: "renamed", usage: { context_used: 7 } });
  });

  it("reads an archived thread whole when it is opened, and only then", async () => {
    const daemon = fakeDaemon();
    daemon.data.live = [thread("live")];
    daemon.data.archived = [short("old"), short("older")];
    daemon.data.whole.set("old", whole("old"));
    const store = started(daemon);
    daemon.connect();
    await settle();
    expect(daemon.asked("thread.get")).toEqual([]);

    store.select("old");
    await settle();
    expect(daemon.asked("thread.get")).toEqual([{ thread_id: "old" }]);
    expect(store.getState().threads.old?.usage).toEqual({ context_used: 7 });

    store.select("live");
    store.select("old");
    await settle();
    expect(daemon.asked("thread.get")).toHaveLength(1);
  });

  it("reads a thread opened before the connection, which the first listing leaves out", async () => {
    const daemon = fakeDaemon();
    daemon.data.archived = [short("linked", { parent: "root" }), short("root")];
    daemon.data.whole.set("linked", whole("linked", { parent: "root" }));
    daemon.gate("thread.list_archived");
    const store = started(daemon);
    // As the link of a notification does.
    store.select("linked");
    store.toggleCollapsed("root");
    daemon.connect();
    await settle();
    expect(store.getState().threads.linked?.usage).toEqual({ context_used: 7 });

    daemon.answer("thread.list_archived");
    await settle();
    expect(store.getState().threads.linked?.usage).toEqual({ context_used: 7 });
    // Its parents are known now, so its family unfolds.
    expect([...store.getState().collapsed]).toEqual([]);
  });

  it("asks again after a connection lost before they came, and drops what arrives late", async () => {
    const daemon = fakeDaemon();
    daemon.data.archived = [short("old", { title: "first" })];
    daemon.gate("thread.list_archived");
    const store = started(daemon);
    daemon.connect();
    await settle();

    daemon.disconnect();
    daemon.data.archived = [short("old", { title: "second" })];
    daemon.data.revision = "r2";
    daemon.connect();
    await settle();
    expect(daemon.asked("thread.list_archived")).toEqual([{ have: null }, { have: null }]);
    // The answer to the lost connection comes after all.
    daemon.answer("thread.list_archived");
    await settle();
    expect(store.getState().threads).toEqual({});
    expect(store.getState().archivePending).toBe(true);

    daemon.answer("thread.list_archived");
    await settle();
    expect(store.getState().threads.old?.title).toBe("second");
    expect(store.getState().archivePending).toBe(false);
    expect(store.getState().error).toBeNull();
  });

  it("says nothing of a request that fails with the connection", async () => {
    const daemon = fakeDaemon();
    daemon.gate("thread.list_archived");
    const store = started(daemon);
    daemon.connect();
    await settle();
    daemon.disconnect();
    daemon.drop("thread.list_archived");
    await settle();
    expect(store.getState().error).toBeNull();
    expect(store.getState().archivePending).toBe(true);
  });

  it("does not wait for them again, nor take them again unchanged, after reconnecting", async () => {
    const daemon = fakeDaemon();
    daemon.data.live = [thread("live")];
    daemon.data.archived = [short("old")];
    const store = started(daemon);
    daemon.connect();
    await settle();
    const kept = store.getState().threads.old;

    daemon.disconnect();
    daemon.gate("thread.list_archived");
    daemon.connect();
    await settle();
    expect(store.getState().archivePending).toBe(false);
    expect(store.getState().threads.old).toBe(kept);
    expect(daemon.asked("thread.list_archived").at(-1)).toEqual({ have: "r1" });
    daemon.answer("thread.list_archived");
    await settle();
    expect(store.getState().threads.old).toBe(kept);
  });

  it("takes what changed while it was away, and reads the open thread whole again", async () => {
    const daemon = fakeDaemon();
    daemon.data.live = [thread("leaving")];
    daemon.data.archived = [short("open")];
    daemon.data.whole.set("open", whole("open"));
    const store = started(daemon);
    daemon.connect();
    await settle();
    store.select("open");
    await settle();

    daemon.disconnect();
    daemon.data.live = [];
    daemon.data.archived = [short("open", { last_seq: 3 }), short("leaving", { last_seq: 3 })];
    daemon.data.revision = "r2";
    daemon.data.whole.set("open", whole("open", { last_seq: 3, title: "renamed" }));
    daemon.connect();
    await settle();
    expect(store.getState().threads.leaving?.archived).toBe(true);
    expect(store.getState().threads.open).toMatchObject({ title: "renamed", usage: { context_used: 7 } });
  });

  it("leaves the tabs opened on an archived thread while the rest were on their way", async () => {
    const daemon = fakeDaemon();
    daemon.data.archived = [short("old")];
    daemon.data.whole.set("old", whole("old"));
    daemon.gate("thread.list_archived");
    const store = started(daemon);
    daemon.connect();
    await settle();
    store.select("old");
    await settle();
    store.addTab("old", { kind: "file", key: "a", params: {} });
    daemon.answer("thread.list_archived");
    await settle();
    expect(store.getState().threadTabs.old?.open).toHaveLength(1);
  });

  it("forgets nothing that is kept of threads before all of them are known", async () => {
    localStorage.setItem("qcc.archived-groups", JSON.stringify(["folder:/put-away"]));
    localStorage.setItem("qcc.collapsed-groups", JSON.stringify(["folder:/put-away"]));
    localStorage.setItem("qcc.collapsed-families", JSON.stringify(["old"]));
    const daemon = fakeDaemon();
    daemon.data.live = [thread("live")];
    daemon.data.archived = [short("old", { cwd: "/put-away" })];
    daemon.gate("thread.list_archived");
    const store = started(daemon);
    daemon.connect();
    await settle();
    store.foldGroups(["folder:/work"], true);
    store.toggleArchivedInGroup("folder:/work");
    store.toggleCollapsed("live");
    expect(store.getState().foldedGroups.has("folder:/put-away")).toBe(true);
    expect(store.getState().archivedShown.groups.has("folder:/put-away")).toBe(true);
    expect(store.getState().collapsed.has("old")).toBe(true);

    daemon.answer("thread.list_archived");
    await settle();
    store.foldGroups(["folder:/gone"], true);
    expect([...store.getState().foldedGroups].sort()).toEqual(["folder:/put-away", "folder:/work"]);
  });
});
