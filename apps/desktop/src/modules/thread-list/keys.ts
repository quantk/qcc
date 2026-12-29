// The thread list's keys in the Vim mode, and those that go between threads from anywhere.

import { keyMode } from "../../state/keyMode";
import { store } from "../../state/store";
import { goToWaitingCard } from "../../state/timelineCursor";
import { listPrefs, listedThreads, nextWaiting, threadFrom } from "../../state/threadList";
import type { UiRegistry } from "../../ui/registry";
import { sidebarModeNow } from "../../ui/sidebarMode";
import { currentZone, focusRow, listRows, selectedRow } from "../vim/dom";
import { toMain } from "../vim/keys";

const HALF_PAGE = 8;

const listed = () => listedThreads(store().getState(), sidebarModeNow(), listPrefs.get());

function step(by: number): void {
  const { selected } = store().getState();
  const next = threadFrom(listed(), selected, by);
  if (!next || next.id === selected) return;
  store().select(next.id);
  // The list is drawn with the thread selected by the next frame; a folded group shows it only then.
  requestAnimationFrame(() => {
    const row = selectedRow();
    if (currentZone() === "list") focusRow(row);
    else row?.scrollIntoView({ block: "nearest" });
  });
}

function moveRow(by: number): void {
  const rows = listRows();
  const at = rows.findIndex((row) => row === document.activeElement);
  const from = at === -1 ? rows.indexOf(selectedRow() ?? rows[0]!) : at;
  focusRow(rows[Math.max(0, Math.min(rows.length - 1, from + by))]);
}

function openRow(): boolean {
  const row = listRows().find((each) => each === document.activeElement);
  if (!row) return false;
  row.click();
  if (row.matches(".thread-row")) toMain();
  return true;
}

export function registerThreadKeys(ui: UiRegistry): void {
  ui.modeKey({ id: "threads.next", keys: ["J"], title: "Next thread of the list", context: "window", order: 20, run: (count) => step(count ?? 1) });
  ui.modeKey({ id: "threads.previous", keys: ["K"], title: "Previous thread of the list", context: "window", order: 21, run: (count) => step(-(count ?? 1)) });
  ui.modeKey({
    id: "threads.waiting",
    keys: ["ga"],
    title: "To a thread that waits for you, one after another",
    context: "window",
    order: 22,
    run: () => {
      const { threads, selected } = store().getState();
      const next = nextWaiting(threads, listed(), selected);
      if (!next) {
        store().notify("No thread waits for you");
        return;
      }
      keyMode.zone("main");
      goToWaitingCard(next.id);
      if (next.id !== selected) store().select(next.id);
    },
  });
  const context = "list" as const;
  ui.modeKey({ id: "list.down", keys: ["j", "<Down>"], title: "Next row", context, order: 0, run: (count) => moveRow(count ?? 1) });
  ui.modeKey({ id: "list.up", keys: ["k", "<Up>"], title: "Previous row", context, order: 1, run: (count) => moveRow(-(count ?? 1)) });
  ui.modeKey({ id: "list.half-down", keys: ["<C-d>"], title: `${HALF_PAGE} rows down`, context, order: 2, run: (count) => moveRow(HALF_PAGE * (count ?? 1)) });
  ui.modeKey({ id: "list.half-up", keys: ["<C-u>"], title: `${HALF_PAGE} rows up`, context, order: 3, run: (count) => moveRow(-HALF_PAGE * (count ?? 1)) });
  ui.modeKey({ id: "list.first", keys: ["gg"], title: "First row", context, order: 4, run: () => focusRow(listRows()[0]) });
  ui.modeKey({ id: "list.last", keys: ["G"], title: "Last row", context, order: 5, run: () => focusRow(listRows().at(-1)) });
  ui.modeKey({ id: "list.open", keys: ["<Enter>", "o"], title: "Open the thread, fold or unfold the group", hint: "open", context, order: 6, onControls: true, run: openRow });
}
