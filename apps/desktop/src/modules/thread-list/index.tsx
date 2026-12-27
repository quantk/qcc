// The thread list's own contributions: pinning threads and groups to the top, finding a
// thread from the palette, and what is running or waiting in every project.

import { PinIcon } from "lucide-react";

import { groupKeys } from "../../state/groups";
import { store } from "../../state/store";
import { listPrefs } from "../../state/threadList";
import type { UiModule } from "../../ui/registry";
import { ActivityFoot, ActivityRail, ActivityStrip } from "./Activity";
import { registerThreadKeys } from "./keys";

/** Until the daemon has said what exists, every pin is kept. */
function connected(): boolean {
  return store().getState().daemon.status === "connected";
}

export const threadListModule: UiModule = {
  id: "core.thread-list",
  activate(ui) {
    registerThreadKeys(ui);
    ui.threadMenuItem({
      id: "pin",
      title: (thread) => (listPrefs.get().pins.threads.has(thread.id) ? "Unpin" : "Pin to the top"),
      order: 15,
      group: "edit",
      run: (thread) => listPrefs.pinThread(thread.id, connected() ? new Set(Object.keys(store().getState().threads)) : null),
    });
    ui.groupAction({
      id: "pin-group",
      order: 1,
      label: (group) => `${listPrefs.get().pins.groups.has(group.key) ? "Unpin" : "Pin"} this group`,
      title: "Pin to the top of the list, or unpin",
      icon: PinIcon,
      onHover: true,
      pressed: (group) => listPrefs.get().pins.groups.has(group.key),
      run: (group) => {
        const { threads, projects } = store().getState();
        listPrefs.pinGroup(group.key, connected() ? groupKeys(threads, projects) : null);
      },
    });
    ui.command({
      id: "thread.find",
      title: "Find a thread…",
      shortcut: "Ctrl+Shift+F",
      run: () => {
        store().setSidebarCollapsed(false);
        listPrefs.openSearch();
      },
    });
    ui.sidebarFootItem({ id: "activity", order: 0, render: ActivityFoot });
    ui.railItem({ id: "activity", order: 0, render: ActivityRail });
    ui.narrowBarItem({ id: "activity", order: 0, render: ActivityStrip });
  },
};
