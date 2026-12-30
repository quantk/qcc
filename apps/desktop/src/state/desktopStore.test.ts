import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Api, ApiError, type DaemonState, type Notification } from "../api/api";
import type { AgentListResult, DesktopSettings, Settings } from "../api/protocol.gen";
import { AppStore } from "./store";

function memoryStorage(entries: Record<string, string> = {}) {
  const values = new Map(Object.entries(entries));
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
    removeItem: (key: string) => void values.delete(key),
  };
}

/** A daemon that keeps desktop settings and answers the rest with nothing. */
function fakeDaemon(initial: DesktopSettings = {}) {
  let settings = initial;
  let notify: (notification: Notification) => void = () => {};
  let state: (state: DaemonState) => void = () => {};
  const calls: { method: string; params: unknown }[] = [];
  const answers: Record<string, () => unknown> = {
    "thread.watch": () => ({ threads: [] }),
    "thread.list_archived": () => ({ revision: "r", threads: [] }),
    "plugin.list": () => ({ plugins: [] }),
    "project.list": () => ({ projects: [] }),
    "settings.get": () => ({ settings: {}, programs: [] }),
    "agent.list": () => ({ agents: [] }),
    "skill.list": () => ({ skills: [] }),
    "automation.list": () => ({ automations: [] }),
    "provider.limits": () => ({ limits: [], errors: [] }),
    "secret.list": () => ({ backend: { kind: "file" }, secrets: [] }),
    "mcp.status": () => ({ servers: {} }),
    "desktop.get": () => ({ settings }),
    "desktop.publish": () => ({}),
    "provider.models": () => ({ models: [] }),
  };
  const api: Api = {
    call: (async (method: string, params: unknown) => {
      calls.push({ method, params });
      if (method === "desktop.set") {
        const next = (params as { settings: DesktopSettings }).settings;
        if (next.editor?.includes("\n")) throw new ApiError(-32602, "the editor command must be one line");
        settings = (params as { settings: DesktopSettings }).settings;
        return { settings };
      }
      const answer = answers[method];
      if (!answer) throw new Error(`unexpected ${method}`);
      return answer();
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
    calls,
    sets: () => calls.filter((call) => call.method === "desktop.set").map((call) => (call.params as { settings: DesktopSettings }).settings),
    connect: () => state({ status: "connected", socket: "/tmp/qccd.sock" }),
    disconnect: () => state({ status: "disconnected", error: "gone" }),
    agentsFound: (result: AgentListResult) =>
      notify({ method: "agents.updated", params: { subscription: 1, result } }),
    /** As the daemon tells watchers after `qcc mcp add` or `qcc settings`. */
    settingsElsewhere: (next: Settings) => {
      answers["settings.get"] = () => ({ settings: next, programs: [] });
      notify({ method: "settings.updated", params: { subscription: 1, result: { settings: next, programs: [], prereview_prompt: "", review_clones_dir: "" } } });
    },
    models: () => calls.filter((call) => call.method === "provider.models").length,
    /** As the daemon tells watchers after another client (the CLI) changed them. */
    changeElsewhere: (next: DesktopSettings) => {
      settings = next;
      notify({ method: "desktop.updated", params: { subscription: 1, settings: next } });
    },
  };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

let storage: ReturnType<typeof memoryStorage>;

beforeEach(() => {
  storage = memoryStorage();
  vi.stubGlobal("localStorage", storage);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("desktop settings kept by the daemon", () => {
  it("moves what an earlier version kept locally into an empty daemon, once", async () => {
    storage.values.set("qcc.block-layout", JSON.stringify({ metrics: { slot: "sidebar", order: 0 } }));
    storage.values.set("qcc.zoom", "1.25");
    storage.values.set("qcc.side-panel", JSON.stringify({ open: true, tab: "files", width: 400 }));
    const daemon = fakeDaemon({ editor: "vim" });
    const store = new AppStore(daemon.api, (run) => run());
    store.start();
    // Drawn from the old values before the daemon answers.
    expect(store.getState().blockLayout).toEqual({ metrics: { slot: "sidebar", order: 0 } });

    daemon.connect();
    await settle();
    expect(daemon.sets()).toEqual([
      { editor: "vim", layout: { metrics: { slot: "sidebar", order: 0 } }, side_panel_width: 400, zoom: 125 },
    ]);
    expect(storage.values.has("qcc.block-layout")).toBe(false);
    expect(storage.values.has("qcc.zoom")).toBe(false);
    expect(JSON.parse(storage.values.get("qcc.side-panel")!)).toEqual({ open: true, tab: "files" });
    expect(store.getState().sidePanel.width).toBe(400);

    // The next connection finds the daemon full and sends nothing back.
    daemon.disconnect();
    daemon.connect();
    await settle();
    expect(daemon.sets()).toHaveLength(1);
  });

  it("leaves the daemon's values when it has some", async () => {
    storage.values.set("qcc.zoom", "1.25");
    const daemon = fakeDaemon({ zoom: 80 });
    const store = new AppStore(daemon.api, (run) => run());
    store.start();
    daemon.connect();
    await settle();
    expect(daemon.sets()).toEqual([]);
    expect(store.getState().desktop).toEqual({ zoom: 80 });
    expect(storage.values.has("qcc.zoom")).toBe(false);
  });

  it("applies a change made elsewhere at once", async () => {
    const daemon = fakeDaemon();
    const store = new AppStore(daemon.api, (run) => run());
    store.start();
    daemon.connect();
    await settle();

    daemon.changeElsewhere({ layout: { metrics: { slot: "sidebar", order: 0 } }, sidebar_width: 400, show_example_plugins: true });
    const state = store.getState();
    expect(state.blockLayout).toEqual({ metrics: { slot: "sidebar", order: 0 } });
    expect(state.sidebarWidth).toBe(400);
    expect(state.showExamples).toBe(true);
    // Kept to draw the next start before the daemon answers.
    expect(JSON.parse(storage.values.get("qcc.desktop-settings")!).settings.sidebar_width).toBe(400);
  });

  it("sends a drag's width once, when it ends", async () => {
    const daemon = fakeDaemon();
    const store = new AppStore(daemon.api, (run) => run());
    store.start();
    daemon.connect();
    await settle();

    store.setSidebarWidth(300, false);
    store.setSidebarWidth(320, false);
    expect(store.getState().sidebarWidth).toBe(320);
    expect(daemon.sets()).toEqual([]);
    store.setSidebarWidth(330);
    await settle();
    expect(daemon.sets()).toEqual([{ sidebar_width: 330 }]);
  });

  it("collapses the sidebar for this window alone, and keeps the width chosen for it", async () => {
    const daemon = fakeDaemon({ sidebar_width: 320 });
    const store = new AppStore(daemon.api, (run) => run());
    store.start();
    daemon.connect();
    await settle();

    store.toggleSidebar();
    expect(store.getState().sidebarCollapsed).toBe(true);
    expect(store.getState().sidebarWidth).toBe(320);
    expect(daemon.sets()).toEqual([]);
    // The next start of the window finds it as it was left.
    expect(new AppStore(daemon.api, (run) => run()).getState().sidebarCollapsed).toBe(true);

    store.toggleSidebar();
    expect(store.getState().sidebarCollapsed).toBe(false);
    expect(new AppStore(daemon.api, (run) => run()).getState().sidebarCollapsed).toBe(false);
  });

  it("keeps a change made while the daemon is away and sends it when it is back", async () => {
    storage.values.set("qcc.desktop-settings", JSON.stringify({ settings: { zoom: 150 }, pending: [] }));
    const daemon = fakeDaemon({ zoom: 150, editor: "vim" });
    const store = new AppStore(daemon.api, (run) => run());
    store.start();
    expect(store.getState().desktop).toEqual({ zoom: 150 });
    store.setDesktop({ delivery: "steer", zoom: null });
    expect(store.getState().desktop).toEqual({ delivery: "steer" });
    expect(daemon.sets()).toEqual([]);

    daemon.connect();
    await settle();
    expect(daemon.sets()).toEqual([{ delivery: "steer", editor: "vim" }]);
    expect(store.getState().desktop).toEqual({ delivery: "steer", editor: "vim" });
  });

  it("publishes the app's blocks before the daemon checks places against them", async () => {
    const daemon = fakeDaemon();
    const store = new AppStore(daemon.api, (run) => run());
    store.start();
    store.publishBlocks([{ id: "files", title: "Files", scope: "thread", placement: { slot: "thread.panel", order: 0 } }]);
    daemon.connect();
    await settle();
    const methods = daemon.calls.map((call) => call.method);
    expect(methods.indexOf("desktop.publish")).toBeLessThan(methods.indexOf("desktop.get"));
  });

  it("lets the daemon's settings stand when it refuses what this window had", async () => {
    storage.values.set("qcc.editor", "zed\n--wait");
    const daemon = fakeDaemon({ zoom: 80 });
    const store = new AppStore(daemon.api, (run) => run());
    store.start();
    daemon.connect();
    await settle();
    expect(store.getState().desktop).toEqual({ zoom: 80 });
    expect(store.getState().error).toContain("one line");

    // And it still follows changes and sends its own.
    store.setDesktop({ zoom: 90 });
    await settle();
    expect(daemon.sets().at(-1)).toEqual({ zoom: 90 });
  });
});

describe("agents as the daemon finds them", () => {
  it("are read on connecting, on demand and when the daemon tells of them", async () => {
    const daemon = fakeDaemon();
    const store = new AppStore(daemon.api, (run) => run());
    store.start();
    expect(store.getState().agents).toBeNull();
    daemon.connect();
    await settle();
    expect(store.getState().agents).toEqual({ agents: [] });

    const asked = () => daemon.calls.filter((call) => call.method === "agent.list").length;
    await store.reloadAgents();
    expect(asked()).toBe(2);

    daemon.agentsFound({ agents: [], default_provider: "codex" });
    expect(store.getState().agents?.default_provider).toBe("codex");
  });
});

describe("the daemon's settings changed by another client", () => {
  async function connected() {
    const daemon = fakeDaemon();
    const store = new AppStore(daemon.api, (run) => run());
    store.start();
    daemon.connect();
    await settle();
    return { daemon, store };
  }

  it("shows a server added, turned off and removed from the CLI", async () => {
    const { daemon, store } = await connected();
    const docs = { transport: { type: "stdio", command: "docs-mcp" } } as const;

    daemon.settingsElsewhere({ mcp_servers: { docs } });
    expect(store.getState().settings?.settings.mcp_servers).toEqual({ docs });
    daemon.settingsElsewhere({ mcp_servers: { docs: { ...docs, disabled: true } } });
    expect(store.getState().settings?.settings.mcp_servers?.docs?.disabled).toBe(true);
    daemon.settingsElsewhere({});
    expect(store.getState().settings?.settings.mcp_servers).toBeUndefined();
  });

  it("asks for the models again only when the agents' programs or settings changed", async () => {
    const { daemon, store } = await connected();
    await store.loadModels("echo");
    expect(daemon.models()).toBe(1);

    daemon.settingsElsewhere({ default_provider: "echo" });
    expect(daemon.models()).toBe(1);
    daemon.settingsElsewhere({ default_provider: "echo", programs: { claude: "/opt/claude" } });
    await settle();
    expect(daemon.models()).toBe(2);
    expect(store.getState().models.echo).toBeDefined();
  });
});
