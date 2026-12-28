import { useSyncExternalStore } from "react";

import { store } from "../../state/store";

export const SETTINGS = "settings";

/** The built-in tabs; a section registered with `ui.settingsSection` is a tab under its own id. */
export const GENERAL_TAB = "general";
export const AGENTS_TAB = "agents";
export const REVIEWS_TAB = "reviews";
export const PLUGINS_TAB = "plugins";
export const LAYOUT_TAB = "layout";

// Kept for the session only, so the screen opens where it was left.
let current: string = GENERAL_TAB;
const listeners = new Set<() => void>();

export function getSettingsTab(): string {
  return current;
}

export function selectSettingsTab(tab: string): void {
  if (tab === current) return;
  current = tab;
  for (const listener of listeners) listener();
}

export function useSettingsTab(): string {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    getSettingsTab,
  );
}

/** Opens the settings screen, on `tab` if given, otherwise where it was left. */
export function openSettings(tab?: string): void {
  if (tab !== undefined) selectSettingsTab(tab);
  store().openView(SETTINGS);
}

/** A remembered tab whose section has since gone falls back to the first one. */
export function shownTab(tab: string, tabs: readonly string[]): string {
  return tabs.includes(tab) ? tab : (tabs[0] ?? GENERAL_TAB);
}

// Plugin cards unfolded on the Plugins tab, by plugin id: kept here rather than in the
// cards so that opening a plugin's settings from elsewhere can unfold its card.
let unfolded: ReadonlySet<string> = new Set();
const foldListeners = new Set<() => void>();

export function setPluginCardOpen(plugin: string, open: boolean): void {
  if (unfolded.has(plugin) === open) return;
  const next = new Set(unfolded);
  if (open) next.add(plugin);
  else next.delete(plugin);
  unfolded = next;
  for (const listener of foldListeners) listener();
}

export function isPluginCardOpen(plugin: string): boolean {
  return unfolded.has(plugin);
}

export function usePluginCardOpen(plugin: string): boolean {
  return useSyncExternalStore(
    (listener) => {
      foldListeners.add(listener);
      return () => foldListeners.delete(listener);
    },
    () => isPluginCardOpen(plugin),
  );
}

/** The element id of a plugin's card, to scroll it into view. */
export const pluginCardId = (plugin: string) => `plugin-card-${plugin}`;

/** Opens the Plugins tab with the plugin's card unfolded and in view. */
export function openPluginSettings(plugin: string): void {
  setPluginCardOpen(plugin, true);
  openSettings(PLUGINS_TAB);
  // The screen and the tab may take a few frames to be drawn.
  if (typeof document === "undefined") return;
  const reveal = (tries: number) => {
    const card = document.getElementById(pluginCardId(plugin));
    if (card) card.scrollIntoView({ block: "start" });
    else if (tries > 0) requestAnimationFrame(() => reveal(tries - 1));
  };
  reveal(10);
}
