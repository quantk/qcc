// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import type { Terminal } from "../../api/protocol.gen";
import { listenComposerFocus } from "../../state/composerInput";
import { keyMode } from "../../state/keyMode";
import { scrollsItself } from "../../state/scrollers";
import { type AppStore, provideStore } from "../../state/store";
import { UiRegistry } from "../../ui/registry";
import { enterZone, toNormal } from "../vim/dom";
import { registerKeys } from "../vim/keys";
import { listenToKeys } from "../vim/listener";
import { drawn, startTerminals } from "./live";
import { registerTerminalKeys } from "./modeKeys";

let undo: (() => void)[] = [];
let notify: (notification: unknown) => void;
const scrolled = vi.fn();
const element = (id: string) => document.getElementById(id)!;
const focused = () => document.activeElement?.id;

function press(key: string, code = "", shiftKey = false): void {
  document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, code, shiftKey, bubbles: true, cancelable: true }));
}

function tell(exited: boolean): void {
  const terminal = { id: "one", thread_id: "t", ...(exited && { exited: { code: 0 } }) } as unknown as Terminal;
  notify({ method: "terminal.updated", params: { terminal } });
}

beforeEach(() => {
  scrolled.mockClear();
  document.body.innerHTML = `
    <main data-zone="main" id="main"><textarea id="composer"></textarea></main>
    <aside data-zone="panel" id="panel"><button id="button"></button><div id="host"><textarea id="terminal"></textarea></div></aside>`;
  window.matchMedia = (() => ({ matches: false, addEventListener() {}, removeEventListener() {} })) as unknown as typeof window.matchMedia;
  const state = { selected: "t", expanded: {}, threadTabs: {}, daemon: { status: "starting" } };
  provideStore({
    getState: () => state,
    subscribe: () => () => {},
    onTabsClosed: () => () => {},
    addTab() {},
    api: { onNotification: (listener: typeof notify) => ((notify = listener), () => {}) },
  } as unknown as AppStore);
  const ui = new UiRegistry();
  keyMode.turn(true);
  registerKeys(ui);
  registerTerminalKeys(ui);
  undo = [
    startTerminals(() => {}),
    listenComposerFocus("t", () => element("composer").focus()),
    drawn("one", () => element("terminal").focus()),
    scrollsItself({ element: element("host"), scrollBy: scrolled }),
    listenToKeys(ui),
  ];
  tell(false);
  keyMode.go("normal");
  enterZone("main");
});

afterEach(() => {
  undo.forEach((stop) => stop());
  keyMode.turn(false);
});

it("types in the terminal by i, a and Enter once its zone has the keys", () => {
  press("L", "KeyL", true);
  expect([focused(), keyMode.get().mode, keyMode.get().zone]).toEqual(["panel", "normal", "panel"]);
  for (const [key, code] of [["i", "KeyI"], ["a", "KeyA"], ["Enter", "Enter"], ["ш", "KeyI"], ["ф", "KeyA"]] as const) {
    press(key, code);
    expect([focused(), keyMode.get().mode], key).toEqual(["terminal", "insert"]);
    toNormal();
    expect([focused(), keyMode.get().mode, keyMode.get().zone]).toEqual(["panel", "normal", "panel"]);
  }
  element("button").focus();
  press("Enter", "Enter");
  expect(focused()).toBe("button");
  press("H", "KeyH", true);
  press("i", "KeyI");
  expect(focused()).toBe("composer");
});

it("leads to the message box when the shell has ended", () => {
  enterZone("panel");
  tell(true);
  press("i", "KeyI");
  expect(focused()).toBe("composer");
  // Clicked, it has the focus and nobody to type to.
  (element("terminal") as HTMLTextAreaElement).readOnly = true;
  element("terminal").focus();
  expect([keyMode.get().mode, keyMode.get().zone]).toEqual(["normal", "panel"]);
  press("i", "KeyI");
  expect(focused()).toBe("composer");
});

it("scrolls what scrolls by itself", () => {
  enterZone("panel");
  Object.defineProperty(element("host"), "clientHeight", { value: 400 });
  press("j", "KeyJ");
  press("л", "KeyK");
  press("G", "KeyG", true);
  expect(scrolled.mock.calls.flat()).toEqual([60, -60, Number.MAX_SAFE_INTEGER]);
});
