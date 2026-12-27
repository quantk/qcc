// `gt` and `gT` of the Vim mode go through what the side panel's strip shows, what is pinned too.

import { store } from "../../state/store";
import type { UiRegistry } from "../../ui/registry";

/** Nothing pinned and nothing open: the panel shows its first page. */
function go(target: (at: number, count: number) => number): boolean {
  const { selected } = store().getState();
  if (selected === null || !store().panelShown()) return false;
  const tabs = [...document.querySelectorAll<HTMLElement>("[data-zone=panel] [data-tab-id]")];
  const at = tabs.findIndex((tab) => tab.hasAttribute("data-active"));
  const next = tabs[target(at, tabs.length)]?.dataset.tabId;
  if (next !== undefined) store().showTab(selected, next);
  return true;
}

const round = (index: number, count: number) => ((index % count) + count) % count;

export function registerTabKeys(ui: UiRegistry): void {
  ui.modeKey({
    id: "tabs.next",
    keys: ["gt"],
    title: "Next tab of the side panel; 3gt: the third",
    context: "window",
    order: 30,
    run: (place) => go((at, count) => (place === null ? round(at + 1, count) : place - 1)),
  });
  ui.modeKey({
    id: "tabs.previous",
    keys: ["gT"],
    title: "Previous tab of the side panel",
    context: "window",
    order: 31,
    run: (by) => go((at, count) => round((at === -1 ? count : at) - (by ?? 1), count)),
  });
}
