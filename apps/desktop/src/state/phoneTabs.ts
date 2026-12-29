// A phone's bottom tabs: the thread list first, then the screens of the `views.foot` slot.
// The slot is the user's layout and plugins add screens to it, so it may hold more than a
// phone's bar has room for: then the last tab is "More", a list of the rest.

/** What fills a phone's one column. */
export type PhoneScreen = { kind: "list"; reviews?: boolean } | { kind: "thread"; id: string } | { kind: "view"; id: string };

export const THREADS_TAB = "threads";
export const MORE_TAB = "more";

/** Five tabs at most: more do not fit a phone's width with their names under them. */
export const MAX_TABS = 5;

export type PhoneTabs = {
  /** Screens with a tab of their own, in the slot's order. */
  shown: string[];
  /** Screens behind "More"; empty when every one has a tab. */
  more: string[];
};

export function phoneTabs(views: readonly string[], max = MAX_TABS): PhoneTabs {
  // Threads always takes one place.
  if (views.length + 1 <= max) return { shown: [...views], more: [] };
  const room = Math.max(0, max - 2);
  return { shown: views.slice(0, room), more: views.slice(room) };
}

/** The tab lit for what is on screen; none inside a thread, over the started reviews or on a screen without a tab (Metrics). */
export function activeTab(screen: PhoneScreen, tabs: PhoneTabs): string | null {
  if (screen.kind === "list") return screen.reviews ? null : THREADS_TAB;
  if (screen.kind === "thread") return null;
  if (tabs.shown.includes(screen.id)) return screen.id;
  if (tabs.more.includes(screen.id)) return MORE_TAB;
  return null;
}

export type TabPress =
  | { kind: "list" }
  /** The thread list again while it is shown: back to its top. */
  | { kind: "list-top" }
  | { kind: "open"; id: string }
  /** The screen already shown: drawn afresh at its root and top, out of whatever it opened inside. */
  | { kind: "reset"; id: string }
  | { kind: "more" };

export function tabPress(tab: string, active: string | null): TabPress {
  if (tab === THREADS_TAB) return active === THREADS_TAB ? { kind: "list-top" } : { kind: "list" };
  if (tab === MORE_TAB) return { kind: "more" };
  return active === tab ? { kind: "reset", id: tab } : { kind: "open", id: tab };
}

/** The bar stands under the list and the screens; a thread keeps the room for its composer. */
export function showsTabs(screen: PhoneScreen): boolean {
  return screen.kind !== "thread";
}
