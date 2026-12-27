import { afterEach, expect, it, vi } from "vitest";

import { UiRegistry } from "../../ui/registry";

const platform = vi.hoisted(() => ({ native: false }));
vi.mock("../../api/platform", () => platform);
vi.mock("../../api/browser", () => ({
  browser: {
    setShortcuts: () => Promise.resolve(),
    keepServers: () => Promise.resolve(),
    onPage: () => () => {},
    onKey: () => () => {},
    onOpen: () => () => {},
    onGone: () => () => {},
    serve: () => () => {},
    onAgent: () => () => {},
    agents: () => Promise.resolve([]),
  },
  pageOf: () => ({}),
  profiles: { get: () => new Promise(() => {}), onChange: () => () => {} },
}));

async function activated(native: boolean): Promise<UiRegistry> {
  platform.native = native;
  vi.resetModules();
  vi.stubGlobal("window", new EventTarget());
  const { AppStore, provideStore } = await import("../../state/store");
  const api = { call: () => new Promise(() => {}), onNotification: () => () => {}, onDaemonState: () => () => {}, daemonState: () => new Promise(() => {}) };
  provideStore(new AppStore(api as never, (run) => run()));
  const { browserModule } = await import("./index");
  const ui = new UiRegistry();
  ui.activate(browserModule);
  return ui;
}

afterEach(() => {
  vi.resetModules();
  vi.unstubAllGlobals();
});

it("adds nothing in another browser, where links work as they do", async () => {
  const { blocks, layers, linkTargets, badges, settingsSections, fileActions } = (await activated(false)).getSnapshot();
  expect([...blocks, ...layers, ...linkTargets, ...badges, ...settingsSections, ...fileActions]).toEqual([]);
});

it("takes links to this computer in the app's window, and no others", async () => {
  const { blocks, layers, linkTargets } = (await activated(true)).getSnapshot();
  expect(blocks.map((block) => block.placement.slot)).toEqual(["thread.panel", "thread.dock"]);
  expect(layers).toHaveLength(1);
  const { takes } = linkTargets[0]!;
  expect(["http://localhost:5173/a", "https://example.com/", "http://192.168.1.2/"].filter(takes)).toEqual(["http://localhost:5173/a"]);
});
