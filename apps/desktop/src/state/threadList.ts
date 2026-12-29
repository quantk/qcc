// What the sidebar's thread list shows: a search over every thread (the archived too),
// threads and groups pinned to the top, and what is running or waiting across all projects. The
// choices are this window's, kept in local storage. Whether it lists the threads or the reviews is
// `startedReviews.ts`.

import { useSyncExternalStore } from "react";

import type { Project, Thread, ThreadId } from "../api/protocol.gen";
import { baseName } from "../util/format";
import { readJson, saveJson } from "../util/storage";
import { visibleRows } from "./groups";
import {
  type ArchivedShown,
  REVIEW_GROUPS,
  type ThreadGroup,
  type TreeRow,
  attentionOf,
  folderOf,
  threadGroups,
  threadProject,
  threadTitle,
  threadTree,
} from "./selectors";
import { type SidebarMode, isOfReview, threadsIn } from "./startedReviews";

/** Words of the query may come in any order; each must be found in the title, the folder or the worktree. */
export function matchesQuery(thread: Thread, query: string): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const haystack = [threadTitle(thread), thread.cwd, folderOf(thread), thread.environment?.base ?? "", thread.review?.repository ?? ""]
    .join("\n")
    .toLowerCase();
  return words.every((word) => haystack.includes(word));
}

/** Most recently updated first; a title match ranks above one found only in a path. */
export function searchThreads(threads: readonly Thread[], query: string): Thread[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const inTitle = (thread: Thread) => {
    const title = threadTitle(thread).toLowerCase();
    return words.every((word) => title.includes(word));
  };
  return threads
    .filter((thread) => matchesQuery(thread, query))
    .sort((a, b) => Number(inTitle(b)) - Number(inTitle(a)) || b.updated_at - a.updated_at);
}

export type Pins = { threads: ReadonlySet<ThreadId>; groups: ReadonlySet<string> };

/** Pinned groups first, each side in the order it came. */
export function pinnedFirst(groups: readonly ThreadGroup[], pinned: ReadonlySet<string>): ThreadGroup[] {
  return [...groups.filter((group) => pinned.has(group.key)), ...groups.filter((group) => !pinned.has(group.key))];
}

/** Forgets pins of what no longer exists, so they do not pile up. */
export function togglePin(pins: ReadonlySet<string>, key: string, existing: ReadonlySet<string> | null): Set<string> {
  const next = new Set(pins);
  if (!next.delete(key)) next.add(key);
  if (existing) for (const each of next) if (!existing.has(each)) next.delete(each);
  return next;
}

/** The rows of a group in the list. Folded, the selected thread stays in sight, even from a folded family. */
export function groupRows(
  group: ThreadGroup,
  list: { folded: boolean; collapsed: ReadonlySet<string>; pins: Pins; selected: string | null },
): TreeRow[] {
  return list.folded
    ? visibleRows(threadTree(group.threads, new Set(), list.pins.threads), true, list.selected)
    : threadTree(group.threads, list.collapsed, list.pins.threads);
}

export type Listed = {
  threads: Readonly<Record<string, Thread>>;
  projects: readonly Project[];
  archivedShown: ArchivedShown;
  foldedGroups: ReadonlySet<string>;
  collapsed: ReadonlySet<string>;
  selected: string | null;
};

export function sidebarGroups(
  { threads, projects, archivedShown }: Pick<Listed, "threads" | "projects" | "archivedShown">,
  mode: SidebarMode,
  pinned: ReadonlySet<string>,
): ThreadGroup[] {
  const scope = mode === "reviews" ? REVIEW_GROUPS : "";
  return pinnedFirst(threadGroups(threadsIn(mode, threads), threads, projects, archivedShown, scope), pinned);
}

export type Found = { reviews: boolean; threads: Thread[] };

/** Every thread is searched in either mode; what the sidebar lists in this one comes first. */
export function findThreads(threads: Listed["threads"], mode: SidebarMode, query: string): Found[] {
  const found = searchThreads(threadsIn("all", threads), query);
  if (mode === "all") return found.length > 0 ? [{ reviews: false, threads: found }] : [];
  const ofReviews = (reviews: boolean) => ({ reviews, threads: found.filter((thread) => isOfReview(thread, threads) === reviews) });
  return [ofReviews(mode === "reviews"), ofReviews(mode !== "reviews")].filter((section) => section.threads.length > 0);
}

/** The threads as the sidebar lists them from top to bottom, whether it is drawn or not. */
export function listedThreads(state: Listed, mode: SidebarMode, { pins, query }: Pick<ListPrefs, "pins" | "query">): Thread[] {
  if (query !== null && query.trim() !== "") return findThreads(state.threads, mode, query).flatMap((section) => section.threads);
  return sidebarGroups(state, mode, pins.groups)
    .flatMap((group) => groupRows(group, { ...state, folded: state.foldedGroups.has(group.key), pins }))
    .map((row) => row.thread);
}

/** `by` threads down the list or up, up to its edge; from outside it, its first or last. */
export function threadFrom(listed: readonly Thread[], selected: string | null, by: number): Thread | undefined {
  const place = listed.findIndex((thread) => thread.id === selected);
  if (place === -1) return by > 0 ? listed[0] : listed.at(-1);
  return listed[Math.max(0, Math.min(listed.length - 1, place + by))];
}

/** The next thread that waits for the user, round and round: those of the list in its order, then those it does not show. */
export function nextWaiting(threads: Readonly<Record<string, Thread>>, listed: readonly Thread[], selected: string | null): Thread | undefined {
  const { waiting } = activityOf(Object.values(threads));
  const place = (thread: Thread) => {
    const at = listed.findIndex((each) => each.id === thread.id);
    return at === -1 ? listed.length : at;
  };
  const ordered = [...waiting].sort((a, b) => place(a) - place(b));
  const current = ordered.findIndex((thread) => thread.id === selected);
  if (current !== -1) return ordered[(current + 1) % ordered.length];
  const here = listed.findIndex((thread) => thread.id === selected);
  return ordered.find((thread) => place(thread) > here) ?? ordered[0];
}

/** What a group's heading already says about where its threads work. */
export type GroupPlace = { name: string; folders: readonly string[] };

export function groupPlace(group: ThreadGroup): GroupPlace {
  switch (group.kind) {
    case "project":
      return { name: group.project.name, folders: group.project.folders };
    case "folder":
      return { name: baseName(group.folder), folders: [group.folder] };
    case "repository":
      return { name: group.repository, folders: [] };
  }
}

/**
 * A row's project or folder is left out when it only repeats its group's heading: in
 * "home-repo" every thread of home-repo would say so, and so would every thread of a
 * project made of that one folder. Null: the row is listed outside any group.
 */
export function showsProjectLabel(thread: Thread, place: GroupPlace | null): boolean {
  if (place === null) return true;
  const project = threadProject(thread);
  return project.name !== place.name && !(place.folders.length === 1 && place.folders[0] === project.path);
}

export type Activity = { running: Thread[]; waiting: Thread[] };

/** Waiting first: an agent stopped for the user. A plugin's hidden threads and archived ones are left out. */
export function activityOf(threads: readonly Thread[]): Activity {
  const running: Thread[] = [];
  const waiting: Thread[] = [];
  for (const thread of threads) {
    if (thread.hidden) continue;
    const attention = attentionOf(thread);
    if (attention === "waiting") waiting.push(thread);
    else if (attention === "active") running.push(thread);
  }
  const recent = (a: Thread, b: Thread) => b.updated_at - a.updated_at;
  return { running: running.sort(recent), waiting: waiting.sort(recent) };
}

export function activityText({ running, waiting }: { running: number; waiting: number }): string {
  const parts = [];
  if (running > 0) parts.push(`${running} ${running === 1 ? "agent" : "agents"} running`);
  if (waiting > 0) parts.push(`${waiting} waiting`);
  return parts.join(" · ");
}

/** What a button too small for `activityText` marks; those waiting for the user come first. */
export type ActivityMark = { kind: "waiting"; count: number } | { kind: "running" } | null;

export function activityMark({ running, waiting }: { running: number; waiting: number }): ActivityMark {
  if (waiting > 0) return { kind: "waiting", count: waiting };
  return running > 0 ? { kind: "running" } : null;
}

const PINNED_THREADS = "qcc.pinned-threads";
const PINNED_GROUPS = "qcc.pinned-groups";

export type ListPrefs = {
  pins: Pins;
  /** Null while the search is closed; not remembered. */
  query: string | null;
  /** Bumped to move the focus into the search field. */
  focusSearch: number;
};

function readSet(key: string): Set<string> {
  const saved = readJson(key);
  return new Set(Array.isArray(saved) ? saved.filter((each): each is string => typeof each === "string") : []);
}

let prefs: ListPrefs = {
  pins: { threads: readSet(PINNED_THREADS), groups: readSet(PINNED_GROUPS) },
  query: null,
  focusSearch: 0,
};
const listeners = new Set<() => void>();

function update(patch: Partial<ListPrefs>) {
  prefs = { ...prefs, ...patch };
  listeners.forEach((listener) => listener());
}

export const listPrefs = {
  get: () => prefs,
  subscribe(listener: () => void) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
  setQuery(query: string | null) {
    update({ query });
  },
  openSearch() {
    update({ query: prefs.query ?? "", focusSearch: prefs.focusSearch + 1 });
  },
  /** A request already answered: the field drawn again must not take the focus for it. */
  dropSearchFocus() {
    if (prefs.focusSearch > 0) update({ focusSearch: 0 });
  },
  pinThread(id: ThreadId, existing: ReadonlySet<string> | null) {
    const threads = togglePin(prefs.pins.threads, id, existing);
    saveJson(PINNED_THREADS, [...threads]);
    update({ pins: { ...prefs.pins, threads } });
  },
  pinGroup(key: string, existing: ReadonlySet<string> | null) {
    const groups = togglePin(prefs.pins.groups, key, existing);
    saveJson(PINNED_GROUPS, [...groups]);
    update({ pins: { ...prefs.pins, groups } });
  },
};

export function useListPrefs<T>(select: (prefs: ListPrefs) => T): T {
  return useSyncExternalStore(listPrefs.subscribe, () => select(prefs));
}
