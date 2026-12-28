// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import type { Settings } from "../../api/protocol.gen";
import { type AppStore, provideStore } from "../../state/store";
import { selectSettingsTab } from "./tabs";
import { SettingsView } from "./SettingsView";

const settings: Settings = { providers: { echo: { env: { A: "1" } } } };
const state = {
  settings: { settings, programs: [], paths: {} },
  allPlugins: [{ id: "echo", name: "Echo", providers: [{ id: "echo", name: "Echo", capabilities: {} }], environments: [], commands: [], permissions: {}, settings: [] }],
  showExamples: true,
  agents: { agents: [] },
  models: {},
};
const saveSettings = vi.fn(async (_: Settings) => true);
let unmount: (() => void) | null = null;

beforeAll(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  window.matchMedia = ((query: string) => ({
    matches: false,
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  })) as unknown as typeof window.matchMedia;
  provideStore({
    subscribe: () => () => {},
    getState: () => state,
    saveSettings,
    loadModels: async () => {},
    reloadAgents: async () => {},
    reloadSettings: async () => {},
  } as unknown as AppStore);
});

afterEach(() => unmount?.());

describe("an agent's variables on the settings screen", () => {
  it("are not saved while a name is used twice, and lose no value then", async () => {
    const page = document.createElement("div");
    document.body.append(page);
    const root = createRoot(page);
    unmount = () => act(() => root.unmount());
    selectSettingsTab("agents");
    act(() => root.render(createElement(SettingsView)));

    const button = (label: string) =>
      [...page.querySelectorAll("button")].find((button) => button.textContent?.trim() === label);
    const click = (element: HTMLElement | undefined) => {
      if (!element) throw new Error("nothing to click");
      act(() => element.click());
    };
    const type = (label: string, index: number, text: string) => {
      const input = page.querySelectorAll<HTMLInputElement>(`input[aria-label="${label}"]`)[index];
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set;
      act(() => {
        setter?.call(input, text);
        input?.dispatchEvent(new Event("input", { bubbles: true }));
      });
    };
    click([...page.querySelectorAll("button")].find((button) => button.textContent?.includes("1 variable")));
    click(button("Add variable"));
    type("Name", 1, "A");
    type("Value", 1, "2");
    expect(button("Save")?.disabled).toBe(true);
    expect(page.textContent).toContain("Echo: A is named twice");

    type("Name", 1, "B");
    await act(async () => button("Save")?.click());
    expect(saveSettings).toHaveBeenCalledWith({ providers: { echo: { env: { A: "1", B: "2" } } } });
  });
});
