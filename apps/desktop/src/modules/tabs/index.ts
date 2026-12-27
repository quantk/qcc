// The line of tabs itself is the shell's.

import { isOpenTabId, tabsOf } from "../../state/openTabs";
import { store } from "../../state/store";
import type { UiModule } from "../../ui/registry";
import { registerTabKeys } from "./keys";

function shownOpenTab(): { threadId: string; id: string } | null {
  const { selected, threadTabs } = store().getState();
  if (!selected || !store().panelShown()) return null;
  const { active } = tabsOf(threadTabs, selected);
  return active !== null && isOpenTabId(active) ? { threadId: selected, id: active } : null;
}

export const tabsModule: UiModule = {
  id: "core.tabs",
  activate(ui) {
    registerTabKeys(ui);
    ui.command({
      id: "tabs.close",
      title: "Close the tab",
      shortcut: "Ctrl+W",
      enabled: () => shownOpenTab() !== null,
      run: () => {
        const shown = shownOpenTab();
        if (shown) store().closeTabs(shown.threadId, [shown.id]);
      },
    });
    ui.command({
      id: "tabs.close-all",
      title: "Close all open tabs of the thread",
      enabled: () => {
        const { selected, threadTabs } = store().getState();
        return selected !== null && tabsOf(threadTabs, selected).open.length > 0;
      },
      run: () => {
        const { selected } = store().getState();
        if (selected) store().closeAllTabs(selected);
      },
    });
  },
};
