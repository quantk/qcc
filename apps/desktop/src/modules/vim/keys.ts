// The keys of the window as a whole and of what only scrolls. Those of the timeline, the thread
// list and the tabs are registered by their modules.

import { focusComposer } from "../../state/composerInput";
import { type Zone, keyMode, nextZone } from "../../state/keyMode";
import { store } from "../../state/store";
import type { UiRegistry } from "../../ui/registry";
import { availableZones, currentZone, enterZone, ownScrollerOf, scrollerOf } from "./dom";
import { showKeys } from "./KeyList";

const LINE = 60;

function scroll(by: (view: number) => number): void {
  const zone = currentZone();
  const own = ownScrollerOf(zone);
  if (own) return own.scrollBy(by(own.element.clientHeight));
  const element = scrollerOf(zone);
  element?.scrollBy({ top: by(element.clientHeight), behavior: "instant" });
}

export function registerKeys(ui: UiRegistry): void {
  const go = (by: number) => {
    const zone: Zone = nextZone(currentZone(), by, availableZones());
    enterZone(zone);
  };
  ui.modeKey({
    id: "vim.insert",
    keys: ["i"],
    title: "Write a message (INSERT)",
    hint: () => (store().getState().selected === null ? null : "write"),
    context: "window",
    order: 0,
    run: () => {
      const { selected } = store().getState();
      return selected !== null && focusComposer(selected);
    },
  });
  ui.modeKey({ id: "vim.zone.left", keys: ["H"], title: "To the zone on the left: thread list, thread, side panel", context: "window", order: 10, run: (count) => go(-(count ?? 1)) });
  ui.modeKey({ id: "vim.zone.right", keys: ["L"], title: "To the zone on the right", context: "window", order: 11, run: (count) => go(count ?? 1) });
  ui.modeKey({ id: "vim.palette", keys: [":"], title: "Find and run a command", context: "window", order: 90, run: () => ui.showPalette() });
  ui.modeKey({ id: "vim.help", keys: ["?"], title: "Show these keys", hint: "keys", context: "window", order: 91, run: () => showKeys(ui) });

  const context = ["panel", "screen"] as const;
  ui.modeKey({ id: "vim.scroll.down", keys: ["j", "<Down>"], title: "Scroll down", context, order: 0, run: (count) => scroll(() => LINE * (count ?? 1)) });
  ui.modeKey({ id: "vim.scroll.up", keys: ["k", "<Up>"], title: "Scroll up", context, order: 1, run: (count) => scroll(() => -LINE * (count ?? 1)) });
  ui.modeKey({ id: "vim.scroll.half-down", keys: ["<C-d>"], title: "Half a page down", hint: "half a page", context, order: 2, run: (count) => scroll((view) => (view / 2) * (count ?? 1)) });
  ui.modeKey({ id: "vim.scroll.half-up", keys: ["<C-u>"], title: "Half a page up", context, order: 3, run: (count) => scroll((view) => (-view / 2) * (count ?? 1)) });
  ui.modeKey({ id: "vim.scroll.start", keys: ["gg"], title: "To the start", context, order: 4, run: () => scroll(() => -Number.MAX_SAFE_INTEGER) });
  ui.modeKey({ id: "vim.scroll.end", keys: ["G"], title: "To the end", context, order: 5, run: () => scroll(() => Number.MAX_SAFE_INTEGER) });
}

/** For what the mode's keys open: a thread gone to from the list has the keys. */
export function toMain(): void {
  keyMode.go("normal");
  enterZone("main");
}
