// What the daemon says of the terminals of all threads, and a tab in this window for each.

import { useSyncExternalStore } from "react";

import type { Terminal, TerminalOutputNotification, TerminalResizedNotification, TerminalSnapshotNotification } from "../../api/protocol.gen";
import type { Condition } from "../../state/modeKeys";
import { type OpenTab, type TabParams, openTabId, tabsOf } from "../../state/openTabs";
import { store } from "../../state/store";
import { TERMINAL_TAB, type TerminalsById, terminalTab, terminalsOf } from "../../state/terminals";
import { errorMessage } from "../../util/format";
import { DARK, currentLook } from "./look";

export const idOf = (params: TabParams): string => String(params.terminal);

type State = {
  /** Goes up with each connection to the daemon, which forgets the views of the one before; 0 while there is none. */
  connection: number;
  /** Null until the daemon has told which there are. */
  all: TerminalsById | null;
};

let state: State = { connection: 0, all: null };
let connections = 0;
const listeners = new Set<() => void>();

function tell(): void {
  for (const listener of listeners) listener();
}

function set(change: Partial<State>): void {
  state = { ...state, ...change };
  tell();
}

const watch = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export function useTerminals<T>(select: (state: State) => T): T {
  return useSyncExternalStore(watch, () => select(state));
}

export const allTerminals = (): TerminalsById => state.all ?? {};

export const fail = (error: unknown): void => store().showError(errorMessage(error));

/** One terminal as this window draws it, by the number the daemon knows it under. */
export type View = {
  snapshot(event: TerminalSnapshotNotification): void;
  output(event: TerminalOutputNotification): void;
  resized(event: TerminalResizedNotification): void;
};

const views = new Map<number, View>();
let nextView = 1;

export function addView(view: View): number {
  const id = nextView++;
  views.set(id, view);
  return id;
}

export const removeView = (id: number): void => void views.delete(id);

const focusers = new Map<string, () => void>();

/** A terminal is on the screen; returns how to say that it is not any more. */
export function drawn(id: string, focus: () => void): () => void {
  focusers.set(id, focus);
  tell();
  return () => {
    if (focusers.get(id) !== focus) return;
    focusers.delete(id);
    tell();
  };
}

/** Whether it is drawn, and so could be. */
export function focusTerminal(id: string): boolean {
  const focus = focusers.get(id);
  focus?.();
  return focus !== undefined;
}

/** Whether there is a shell in it. */
export const live = (id: string): boolean => {
  const terminal = allTerminals()[id];
  return terminal !== undefined && !terminal.exited;
};

/** Whether such a one is on the screen. */
export const typing: Condition = { get: () => [...focusers.keys()].some(live), subscribe: watch };

/** The one on the screen. */
export function focusTyping(): boolean {
  const id = [...focusers.keys()].findLast(live);
  return id !== undefined && focusTerminal(id);
}

let wantsFocus: string | null = null;

/** Whether the user asked for this terminal by name, and not only came upon it. */
export function takesFocus(id: string): boolean {
  if (wantsFocus !== id) return false;
  // Not at once: React draws all twice in development, and asks twice.
  setTimeout(() => (wantsFocus = wantsFocus === id ? null : wantsFocus));
  return true;
}

export function showTerminal(terminal: Pick<Terminal, "id" | "thread_id">): void {
  wantsFocus = terminal.id;
  store().openTab(terminal.thread_id, terminalTab(terminal.id), { select: true });
}

/** Until the window has measured its room, which it tells at once. */
const FIRST_SIZE = { cols: 80, rows: 24 };

export async function openTerminal(thread: string): Promise<void> {
  try {
    showTerminal(await store().api.call("terminal.open", { thread_id: thread, ...FIRST_SIZE }));
  } catch (error) {
    fail(error);
  }
}

/** `before`: the tabs as they stood. */
export type ClosedTerminal = { terminal: Terminal; before: readonly OpenTab[] };

/** Puts the tab back where it was. */
export function keepTerminal({ terminal, before }: ClosedTerminal): void {
  showTerminal(terminal);
  const { open } = tabsOf(store().getState().threadTabs, terminal.thread_id);
  const id = openTabId(TERMINAL_TAB, terminal.id);
  const after = before.slice(before.findIndex((tab) => tab.id === id) + 1);
  const next = after.find((tab) => open.some((each) => each.id === tab.id));
  store().moveTab(terminal.thread_id, id, next?.id ?? null);
}

export function closeTerminal(id: string): void {
  store().api.call("terminal.close", { terminal: id }).catch(fail);
}

/** The terminal the user looks at in the thread, or the last one there is. */
export function currentTerminal(thread: string): Terminal | null {
  const { open, active } = tabsOf(store().getState().threadTabs, thread);
  const looked = open.find(({ id, kind }) => id === active && kind === TERMINAL_TAB);
  return (looked && allTerminals()[looked.key]) ?? terminalsOf(allTerminals(), thread).at(-1) ?? null;
}

const dropTab = (thread: string, id: string) => store().dropTabs(thread, [openTabId(TERMINAL_TAB, id)]);

function came(terminals: readonly Terminal[]): void {
  for (const { id, thread_id } of terminals) store().addTab(thread_id, terminalTab(id));
}

function tellColors(): void {
  if (state.connection > 0) store().api.call("terminal.set_colors", currentLook().colors).catch(fail);
}

function connected(): void {
  set({ connection: ++connections, all: null });
  tellColors();
  store().api.call("terminal.watch", {}).catch(fail);
}

/**
 * Follows the terminals. `ending` is asked when the user closes the tabs of some with a program in
 * them; a terminal without a tab would be a program nobody sees.
 */
export function startTerminals(ending: (busy: readonly ClosedTerminal[]) => void): () => void {
  const { api } = store();
  const stopNotifications = api.onNotification((notification) => {
    switch (notification.method) {
      case "terminal.list":
        set({ all: Object.fromEntries(notification.params.terminals.map((each) => [each.id, each])) });
        came(notification.params.terminals);
        break;
      case "terminal.updated": {
        const { terminal } = notification.params;
        const known = allTerminals()[terminal.id] !== undefined;
        set({ all: { ...allTerminals(), [terminal.id]: terminal } });
        if (!known) came([terminal]);
        break;
      }
      case "terminal.closed": {
        const { terminal, thread_id } = notification.params;
        const { [terminal]: _, ...others } = allTerminals();
        set({ all: others });
        dropTab(thread_id, terminal);
        break;
      }
      case "terminal.snapshot":
        views.get(notification.params.view)?.snapshot(notification.params);
        break;
      case "terminal.output":
        views.get(notification.params.view)?.output(notification.params);
        break;
      case "terminal.resized":
        views.get(notification.params.view)?.resized(notification.params);
        break;
    }
  });
  let status = "";
  const follow = () => {
    const now = store().getState().daemon.status;
    if (now === status) return;
    status = now;
    if (now === "connected") connected();
    else set({ connection: 0, all: null });
  };
  follow();
  const stopStore = store().subscribe(follow);
  const stopTabs = store().onTabsClosed((thread, closed, before) => {
    const busy: ClosedTerminal[] = [];
    for (const { kind, key } of closed) {
      if (kind !== TERMINAL_TAB) continue;
      const terminal = allTerminals()[key];
      // Not among the tabs closed lately: there is nothing to open again.
      dropTab(thread, key);
      if (!terminal) continue;
      if (terminal.running && !terminal.exited) busy.push({ terminal, before });
      else closeTerminal(key);
    }
    if (busy.length > 0) ending(busy);
  });
  const dark = matchMedia(DARK);
  dark.addEventListener("change", tellColors);
  return () => {
    stopNotifications();
    stopStore();
    stopTabs();
    dark.removeEventListener("change", tellColors);
  };
}
