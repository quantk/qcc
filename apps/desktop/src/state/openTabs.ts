// What stands beside a thread's conversation: tabs the user opened in the panel, in the order they
// were opened, and which of them is shown. A tab is a kind and a key, so one kind may have several.
// All of it is kept per thread, so a thread comes back as it was left, after a restart too.

import { type Layout, currentBlockId } from "./blocks";

/** Tab parameters are saved as JSON. */
export type TabValue = string | number | boolean | null | readonly TabValue[] | { readonly [key: string]: TabValue };
/** A member left undefined is not saved, as JSON leaves it out. */
export type TabParams = { readonly [key: string]: TabValue | undefined };

export type OpenTab = {
  id: string;
  kind: string;
  /** Opening a tab with the same kind and key shows that one instead of a second. */
  key: string;
  params: TabParams;
  /** Counts the times it was asked for, so a view can react to being opened again. */
  opened: number;
};

export type ClosedTab = Pick<OpenTab, "kind" | "key" | "params">;

export type ThreadTabs = {
  open: readonly OpenTab[];
  /** What the panel shows: an open tab's id or a pinned block's; null is its first page. */
  active: string | null;
  /** The tab over the conversation, for who has put blocks there; null is the first one. */
  block: string | null;
  /** Closed lately, the last one first. */
  closed: readonly ClosedTab[];
};

export type TabsByThread = Readonly<Record<string, ThreadTabs>>;

export const NO_TABS: ThreadTabs = { open: [], active: null, block: null, closed: [] };

/** The kind of a tab that shows a block of the layout; its key is the block's id. */
export const BLOCK_TAB = "block";
/** The kind of a tab with a page of the browser. */
export const PAGE_TAB = "page";
/** The key of the page a thread had when it could have only one. */
export const ONLY_PAGE = "1";

export const CLOSED_LIMIT = 5;

/** The block with the conversation, always in the middle. */
const CONVERSATION = "timeline";

const PREFIX = "tab:";

export function openTabId(kind: string, key: string): string {
  return `${PREFIX}${kind}:${key}`;
}

export function isOpenTabId(id: string | null): boolean {
  return id?.startsWith(PREFIX) ?? false;
}

export function blockTab(block: string): ClosedTab {
  return { kind: BLOCK_TAB, key: block, params: {} };
}

/** `page`: the number the browser gave it. */
export const pageTab = (page: string): ClosedTab => ({ kind: PAGE_TAB, key: page, params: { page } });

/** The pages of the browser a thread has tabs for, in their order. */
export const openPages = ({ open }: Pick<ThreadTabs, "open">): string[] => open.filter(({ kind }) => kind === PAGE_TAB).map(({ key }) => key);

export function tabsOf(state: TabsByThread, threadId: string): ThreadTabs {
  return state[threadId] ?? NO_TABS;
}

function put(state: TabsByThread, threadId: string, tabs: ThreadTabs): TabsByThread {
  if (tabs.open.length === 0 && tabs.active === null && tabs.block === null && tabs.closed.length === 0) {
    if (!(threadId in state)) return state;
    const next = { ...state };
    delete next[threadId];
    return next;
  }
  return { ...state, [threadId]: tabs };
}

export function activate(state: TabsByThread, threadId: string, id: string | null): TabsByThread {
  const tabs = tabsOf(state, threadId);
  return tabs.active === id ? state : put(state, threadId, { ...tabs, active: id });
}

/** Shows a tab over the conversation. */
export function activateCentre(state: TabsByThread, threadId: string, block: string | null): TabsByThread {
  const tabs = tabsOf(state, threadId);
  return tabs.block === block ? state : put(state, threadId, { ...tabs, block });
}

/** `background`: what is shown stays so, and a tab already there stays as it is. */
export function open(state: TabsByThread, threadId: string, tab: ClosedTab, background = false): TabsByThread {
  const tabs = tabsOf(state, threadId);
  const id = openTabId(tab.kind, tab.key);
  const known = tabs.open.find((candidate) => candidate.id === id);
  if (known && background) return state;
  const list = known
    ? tabs.open.map((each) => (each === known ? { ...known, params: tab.params, opened: known.opened + 1 } : each))
    : [...tabs.open, { id, kind: tab.kind, key: tab.key, params: tab.params, opened: 1 }];
  const closed = tabs.closed.filter((each) => openTabId(each.kind, each.key) !== id);
  return put(state, threadId, { ...tabs, open: list, active: background ? tabs.active : id, closed });
}

export function close(state: TabsByThread, threadId: string, ids: readonly string[]): TabsByThread {
  const tabs = tabsOf(state, threadId);
  const closing = new Set(ids);
  const gone = tabs.open.filter((tab) => closing.has(tab.id));
  if (gone.length === 0) return state;
  const open = tabs.open.filter((tab) => !closing.has(tab.id));
  let active = tabs.active;
  if (active !== null && closing.has(active)) {
    const at = tabs.open.findIndex((tab) => tab.id === active);
    const right = tabs.open.slice(at + 1).find((tab) => !closing.has(tab.id));
    const left = tabs.open
      .slice(0, at)
      .reverse()
      .find((tab) => !closing.has(tab.id));
    active = (right ?? left)?.id ?? null;
  }
  // A block is always offered: it is not one to be found again among the closed.
  const lately = gone.filter((tab) => tab.kind !== BLOCK_TAB).map(({ kind, key, params }) => ({ kind, key, params }));
  const closed = [...lately.reverse(), ...tabs.closed].slice(0, CLOSED_LIMIT);
  return put(state, threadId, { ...tabs, open, active, closed });
}

/** Closes tabs that cannot be opened again. */
export function drop(state: TabsByThread, threadId: string, ids: readonly string[]): TabsByThread {
  const gone = new Set(ids);
  const next = close(state, threadId, ids);
  const tabs = tabsOf(next, threadId);
  const closed = tabs.closed.filter(({ kind, key }) => !gone.has(openTabId(kind, key)));
  return closed.length === tabs.closed.length ? next : put(next, threadId, { ...tabs, closed });
}

export function closeOthers(state: TabsByThread, threadId: string, keep: string): TabsByThread {
  const tabs = tabsOf(state, threadId);
  const others = tabs.open.filter((tab) => tab.id !== keep).map((tab) => tab.id);
  return activate(close(state, threadId, others), threadId, keep);
}

export function closeAll(state: TabsByThread, threadId: string): TabsByThread {
  return close(
    state,
    threadId,
    tabsOf(state, threadId).open.map((tab) => tab.id),
  );
}

/** Puts a tab before the one of `before`, or at the end for null. */
export function move(state: TabsByThread, threadId: string, id: string, before: string | null): TabsByThread {
  const tabs = tabsOf(state, threadId);
  const moved = tabs.open.find((tab) => tab.id === id);
  if (!moved || id === before) return state;
  const others = tabs.open.filter((tab) => tab !== moved);
  const found = others.findIndex((tab) => tab.id === before);
  const at = found < 0 ? others.length : found;
  const open = [...others.slice(0, at), moved, ...others.slice(at)];
  if (open.every((tab, index) => tab === tabs.open[index])) return state;
  return put(state, threadId, { ...tabs, open });
}

export function prune(state: TabsByThread, keep: (threadId: string) => boolean): TabsByThread {
  const ids = Object.keys(state).filter((threadId) => !keep(threadId));
  if (ids.length === 0) return state;
  const next = { ...state };
  for (const threadId of ids) delete next[threadId];
  return next;
}

/** Tabs of kinds nobody draws anymore (a module that is gone) are dropped. */
export function withKnownKinds(state: TabsByThread, known: (kind: string) => boolean): TabsByThread {
  let next = state;
  for (const [threadId, tabs] of Object.entries(state)) {
    const open = tabs.open.filter((tab) => known(tab.kind));
    const closed = tabs.closed.filter((tab) => known(tab.kind));
    if (open.length === tabs.open.length && closed.length === tabs.closed.length) continue;
    const lost = isOpenTabId(tabs.active) && !open.some((tab) => tab.id === tabs.active);
    next = put(next, threadId, { ...tabs, open, closed, active: lost ? null : tabs.active });
  }
  return next;
}

function isTabValue(value: unknown, depth = 0): value is TabValue {
  if (depth > 8) return false;
  if (value === null || ["string", "number", "boolean"].includes(typeof value)) {
    return typeof value !== "number" || Number.isFinite(value);
  }
  if (Array.isArray(value)) return value.every((member) => isTabValue(member, depth + 1));
  if (typeof value === "object") {
    return Object.values(value).every((member) => member === undefined || isTabValue(member, depth + 1));
  }
  return false;
}

function parseTab(value: unknown): OpenTab | null {
  if (!value || typeof value !== "object") return null;
  const { kind, key, params } = value as Record<string, unknown>;
  if (typeof kind !== "string" || typeof key !== "string") return null;
  if (!params || typeof params !== "object" || Array.isArray(params) || !isTabValue(params)) return null;
  return { id: openTabId(kind, key), kind, key, params: params as TabParams, opened: 1 };
}

function parseList(value: unknown): OpenTab[] {
  const tabs = new Map<string, OpenTab>();
  for (const raw of Array.isArray(value) ? value : []) {
    const tab = parseTab(raw);
    if (tab && !tabs.has(tab.id)) tabs.set(tab.id, tab);
  }
  return [...tabs.values()];
}

function entriesOf(value: unknown): [string, Record<string, unknown>][] {
  if (!value || typeof value !== "object" || Array.isArray(value)) return [];
  return Object.entries(value).filter(([, entry]) => entry && typeof entry === "object") as [string, Record<string, unknown>][];
}

/** Anything malformed in storage is left out rather than trusted. */
export function parseTabs(value: unknown): TabsByThread {
  let state: TabsByThread = {};
  for (const [threadId, entry] of entriesOf(value)) {
    const open = parseList(entry.open);
    const known = typeof entry.active === "string" && (!isOpenTabId(entry.active) || open.some((tab) => tab.id === entry.active));
    state = put(state, threadId, {
      open,
      active: known ? (entry.active as string) : null,
      block: typeof entry.block === "string" ? entry.block : null,
      closed: parseList(entry.closed)
        .slice(0, CLOSED_LIMIT)
        .map(({ kind, key, params }) => ({ kind, key, params })),
    });
  }
  return state;
}

/**
 * What the versions kept that had these tabs over the conversation. The files and diffs go to the
 * panel, and so does the section that was shown there, unless the user has put it there themselves.
 */
export function migrateTabs(value: unknown, layout: Layout): TabsByThread {
  let state: TabsByThread = {};
  for (const [threadId, entry] of entriesOf(value)) {
    const files = parseList(entry.open);
    const shown = typeof entry.active === "string" ? entry.active : null;
    const block = typeof entry.block === "string" && !isOpenTabId(entry.block) ? entry.block : null;
    const active = files.some((tab) => tab.id === shown) ? shown : (files.at(-1)?.id ?? null);
    state = put(state, threadId, { open: files, active, block: null, closed: [] });
    const section = shown !== null && !isOpenTabId(shown) ? shown : block;
    if (section === null) continue;
    const id = currentBlockId(section);
    if (layout[id]?.slot === "thread.tabs") state = activateCentre(state, threadId, id);
    else if (id !== CONVERSATION && !layout[id]) state = open(state, threadId, blockTab(id), shown !== section);
  }
  return state;
}

export function serializeTabs(state: TabsByThread): unknown {
  const saved = ({ kind, key, params }: ClosedTab) => ({ kind, key, params });
  return Object.fromEntries(
    Object.entries(state).map(([threadId, { open, active, block, closed }]) => [
      threadId,
      { open: open.map(saved), active, block, closed: closed.map(saved) },
    ]),
  );
}
