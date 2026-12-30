// The in-app browser as the window keeps it: the pages of each thread, how large each is drawn, which
// pages stay loaded, and what the address field makes of what was typed.

import { EACH_PROJECT, isLoopbackHost, sameAddress, toAddress } from "../../electron/shared.mjs";
import type { BrowserProfiles, ColorScheme, LinkRule, PageRef } from "../../electron/bridge.cjs";
import type { Item, Thread } from "../api/protocol.gen";
import type { ThreadOutputs } from "./liveOutput";
import { folderOf, rootOf } from "./selectors";
import type { Entry, Timeline } from "./timeline";

export { EACH_PROJECT, sameAddress, toAddress };
export { chosenProfile, cookieJar } from "../../electron/shared.mjs";

/** Until the main process has said what there is. */
export const NO_PROFILES: BrowserProfiles = {
  named: [],
  default: EACH_PROJECT,
  projects: {},
  threads: {},
  agents: true,
  links: "local",
  size: "desktop",
};

/** `fit`: as wide as there is room. The others have a width of their own and are scaled down to it. */
export type PageSize = "fit" | "desktop" | "tablet" | "phone";

export const PAGE_SIZES: readonly { id: PageSize; title: string; width: number | null }[] = [
  { id: "fit", title: "Fit", width: null },
  { id: "desktop", title: "Desktop", width: 1280 },
  { id: "tablet", title: "Tablet", width: 768 },
  { id: "phone", title: "Phone", width: 390 },
];

/** What a restart brings back. */
export type SavedPage = {
  url: string;
  /** Null until one is chosen: the size the settings name. */
  chosenSize: PageSize | null;
  /** The size while the page fills the thread's view. */
  expandedSize: PageSize;
  scheme: ColorScheme;
  /** The agent has opened it, and the user has not led it elsewhere since. */
  own: boolean;
  /** It has a window of its own, which does not outlive the app: nothing of it is brought back. */
  apart: boolean;
  /**
   * The tab has shown a file of the thread's folder, served by the app at `origin`. The server
   * does not outlive the app: by this it is started again.
   */
  served: ServedFrom | null;
};

/** `file` is relative to the thread's folder. */
export type ServedFrom = { file: string; origin: string };

/** The pages of a thread by the numbers of their tabs. */
export type KeptPages = {
  readonly pages: Readonly<Record<string, SavedPage>>;
  /** The number the next one gets: none is given twice, as the agent goes by them. */
  readonly next: number;
  /** The page shown last; null for none. */
  readonly last: string | null;
};

export type SavedPages = Readonly<Record<string, KeptPages>>;

export const NEW_PAGE: SavedPage = { url: "", chosenSize: null, expandedSize: "fit", scheme: "system", own: false, apart: false, served: null };
export const NO_PAGES: KeptPages = { pages: {}, next: 1, last: null };

/** Names a page among those of all threads. */
export type PageId = string;

export const pageId = ({ thread, page }: PageRef): PageId => `${thread}/${page}`;

export function pageRef(id: PageId): PageRef {
  const at = id.lastIndexOf("/");
  return { thread: id.slice(0, at), page: id.slice(at + 1) };
}

const isSize = (value: unknown): value is PageSize => PAGE_SIZES.some((size) => size.id === value);

type Json = Record<string, unknown>;
const isObject = (value: unknown): value is Json => typeof value === "object" && value !== null && !Array.isArray(value);

function parsePage(entry: Json): SavedPage {
  const { url, chosenSize, expandedSize, scheme, own, apart, served } = entry;
  return {
    url: typeof url === "string" && toAddress(url) === url ? url : "",
    chosenSize: isSize(chosenSize) ? chosenSize : null,
    expandedSize: isSize(expandedSize) ? expandedSize : NEW_PAGE.expandedSize,
    scheme: scheme === "light" || scheme === "dark" ? scheme : "system",
    own: own === true,
    apart: apart === true,
    served: parseServed(served),
  };
}

function parseServed(value: unknown): ServedFrom | null {
  if (!isObject(value)) return null;
  const { file, origin } = value;
  return typeof file === "string" && file !== "" && typeof origin === "string" && /^http:\/\/127\.0\.0\.1:\d{1,5}$/.test(origin)
    ? { file, origin }
    : null;
}

/** Where an address is on the app's kind of file server; null for one that is on none. */
export function servedOrigin(url: string): string | null {
  return /^http:\/\/127\.0\.0\.1:\d{1,5}(?=[/?#]|$)/.exec(url)?.[0] ?? null;
}

/** The server is at another origin now: what named the old one follows it. */
export function moveServed(saved: SavedPages, from: string, to: string): SavedPages {
  const moved = (url: string) => (servedOrigin(url) === from ? to + url.slice(from.length) : url);
  return Object.fromEntries(
    Object.entries(saved).map(([thread, kept]) => [
      thread,
      {
        ...kept,
        pages: Object.fromEntries(
          Object.entries(kept.pages).map(([page, each]) => [
            page,
            { ...each, url: moved(each.url), served: each.served?.origin === from ? { ...each.served, origin: to } : each.served },
          ]),
        ),
      },
    ]),
  );
}

const isNumber = (page: string): boolean => /^[1-9]\d{0,8}$/.test(page);

/** Anything malformed is left out rather than trusted. */
export function parsePages(value: unknown): SavedPages {
  if (!isObject(value)) return {};
  const threads: Record<string, KeptPages> = {};
  for (const [thread, entry] of Object.entries(value)) {
    if (!isObject(entry) || !isObject(entry.pages)) continue;
    const pages: Record<string, SavedPage> = {};
    for (const [page, saved] of Object.entries(entry.pages)) if (isNumber(page) && isObject(saved)) pages[page] = parsePage(saved);
    const { next, last } = entry;
    const above = Math.max(0, ...Object.keys(pages).map(Number)) + 1;
    threads[thread] = {
      pages,
      next: Number.isSafeInteger(next) ? Math.max(next as number, above) : above,
      last: typeof last === "string" && last in pages ? last : (Object.keys(pages)[0] ?? null),
    };
  }
  return threads;
}

const NAME_CHARS = 30;
const NEW_NAME = "New page";

/** The end tells long ones apart. */
const cutStart = (name: string): string => (name.length > NAME_CHARS ? `…${name.slice(1 - NAME_CHARS)}` : name);

/**
 * What the tabs of a thread are called: by the host, and where several have the same one, by the
 * first of path, title and query that only one of them has.
 */
export function pageNames(pages: readonly { page: string; url: string; title: string }[]): ReadonlyMap<string, string> {
  const read = pages.map(({ page, url, title }) => {
    if (!/^https?:/.test(url) || !URL.canParse(url)) return { page, host: NEW_NAME, told: [] };
    const { host, pathname, search, hash } = new URL(url);
    const path = `${host}${pathname}${/^#!?\/./.test(hash) ? hash : ""}`;
    return { page, host, told: [path, title, `${path}${search}`] };
  });
  return new Map(
    read.map(({ page, host, told }) => {
      const alike = read.filter((each) => each.host === host);
      if (host === NEW_NAME || alike.length === 1) return [page, host];
      const own = told.findIndex((name, at) => name !== "" && alike.filter((each) => each.told[at] === name).length === 1);
      if (own >= 0) return [page, own === 1 ? told[own]! : cutStart(told[own]!)];
      const same = alike.filter((each) => each.told[0] === told[0]);
      return [page, `${cutStart(told[0]!)} (${same.findIndex((each) => each.page === page) + 1})`];
    }),
  );
}

export function isLoopback(url: string): boolean {
  return /^https?:\/\//i.test(url) && URL.canParse(url) && isLoopbackHost(new URL(url).hostname);
}

/** Whether a click on a link of a thread opens it beside the thread. */
export function opensBeside(url: string, rule: LinkRule): boolean {
  return rule === "all" ? /^https?:\/\//i.test(url) && URL.canParse(url) : rule === "local" && isLoopback(url);
}

/** As the address field shows it while nobody types there. */
export function shortAddress(url: string): string {
  if (url === "about:blank") return "";
  return url.replace(/^https?:\/\//i, "").replace(/^([^/?#]+)\/$/, "$1");
}

/** A site by its host, with the scheme where it is not encrypted: `gitlab.com`, `http://192.168.1.5`. */
export function siteName(site: string): string {
  return site.replace(/^https:\/\//, "");
}

/** `localhost:5173`. */
export function hostOf(url: string): string {
  return URL.canParse(url) ? new URL(url).host : url;
}

/** Without a profile of its own, a page shares cookies with the threads one sees together in the sidebar, and no others. */
export function projectKey(thread: Thread, threads: Readonly<Record<string, Thread>>): string {
  const root = rootOf(thread, threads);
  return root.project ?? `folder:${folderOf(root)}`;
}

export type Room = { width: number; height: number };

/** For a page that was never shown. */
export const UNSEEN_ROOM: Room = { width: 720, height: 800 };

/** Where a page stands in the room it has: its own size, how much it is scaled, and its corner. */
export type Fitted = { width: number; height: number; scale: number; left: number; top: number; framed: boolean };

const FRAME = 12;

export function fitPage(size: PageSize, room: Room): Fitted {
  const own = PAGE_SIZES.find((each) => each.id === size)?.width ?? null;
  const whole = { width: Math.max(1, room.width), height: Math.max(1, room.height) };
  if (own === null) return { ...whole, scale: 1, left: 0, top: 0, framed: false };
  // A device smaller than a desktop stands in the room rather than filling it.
  const framed = size === "tablet" || size === "phone";
  const margin = framed ? Math.min(FRAME, whole.width / 8) : 0;
  const scale = Math.min(1, (whole.width - 2 * margin) / own);
  return {
    width: own,
    height: Math.max(1, Math.floor((whole.height - 2 * margin) / scale)),
    scale,
    left: Math.max(margin, (whole.width - own * scale) / 2),
    top: margin,
    framed,
  };
}

/**
 * How the page is scaled. Chromium draws it only in as many pixels as the scale leaves. It reckons
 * that scale with the depth too, which `preserve-3d` keeps and the screen does not show: `full` looks
 * the same and is drawn in all the page's pixels.
 */
export function pageTransform(scale: number, full: boolean): string | undefined {
  if (scale === 1) return undefined;
  if (!full) return `scale(${scale})`;
  const depth = Math.sqrt(1 - scale * scale);
  return `matrix3d(${scale}, 0, ${depth}, 0, 0, ${scale}, ${depth}, 0, 0, 0, 1, 0, 0, 0, 0, 1)`;
}

/** `1280 · 62%`, `Fit · 100%`. */
export function sizeLabel(size: PageSize, scale: number): string {
  const { title, width } = PAGE_SIZES.find((each) => each.id === size)!;
  return `${width ?? title} · ${Math.round(scale * 100)}%`;
}

/** How many pages of all threads stay loaded out of view; each is a process of its own. */
export const KEPT_PAGES = 6;

/** Of one thread. A page that opens others or an agent that forgets its own is not to fill the strip. */
export const MAX_TABS = 20;

/**
 * The pages that stay loaded: the one shown, those shown last, and those agents are at
 * work on, however many. `recent` is newest first.
 */
export function keptPages(
  loaded: readonly PageId[],
  recent: readonly PageId[],
  used: ReadonlySet<PageId> = new Set(),
  limit = KEPT_PAGES,
): ReadonlySet<PageId> {
  const rank = (page: PageId) => {
    const at = recent.indexOf(page);
    return at === -1 ? recent.length : at;
  };
  // One more than are hidden: the page shown.
  const kept = [...loaded].sort((a, b) => rank(a) - rank(b)).slice(0, limit + 1);
  return new Set([...kept, ...loaded.filter((page) => used.has(page))]);
}

const MENTIONED = 5;
/** So that a long thread does not make an empty panel slow. */
const ENTRIES_READ = 400;
const ESCAPES = /\u001b\[[0-9;]*m/g;
const LOOPBACK_ADDRESS =
  /(?<![\w.@/-])(?:https?:\/\/)?(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]|[a-z0-9-]+(?:\.[a-z0-9-]+)*\.localhost)(?::\d{2,5})?(?:\/[^\s"'`<>)\]}|\\*]*)?/gi;

/** The lines of an output such an address may be found in. */
export const LOOPBACK_LINE = /localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]/i;

/** Addresses of this machine named in a text, in order. */
export function loopbackAddresses(text: string): string[] {
  const found: string[] = [];
  for (const [match] of text.replace(ESCAPES, "").matchAll(LOOPBACK_ADDRESS)) {
    const clean = match.replace(/[.,;:!?…]+$/, "");
    // A bare `localhost` in prose names no page.
    if (!/^https?:/i.test(clean) && !/:\d/.test(clean)) continue;
    // A server that listens everywhere is reached as localhost.
    const url = toAddress(clean.replace(/0\.0\.0\.0|\[::\]/, "localhost"));
    if (url) found.push(url);
  }
  return found;
}

/** Items are replaced, never changed, and a long output is not to be read at every streamed delta. */
const printedPages = new WeakMap<Item, readonly string[]>();

function pagesOf(entry: Entry): readonly string[] {
  if (entry.kind === "user") return loopbackAddresses(entry.text);
  if (entry.kind !== "item") return [];
  const { item } = entry;
  if (item.type !== "agentMessage" && item.type !== "command") return [];
  let pages = printedPages.get(item);
  if (!pages) {
    pages = loopbackAddresses((item.type === "command" ? item.output : item.text) ?? "");
    printedPages.set(item, pages);
  }
  return pages;
}

/** The pages a thread spoke of, the latest first. */
export function mentionedPages(timeline: Timeline | undefined): string[] {
  const pages = new Set<string>();
  const entries = timeline?.entries ?? [];
  for (let index = entries.length - 1; index >= Math.max(0, entries.length - ENTRIES_READ); index--) {
    for (const url of pagesOf(entries[index]!).toReversed()) pages.add(url);
    if (pages.size >= MENTIONED) break;
  }
  return [...pages].slice(0, MENTIONED);
}

/** Pages of this machine that commands running now say they serve. */
export function servedPages(outputs: ThreadOutputs | undefined): string[] {
  const texts = Object.values(outputs ?? {}).map(({ text }) => text.slice(-20_000));
  return [...new Set(texts.flatMap(loopbackAddresses))].slice(0, MENTIONED);
}

export type Rect = { left: number; top: number; width: number; height: number };

const GAP = 8;

/** Beside `target` and inside the room: under it, else over it, else at the bottom. */
export function placeNote(target: Rect, note: Room, room: Room): { left: number; top: number } {
  const under = target.top + target.height + GAP;
  const over = target.top - GAP - note.height;
  const last = room.height - note.height - GAP;
  const top = under <= last ? under : over >= GAP ? over : last;
  const left = Math.min(target.left + target.width - note.width, room.width - note.width - GAP);
  return { left: Math.max(GAP, left), top: Math.max(GAP, top) };
}
