import { describe, expect, it } from "vitest";

import type { Api } from "../api/api";
import type { Item, Thread } from "../api/protocol.gen";
import { AppStore, provideStore } from "../state/store";
import { UiRegistry, blockApplies, itemKey, matchesShortcut, windowShortcuts } from "./registry";

const Nothing = () => null;

describe("UiRegistry", () => {
  it("offers blocks and removes a module's contributions as a whole", () => {
    const ui = new UiRegistry();
    ui.activate({
      id: "a",
      activate(ui) {
        ui.block({ id: "late", title: "Late", scope: "thread", placement: { slot: "thread.tabs", order: 10 }, render: Nothing });
        ui.command({ id: "a.run", title: "Run", run: () => {} });
      },
    });
    ui.activate({
      id: "b",
      activate: (ui) => void ui.block({ id: "early", title: "Early", scope: "app", placement: { slot: "views", order: 0 }, render: Nothing }),
    });
    expect(ui.getSnapshot().blocks.map((block) => block.id)).toEqual(["late", "early"]);

    ui.deactivate("a");
    expect(ui.getSnapshot().blocks.map((block) => block.id)).toEqual(["early"]);
    expect(ui.getSnapshot().commands).toEqual([]);
    expect(ui.activeModules()).toEqual(["b"]);
  });

  it("orders the sidebar's foot and takes its items out with their module", () => {
    const ui = new UiRegistry();
    ui.activate({ id: "a", activate: (ui) => void ui.sidebarFootItem({ id: "late", order: 50, render: Nothing }) });
    ui.activate({ id: "b", activate: (ui) => void ui.sidebarFootItem({ id: "early", order: 10, render: Nothing }) });
    expect(ui.getSnapshot().sidebarFoot.map((item) => item.id)).toEqual(["early", "late"]);
    ui.deactivate("b");
    expect(ui.getSnapshot().sidebarFoot.map((item) => item.id)).toEqual(["late"]);
  });

  it("gives a thread the first screen that is for it, and none once its module is gone", () => {
    const ui = new UiRegistry();
    const when = (thread: Thread) => Boolean(thread.review);
    ui.activate({ id: "a", activate: (ui) => void ui.threadScreen({ id: "late", order: 50, when, render: Nothing }) });
    ui.activate({ id: "b", activate: (ui) => void ui.threadScreen({ id: "early", order: 10, when, render: Nothing }) });
    expect(ui.getSnapshot().screens.map((screen) => screen.id)).toEqual(["early", "late"]);
    ui.deactivate("b");
    expect(ui.getSnapshot().screens.map((screen) => screen.id)).toEqual(["late"]);
  });

  it("orders the rail's buttons and takes them out with their module", () => {
    const ui = new UiRegistry();
    ui.activate({ id: "a", activate: (ui) => void ui.railItem({ id: "late", order: 50, render: Nothing }) });
    ui.activate({ id: "b", activate: (ui) => void ui.railItem({ id: "early", order: 10, render: Nothing }) });
    expect(ui.getSnapshot().rail.map((item) => item.id)).toEqual(["early", "late"]);
    ui.deactivate("b");
    expect(ui.getSnapshot().rail.map((item) => item.id)).toEqual(["late"]);
  });

  it("orders project sections and takes them out with their module", () => {
    const ui = new UiRegistry();
    ui.activate({ id: "a", activate: (ui) => void ui.projectSection({ id: "late", order: 50, title: "Late", render: Nothing }) });
    ui.activate({ id: "b", activate: (ui) => void ui.projectSection({ id: "early", order: 10, title: "Early", render: Nothing }) });
    expect(ui.getSnapshot().projectSections.map((section) => section.id)).toEqual(["early", "late"]);
    ui.deactivate("b");
    expect(ui.getSnapshot().projectSections.map((section) => section.id)).toEqual(["late"]);
  });

  it("replaces what a module registered when it is activated again", () => {
    const ui = new UiRegistry();
    const module = (title: string) => ({
      id: "m",
      activate: (ui: UiRegistry) =>
        void ui.block({ id: "tab", title, scope: "thread", placement: { slot: "thread.tabs", order: 0 }, render: Nothing }),
    });
    ui.activate(module("one"));
    ui.activate(module("two"));
    expect(ui.getSnapshot().blocks.map((block) => block.title)).toEqual(["two"]);
  });

  it("asks a thread's block whether it applies, and shows a block that needs nothing anywhere", () => {
    const context = { thread: { provider: "echo" } as Thread, timeline: undefined, provider: undefined, parent: undefined, children: [] };
    const placement = { slot: "thread.tabs", order: 0 } as const;
    const never = { id: "n", title: "N", scope: "thread", placement, when: () => false, render: Nothing } as const;
    const always = { id: "a", title: "A", scope: "app", placement, render: Nothing } as const;
    expect(blockApplies(never, context)).toBe(false);
    expect(blockApplies(always, context)).toBe(true);
  });

  it("lets a later renderer take over an item kind and gives it back", () => {
    const ui = new UiRegistry();
    const Core = () => null;
    const Custom = () => null;
    ui.itemRenderer("command", Core);
    const remove = ui.itemRenderer("command", Custom);
    expect(ui.getSnapshot().items.get("command")).toBe(Custom);
    remove();
    expect(ui.getSnapshot().items.get("command")).toBe(Core);
  });

  it("keys plugin items by their kind", () => {
    const item: Item = { id: "i", status: "completed", type: "extension", kind: "notes/card", payload: null };
    expect(itemKey(item)).toBe("extension:notes/card");
    expect(itemKey({ id: "i", status: "completed", type: "fileRead", path: "a" })).toBe("fileRead");
  });

  it("matches shortcuts exactly", () => {
    const event = (init: Partial<KeyboardEvent>) => ({ ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...init }) as KeyboardEvent;
    expect(matchesShortcut(event({ key: "n", ctrlKey: true }), "Ctrl+N")).toBe(true);
    expect(matchesShortcut(event({ key: "N", metaKey: true }), "Ctrl+N")).toBe(true);
    expect(matchesShortcut(event({ key: "n", ctrlKey: true, shiftKey: true }), "Ctrl+N")).toBe(false);
    expect(matchesShortcut(event({ key: "n" }), "Ctrl+N")).toBe(false);
    expect(matchesShortcut(event({ key: "=", ctrlKey: true }), "Ctrl+Plus")).toBe(true);
    expect(matchesShortcut(event({ key: "+", ctrlKey: true, shiftKey: true }), "Ctrl+Plus")).toBe(true);
    expect(matchesShortcut(event({ key: "-", ctrlKey: true }), "Ctrl+Minus")).toBe(true);
    expect(matchesShortcut(event({ key: "-" }), "Ctrl+Minus")).toBe(false);
    expect(matchesShortcut(event({ key: "т", code: "KeyN", ctrlKey: true }), "Ctrl+N")).toBe(true);
  });
});

it("orders the keys of the keyboard mode and takes them out with their module", () => {
  const ui = new UiRegistry();
  ui.activate({
    id: "a",
    activate(ui) {
      ui.modeKey({ id: "down", keys: ["j"], title: "Down", context: "list", order: 2, run: () => {} });
      ui.modeKey({ id: "up", keys: ["k"], title: "Up", context: "list", order: 1, run: () => {} });
    },
  });
  expect(ui.getSnapshot().modeKeys.map((key) => key.id)).toEqual(["up", "down"]);
  ui.deactivate("a");
  expect(ui.getSnapshot().modeKeys).toEqual([]);
});

it("orders the lines at the bottom of the window and takes them out with their module", () => {
  const ui = new UiRegistry();
  ui.activate({ id: "a", activate: (ui) => void ui.statusLine({ id: "late", order: 50, render: Nothing }) });
  ui.activate({ id: "b", activate: (ui) => void ui.statusLine({ id: "early", order: 10, render: Nothing }) });
  expect(ui.getSnapshot().statusLines.map((line) => line.id)).toEqual(["early", "late"]);
  ui.deactivate("a");
  ui.deactivate("b");
  expect(ui.getSnapshot().statusLines).toEqual([]);
});

describe("thread menu", () => {
  it("keeps entries in order and lets a module take its own out", () => {
    const registry = new UiRegistry();
    registry.activate({
      id: "a",
      activate(ui) {
        ui.threadMenuItem({ id: "archive", title: "Archive", order: 60, run: () => {} });
        ui.threadMenuItem({ id: "open", title: "Open", order: 0, run: () => {} });
      },
    });
    registry.activate({
      id: "b",
      activate(ui) {
        ui.threadMenuItem({ id: "move", title: "Move", order: 20, run: () => {} });
      },
    });
    expect(registry.getSnapshot().menu.map((item) => item.id)).toEqual(["open", "move", "archive"]);
    registry.deactivate("b");
    expect(registry.getSnapshot().menu.map((item) => item.id)).toEqual(["open", "archive"]);
  });
});

describe("group actions", () => {
  it("keeps the buttons of sidebar groups in order and takes them out with their module", () => {
    const registry = new UiRegistry();
    const action = (id: string, order: number) => ({ id, order, label: () => id, title: id, icon: Nothing, run: () => {} });
    registry.activate({ id: "a", activate: (ui) => void ui.groupAction(action("edit", 20)) });
    registry.activate({ id: "b", activate: (ui) => void ui.groupAction(action("new", 10)) });
    expect(registry.getSnapshot().groupActions.map((item) => item.id)).toEqual(["new", "edit"]);
    registry.deactivate("b");
    expect(registry.getSnapshot().groupActions.map((item) => item.id)).toEqual(["edit"]);
  });

  it("opens tabs of a registered kind in a thread, one per key", () => {
    const api: Api = {
      call: (() => new Promise(() => {})) as Api["call"],
      onNotification: () => () => {},
      onDaemonState: () => () => {},
      daemonState: () => new Promise(() => {}),
    };
    const app = new AppStore(api, (run) => run());
    provideStore(app);
    const ui = new UiRegistry();
    expect(ui.openTab("t1", { kind: "file", params: { path: "a.rs" } })).toBe(false);

    ui.activate({
      id: "files",
      activate: (ui) =>
        void ui.tabKind<{ path: string; line?: number }>({
          kind: "file",
          key: (params) => params.path,
          title: (params) => params.path,
          render: Nothing,
        }),
    });
    expect(ui.hasTabKind("file")).toBe(true);
    expect(ui.openTab("t1", { kind: "file", params: { path: "a.rs" } })).toBe(true);
    expect(ui.openTab("t1", { kind: "file", params: { path: "a.rs", line: 4 } })).toBe(true);
    expect(ui.openTab("t1", { kind: "file", params: { path: "b.rs" } })).toBe(true);
    const tabs = app.getState().threadTabs.t1;
    expect(tabs?.open.map((tab) => tab.params)).toEqual([{ path: "a.rs", line: 4 }, { path: "b.rs" }]);
    expect(app.getState().selected).toBe("t1");

    ui.deactivate("files");
    expect(ui.hasTabKind("file")).toBe(false);
    app.dropUnknownTabKinds(ui.hasTabKind);
    expect(app.getState().threadTabs.t1).toBeUndefined();
  });
});

describe("what a module adds to the window", () => {
  it("draws layers and tries link targets in order, and takes them out with the module", () => {
    const ui = new UiRegistry();
    const target = (id: string, order: number) => ({ id, order, title: id, takes: () => true, open: () => {} });
    ui.activate({
      id: "a",
      activate(ui) {
        ui.layer({ id: "over", order: 20, render: Nothing });
        ui.layer({ id: "under", order: 10, render: Nothing });
        ui.linkTarget(target("second", 2));
        ui.linkTarget(target("first", 1));
      },
    });
    expect(ui.getSnapshot().layers.map((layer) => layer.id)).toEqual(["under", "over"]);
    expect(ui.getSnapshot().linkTargets.map((each) => each.id)).toEqual(["first", "second"]);
    ui.deactivate("a");
    expect([...ui.getSnapshot().layers, ...ui.getSnapshot().linkTargets]).toEqual([]);
  });

  it("knows every key the window acts on", () => {
    const ui = new UiRegistry();
    ui.command({ id: "a.run", title: "Run", shortcut: "Ctrl+B", run: () => {} });
    ui.command({ id: "a.quiet", title: "Quiet", run: () => {} });
    const stop = ui.listensFor("Ctrl+K");
    ui.listensFor("Ctrl+B");
    expect(windowShortcuts(ui.getSnapshot()).sort()).toEqual(["Ctrl+B", "Ctrl+K"]);
    stop();
    expect(windowShortcuts(ui.getSnapshot())).toEqual(["Ctrl+B"]);
  });
});
