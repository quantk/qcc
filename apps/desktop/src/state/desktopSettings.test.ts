import { describe, expect, it } from "vitest";

import type { DesktopCatalog } from "../api/protocol.gen";
import { catalogOf, dropLegacy, fittingLayout, readCache, readLegacy, reconcile, saveCache, withChanges } from "./desktopSettings";

function memoryStorage(entries: Record<string, string> = {}) {
  const values = new Map(Object.entries(entries));
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
    removeItem: (key: string) => void values.delete(key),
  };
}

const OLD = {
  "qcc.block-layout": JSON.stringify({ metrics: { slot: "sidebar", order: 0 }, "changes.panel": { slot: "views", order: 0 } }),
  "qcc.sidebar-width": "333",
  "qcc.side-panel": JSON.stringify({ open: false, tab: "files", width: 5000 }),
  "qcc.zoom": "1.25",
  "qcc.timeline-text": "1",
  "qcc.editor": "  zed {file} ",
  "qcc.show-example-plugins": "1",
  "qcc.files.showIgnored": "true",
  "qcc.composer.delivery": "steer",
  "qcc.agents-view": JSON.stringify({ archived: true, depth: "direct", sort: "started" }),
  "qcc.seen": "{}",
};

describe("settings an earlier version kept in local storage", () => {
  it("are read as settings, defaults and retired blocks left out", () => {
    expect(readLegacy(memoryStorage(OLD))).toEqual({
      layout: { metrics: { slot: "sidebar", order: 0 } },
      sidebar_width: 333,
      side_panel_width: 1000,
      zoom: 125,
      editor: "zed {file}",
      show_example_plugins: true,
      show_ignored_files: true,
      delivery: "steer",
      agents_archived: true,
      agents_depth: "direct",
    });
    expect(readLegacy(memoryStorage({ "qcc.zoom": "lots", "qcc.block-layout": "{ broken" }))).toEqual({});
    const throwing = {
      getItem: () => {
        throw new Error("denied");
      },
    };
    expect(readLegacy(throwing)).toEqual({});
  });

  it("are let go once moved, but the side panel keeps whether it is open", () => {
    const storage = memoryStorage(OLD);
    dropLegacy(storage);
    expect([...storage.values.keys()].sort()).toEqual(["qcc.seen", "qcc.side-panel"]);
    expect(JSON.parse(storage.values.get("qcc.side-panel")!)).toEqual({ open: false, tab: "files" });
  });
});

describe("meeting the daemon's settings", () => {
  it("takes old local values only where the daemon has none", () => {
    const daemon = { zoom: 150, layout: {} };
    const legacy = { zoom: 125, editor: "zed", layout: { metrics: { slot: "sidebar" as const, order: 0 } } };
    const { settings, push } = reconcile(daemon, {}, new Set(), legacy);
    expect(settings).toEqual({ zoom: 150, editor: "zed", layout: legacy.layout });
    expect(push).toBe(true);

    expect(reconcile({ zoom: 150 }, {}, new Set(), { zoom: 125 })).toEqual({ settings: { zoom: 150 }, push: false });
  });

  it("keeps a change made while the daemon was away, a reset to default included", () => {
    const { settings, push } = reconcile({ zoom: 150, editor: "vim" }, { zoom: 80 }, new Set(["zoom", "editor"] as const), {});
    expect(settings).toEqual({ zoom: 80 });
    expect(push).toBe(true);
  });

  it("forgets defaults: null, absent and an empty layout are the same", () => {
    expect(withChanges({ zoom: 120, layout: { a: { slot: null, order: 0 } } }, { zoom: null, layout: {} })).toEqual({});
  });

  it("drops places the daemon would refuse", () => {
    const catalog: DesktopCatalog = {
      blocks: [{ id: "files", title: "Files", scope: "thread", placement: { slot: "thread.panel", order: 0 } }],
    };
    const layout = { files: { slot: "sidebar" as const, order: 0 }, other: { slot: "sidebar" as const, order: 0 } };
    expect(fittingLayout(layout, catalog)).toEqual({ other: layout.other });
  });
});

describe("the local copy", () => {
  it("survives garbage and remembers what waits for the daemon", () => {
    const storage = memoryStorage();
    expect(readCache(storage)).toEqual({ settings: {}, pending: [] });
    saveCache(storage, { settings: { zoom: 110 }, pending: ["zoom"] });
    expect(readCache(storage)).toEqual({ settings: { zoom: 110 }, pending: ["zoom"] });
    storage.values.set("qcc.desktop-settings", JSON.stringify({ settings: 3, pending: ["bogus", "zoom"] }));
    expect(readCache(storage)).toEqual({ settings: {}, pending: ["zoom"] });
  });
});

describe("the catalog of blocks", () => {
  it("names plugins' blocks by their plugin and sorts by id", () => {
    const catalog = catalogOf([
      { id: "notes/board", title: "Board", scope: "app", placement: { slot: "views", order: 100 }, hint: "From the plugin notes" },
      { id: "files", title: "Files", scope: "thread", placement: { slot: "thread.panel", order: 0 } },
    ]);
    expect(catalog.blocks.map((block) => [block.id, block.plugin])).toEqual([
      ["files", undefined],
      ["notes/board", "notes"],
    ]);
  });
});
