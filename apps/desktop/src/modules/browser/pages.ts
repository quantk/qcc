// The pages of the window's threads, each with a tab in the side panel: which are loaded, where the
// one shown stands, and what is open over it. The rules are in `state/browser.ts`.

import { useSyncExternalStore } from "react";

import {
  type BrowserProfiles,
  type PageAgent,
  type PageOpened,
  type PageRef,
  type PageState,
  type ThreadAgent,
  type ThreadPages,
  browser,
  pageOf,
  profiles as profilesApi,
} from "../../api/browser";
import type { Thread } from "../../api/protocol.gen";
import {
  type Fitted,
  type KeptPages,
  type PageId,
  type PageSize,
  type Room,
  type SavedPage,
  type SavedPages,
  MAX_TABS,
  NEW_PAGE,
  NO_PAGES,
  NO_PROFILES,
  chosenProfile,
  cookieJar,
  fitPage,
  keptPages,
  moveServed,
  pageId,
  pageRef,
  parsePages,
  projectKey,
  sameAddress,
  servedOrigin,
} from "../../state/browser";
import { store } from "../../state/store";
import { sentPage } from "../../state/threadNotes";
import { holdsNothing } from "../../../electron/shared.mjs";
import { placementOf, standsByItself } from "../../state/blocks";
import { type ClosedTab, PAGE_TAB, openPages, openTabId, pageTab, tabsOf } from "../../state/openTabs";
import { showThreadBlock } from "../../ui/blocks";
import { ui } from "../../ui/registry";
import { errorMessage } from "../../util/format";
import { readJson, saveJson } from "../../util/storage";

export const BROWSER_BLOCK = "browser.page";
const SAVED = "qcc.browser-pages";

/**
 * An element with a page in it. It begins blank and is led on once it is known whose it is.
 * `made`: for an agent, whose address the main process loads itself.
 */
export type LoadedPage = { id: PageId; key: string; partition: string; jar: string; made: boolean; apart?: false };

/** A page in a window of its own, which the main process has made: there is no element of it here. */
type ApartPage = { id: PageId; jar: string; apart: true };

/** What is open over a page. */
export type Tools = { picking: boolean; finding: boolean; errors: boolean };

const NO_TOOLS: Tools = { picking: false, finding: false, errors: false };

/** Where the browser's block is drawn. */
type Place = { id: PageId; room: Room };

/** A picture of the window where a page stands, from the corner of the page's frame. */
export type Still = { url: string; left: number; top: number; width: number; height: number };

/** How a page is drawn while its picture is taken. `full`: at its own size, though shown scaled. */
export type Drawing = { still: Still | null; full: boolean };

type State = {
  saved: SavedPages;
  /** In the order they were loaded: moving an element in the document would load its page anew. */
  loaded: readonly (LoadedPage | ApartPage)[];
  pages: Readonly<Record<string, PageState>>;
  place: Place | null;
  tools: Readonly<Record<string, Tools>>;
  drawing: Readonly<Record<string, Drawing>>;
  /** By thread, those whose agents use pages, or wait for the user to allow a site. All else here goes by `PageId`. */
  agents: Readonly<Record<string, ThreadAgent>>;
  /** What is written to go with handing a page back: the line it is typed in comes and goes with the view. */
  handBackNotes: Readonly<Record<string, string>>;
  /** Pages that are drawn though nobody sees them. */
  awake: ReadonlySet<PageId>;
  /** Pages of served files whose server cannot be started again, with why. */
  unserved: Readonly<Record<string, string>>;
  profiles: BrowserProfiles;
};

let state: State = { saved: parsePages(readJson(SAVED)), loaded: [], pages: {}, place: null, tools: {}, drawing: {}, agents: {}, handBackNotes: {}, awake: new Set(), unserved: {}, profiles: NO_PROFILES };
/** The pages shown, the latest first. */
let recent: readonly PageId[] = [];
/** The web contents of each page: news of one that was replaced is dropped. */
const contents = new Map<string, number>();
const loading = new Set<string>();
/** Who waits for a page to have its element. */
const binding = new Map<string, { bound: () => void; failed: (error: unknown) => void }>();
const watchers = new Set<() => void>();
let counter = 0;
/** No page is loaded before it is known with whose cookies. */
let known: () => void;
const profilesKnown = new Promise<void>((done) => (known = done));

function set(patch: Partial<State>): void {
  if (patch.saved && patch.saved !== state.saved) saveJson(SAVED, patch.saved);
  state = { ...state, ...patch };
  if (patch.saved) keepServers();
  for (const watcher of watchers) watcher();
}

function watch(watcher: () => void): () => void {
  watchers.add(watcher);
  return () => watchers.delete(watcher);
}

/** `select` must give the same value for the same state. */
export function usePages<T>(select: (state: State) => T): T {
  return useSyncExternalStore(watch, () => select(state));
}

/** The state as it is now, for what is not drawn. */
export const getPages = (): State => state;
export const browserProfiles = (): BrowserProfiles => state.profiles;
export const keptOf = (from: State, thread: string): KeptPages => from.saved[thread] ?? NO_PAGES;
export const savedPage = (from: State, id: PageId): SavedPage => {
  const { thread, page } = pageRef(id);
  return keptOf(from, thread).pages[page] ?? NEW_PAGE;
};
export const toolsOf = (from: State, id: PageId): Tools => from.tools[id] ?? NO_TOOLS;
export const isApart = (from: State, id: PageId): boolean => savedPage(from, id).apart;

/** The address a page has now, or had when it was let go. */
export const addressOf = (from: State, id: PageId): string => {
  const { url, apart } = savedPage(from, id);
  return apart ? (from.pages[id]?.url ?? "") : url;
};

function keep(thread: string, patch: Partial<KeptPages>): void {
  const current = keptOf(state, thread);
  const next = { ...current, ...patch };
  if (JSON.stringify(next) !== JSON.stringify(current)) set({ saved: { ...state.saved, [thread]: next } });
}

function save(id: PageId, patch: Partial<SavedPage>): void {
  const { thread, page } = pageRef(id);
  const { pages, next } = keptOf(state, thread);
  keep(thread, { pages: { ...pages, [page]: { ...savedPage(state, id), ...patch } }, next: Math.max(next, Number(page) + 1) });
}

function without<T>(record: Readonly<Record<string, T>>, keys: ReadonlySet<string>): Readonly<Record<string, T>> {
  if (![...keys].some((key) => key in record)) return record;
  return Object.fromEntries(Object.entries(record).filter(([key]) => !keys.has(key)));
}

// ----- files of threads' folders, served to the browser (`electron/fileServers.cts`) -----

/** The origins last named to the app, as one string; null before any. */
let needed: string | null = null;

/** A file server stays while a tab of its own is there, or one that shows a page of its. */
function keepServers(seen: readonly string[] = []): void {
  const origins = new Set<string>();
  for (const thread of Object.keys(state.saved)) {
    for (const id of pagesOf(thread)) {
      const { url, served } = savedPage(state, id);
      for (const origin of [servedOrigin(url), served?.origin]) if (origin) origins.add(origin);
    }
  }
  const list = [...origins].sort();
  if (list.join() === needed && seen.length === 0) return;
  needed = list.join();
  browser.keepServers(list, seen).catch((error) => console.error("the browser's file servers:", error));
}

const portOf = (origin: string): number => Number(new URL(origin).port);

/**
 * A tab that comes to a served page by itself, as one a link opened, is brought back after a
 * restart as the tab it came from is.
 */
function servedAt(id: PageId, url: string): Partial<SavedPage> {
  const origin = servedOrigin(url);
  if (!origin || savedPage(state, id).served?.origin === origin) return {};
  const all = Object.values(state.saved).flatMap((kept) => Object.values(kept.pages));
  const served = all.find((each) => each.served?.origin === origin)?.served;
  return served ? { served } : {};
}

/** Starts the server a saved page is from, which did not outlive the app or its own tabs. */
async function serveAgain(id: PageId): Promise<void> {
  const { url, served } = savedPage(state, id);
  if (!served || servedOrigin(url) !== served.origin) return;
  const again = await browser.serveFile(pageRef(id).thread, served.file, portOf(served.origin));
  if (again.origin !== served.origin) set({ saved: moveServed(state.saved, served.origin, again.origin) });
  keepServers([again.origin]);
}

/** Tries again to serve a page whose server could not be started. */
export function serveAnew(id: PageId): void {
  void load(id);
}

/**
 * Shows a file of the thread's folder as a web server would, so that its styles and scripts work:
 * in the tab that has it, loaded anew, or in one more.
 */
export async function openFile(thread: string, file: string): Promise<void> {
  const known = pagesOf(thread).map((id) => savedPage(state, id).served).find((served) => served?.file === file);
  const { url, origin } = await browser.serveFile(thread, file, known ? portOf(known.origin) : undefined);
  const pages = pagesOf(thread).filter((id) => !isApart(state, id));
  const there =
    pages.find((id) => sameAddress(addressOf(state, id), url)) ?? pages.find((id) => savedPage(state, id).served?.file === file);
  const id = there ?? pages.find(isEmpty) ?? nextId(thread);
  const shown = addressOf(state, id);
  const drawn = contents.has(id);
  save(id, { served: { file, origin } });
  if (!there) openPage(id, url);
  showPage(id);
  // An agent at work there is not disturbed.
  if (there && agentOf(state, id)?.control !== "agent") {
    if (!sameAddress(shown, url)) goTo(id, url);
    else if (drawn) pageOf(pageRef(id)).go("reload").catch(fail);
  }
  keepServers([origin]);
}

// ----- the tabs of a thread -----

/** The tabs say which pages a thread has, also while the browser stands elsewhere and they are not shown. */
export const pagesOf = (thread: string): PageId[] => openPages(tabsOf(store().getState().threadTabs, thread)).map((page) => pageId({ thread, page }));

const nextId = (thread: string): PageId => {
  const { next } = keptOf(state, thread);
  return pageId({ thread, page: String(Math.max(next, ...pagesOf(thread).map((id) => Number(pageRef(id).page) + 1))) });
};

/** Of what sites and agents open there is an end; the user may have as many tabs as they like. */
function assertRoom(thread: string): void {
  if (pagesOf(thread).length >= MAX_TABS) throw new Error(`this thread has ${MAX_TABS} pages open already; close some first`);
}

const isEmpty = (id: PageId): boolean => ["", "about:blank"].includes(addressOf(state, id)) && !isApart(state, id);

/** For the "+" menu: a tab to write an address in, the one there is or one more. */
export function emptyTab(thread: string): ClosedTab {
  const id = pagesOf(thread).find(isEmpty) ?? nextId(thread);
  save(id, {});
  return pageTab(pageRef(id).page);
}

/** The page the browser shows where it stands by itself; one that is not there yet if the thread has none. */
export function currentPage(from: State, thread: string): PageId {
  const pages = pagesOf(thread);
  const last = pageId({ thread, page: keptOf(from, thread).last ?? "" });
  return pages.includes(last) ? last : (pages.at(-1) ?? nextId(thread));
}

/** What the user looks at in a thread, or did last. */
function lookedAt(thread: string): PageId | null {
  const { open, active } = tabsOf(store().getState().threadTabs, thread);
  const tab = pageStandsElsewhere() ? undefined : open.find(({ id }) => id === active);
  if (tab?.kind === PAGE_TAB) return pageId({ thread, page: tab.key });
  return pagesOf(thread).length === 0 ? null : currentPage(state, thread);
}

/** Brings a page into view, where the layout has the browser. */
export function showPage(id: PageId): void {
  const { thread, page } = pageRef(id);
  if (store().getState().selected !== thread) store().select(thread);
  if (!pageStandsElsewhere()) return store().openTab(thread, pageTab(page), { select: true });
  store().addTab(thread, pageTab(page));
  keep(thread, { last: page });
  showThreadBlock(BROWSER_BLOCK, thread);
}

/** The profile the pages of a thread have, or would have. */
export function profileFor(from: State, thread: Thread, threads: Readonly<Record<string, Thread>>): string {
  return chosenProfile(from.profiles, thread.id, projectKey(thread, threads));
}

function jarOf(thread: Thread): string {
  const { threads } = store().getState();
  return cookieJar(profileFor(state, thread, threads), projectKey(thread, threads));
}

/** Lets pages go; their addresses stay. A window of its own closes with that. */
function unload(ids: ReadonlySet<PageId>): void {
  const gone = state.loaded.filter(({ id }) => ids.has(id));
  if (gone.length === 0) return;
  for (const { id, apart } of gone) {
    contents.delete(id);
    binding.get(id)?.failed("the page was closed");
    if (apart) browser.letGo(pageRef(id)).catch(fail);
  }
  set({
    loaded: state.loaded.filter(({ id }) => !ids.has(id)),
    pages: without(state.pages, ids),
    tools: without(state.tools, ids),
    awake: new Set([...state.awake].filter((id) => !ids.has(id))),
  });
}

/** An agent is at work there or the user in place of it, or a window has its opener there. */
function isUsed(id: PageId): boolean {
  const { thread } = pageRef(id);
  const page = state.loaded.find((each) => each.id === id);
  return (
    state.awake.has(id) ||
    agentOf(state, id) !== null ||
    page?.apart === true ||
    state.loaded.some((other) => other.apart && pageRef(other.id).thread === thread)
  );
}

function trim(): void {
  const loaded = state.loaded.map(({ id }) => id);
  const kept = keptPages(loaded, recent, new Set(loaded.filter(isUsed)));
  unload(new Set(loaded.filter((id) => !kept.has(id))));
}

function fail(error: unknown): void {
  store().showError(`The browser: ${errorMessage(error)}`);
}

async function load(id: PageId, made = false): Promise<void> {
  const thread = store().getState().threads[pageRef(id).thread];
  if (!thread || loading.has(id)) return;
  loading.add(id);
  try {
    await profilesKnown;
    if (id in state.unserved) set({ unserved: without(state.unserved, new Set([id])) });
    try {
      await serveAgain(id);
    } catch (error) {
      set({ unserved: { ...state.unserved, [id]: errorMessage(error) } });
      unload(new Set([id]));
      if (made) throw error;
      return;
    }
    const jar = jarOf(thread);
    const partition = await browser.prepare(jar);
    const page: LoadedPage = { id, key: `page-${++counter}`, partition, jar, made };
    contents.delete(id);
    set({
      loaded: [...state.loaded.filter((each) => each.id !== id), page],
      pages: without(state.pages, new Set([id])),
    });
    trim();
  } catch (error) {
    // Not to be tried again by itself.
    unload(new Set([id]));
    if (made) throw error;
    fail(error);
  } finally {
    loading.delete(id);
  }
  // Another profile was chosen meanwhile, or the tab was closed.
  if (!pagesOf(thread.id).includes(id)) unload(new Set([id]));
  followProfiles();
}

/**
 * Pages whose threads have other cookies now are made anew: an element keeps the partition it began
 * with. The one in view goes to the address it had; the others wait until they are shown. A window of
 * its own closes, as the page it speaks with is gone.
 */
function followProfiles(): void {
  const { threads } = store().getState();
  const jarNow = (id: PageId) => {
    const thread = threads[pageRef(id).thread];
    return thread && jarOf(thread);
  };
  const old = state.loaded.filter(({ id, jar }) => !loading.has(id) && jarNow(id) !== undefined && jarNow(id) !== jar);
  const shown = (id: PageId) => state.place?.id === id || state.awake.has(id);
  const again = old.filter(({ id, apart }) => !apart && shown(id) && addressOf(state, id) !== "");
  unload(new Set(old.filter((page) => !again.includes(page)).map(({ id }) => id)));
  for (const { id } of again) {
    binding.get(id)?.failed("the page has another profile now");
    setTools(id, { picking: false, finding: false, errors: false });
    void load(id);
  }
}

function goTo(id: PageId, url: string): void {
  save(id, { url });
  if (contents.has(id)) pageOf(pageRef(id)).load(url).catch(fail);
  // One being made goes to the address saved last once it is there (`bindPage`).
  else if (!state.loaded.some((page) => page.id === id)) void load(id);
}

/** The user leads a tab to an address, one `toAddress` gave: it is theirs from then on, whoever has opened it. */
export function openPage(id: PageId, url: string): void {
  const { thread, page } = pageRef(id);
  store().addTab(thread, pageTab(page));
  save(id, { own: false });
  goTo(id, url);
}

/** Opens a link of a thread and brings its page into view: the one that is there already, or one more. */
export function openLink(thread: string, url: string): void {
  const pages = pagesOf(thread).filter((id) => !isApart(state, id));
  const there = pages.find((id) => sameAddress(addressOf(state, id), url));
  if (there) {
    showPage(there);
    // Another place on the same page: it only scrolls there.
    if (new URL(url).hash !== "" && addressOf(state, there) !== url && contents.has(there) && !agentOf(state, there)) goTo(there, url);
    return;
  }
  const id = pages.find(isEmpty) ?? nextId(thread);
  openPage(id, url);
  showPage(id);
}

/** A page the user is at has asked for a tab more. */
function openFromPage({ thread, url, background }: PageOpened): void {
  try {
    assertRoom(thread);
  } catch (error) {
    return fail(error);
  }
  const id = nextId(thread);
  // Out of view it is loaded too, and not let go for having never been shown.
  recent = [...recent.slice(0, 1), id, ...recent.slice(1)];
  openPage(id, url);
  if (!background && store().getState().selected === thread) showPage(id);
}

/** The user has placed the browser where it needs no tab: its tabs are not shown then. */
export function pageStandsElsewhere(): boolean {
  const block = ui.getSnapshot().blocks.find(({ id }) => id === BROWSER_BLOCK);
  return block !== undefined && standsByItself(placementOf(block, store().getState().blockLayout));
}

/** The user has closed the tab: the page goes, its address stays for when it is opened again. */
export function closePage(id: PageId): void {
  const gone = () => unload(new Set([id]));
  // Whoever works with the page is told why it is gone before it is.
  browser.close(pageRef(id)).then(gone, (error) => {
    gone();
    fail(error);
  });
}

/** For the agent, which closes what it has opened. Not what the user looks at, or will on coming back. */
export function closeForAgent(ref: PageRef): boolean {
  const id = pageId(ref);
  const { active } = tabsOf(store().getState().threadTabs, ref.thread);
  if (state.place?.id === id || active === openTabId(PAGE_TAB, ref.page)) return false;
  forgetPage(id);
  return true;
}

function forgetPage(id: PageId): void {
  const { thread, page } = pageRef(id);
  store().dropTabs(thread, [openTabId(PAGE_TAB, page)]);
  unload(new Set([id]));
  const { pages, last } = keptOf(state, thread);
  keep(thread, { pages: without(pages, new Set([page])), last: last === page ? null : last });
}

/** A page's place is drawn, in `room`; the page comes back if it was let go. */
export function showPlace(thread: Thread, id: PageId, room: Room): void {
  const last = state.place;
  const first = last?.id !== id;
  if (first) recent = [id, ...recent.filter((each) => each !== id)].slice(0, 50);
  if (first || last.room.width !== room.width || last.room.height !== room.height) set({ place: { id, room } });
  if (!first) return;
  if (pagesOf(thread.id).includes(id)) keep(thread.id, { last: pageRef(id).page });
  const page = state.loaded.find((each) => each.id === id);
  const url = addressOf(state, id);
  // A thread moved to another project gets that one's cookies.
  if (url !== "" && !isApart(state, id) && page?.jar !== jarOf(thread)) void load(id);
  else trim();
}

export function leavePlace(id: PageId): void {
  if (state.place?.id !== id) return;
  set({ place: null });
  setTools(id, { picking: false });
}

export function setTools(id: PageId, patch: Partial<Tools>): void {
  const current = toolsOf(state, id);
  const next = { ...current, ...patch };
  if (next.picking === current.picking && next.finding === current.finding && next.errors === current.errors) return;
  set({ tools: { ...state.tools, [id]: next } });
}

export function setSize(id: PageId, size: PageSize, expanded: boolean): void {
  save(id, expanded ? { expandedSize: size } : { chosenSize: size });
}

export function setScheme(id: PageId, scheme: SavedPage["scheme"]): void {
  save(id, { scheme });
  if (contents.has(id)) pageOf(pageRef(id)).setScheme(scheme).catch(fail);
}

export function shownSize(from: State, id: PageId, expanded: boolean): PageSize {
  const page = savedPage(from, id);
  return expanded ? page.expandedSize : (page.chosenSize ?? from.profiles.size);
}

/** How the page shown stands in its place. */
export function fittedIn(place: Place | null, size: PageSize): Fitted {
  return fitPage(size, place?.room ?? { width: 1, height: 1 });
}

export const isExpanded = (thread: string): boolean => store().getState().expanded[thread] ?? false;

/** Of a page as it stands now; 1 for one that is not shown. */
export function drawnScale(id: PageId): number {
  if (state.place?.id !== id) return 1;
  return fittedIn(state.place, shownSize(state, id, isExpanded(pageRef(id).thread))).scale;
}

export function setDrawing(id: PageId, drawing: Drawing | null): void {
  const others = without(state.drawing, new Set([id]));
  set({ drawing: drawing ? { ...others, [id]: drawing } : others });
}

/** The page is there to be looked at, not failed, crashed or yet to come. */
export function hasView(page: PageState | undefined): boolean {
  return page !== undefined && page.failure === null && !page.crashed;
}

/** An element has its page. */
export async function bindPage(page: LoadedPage, webContents: number): Promise<void> {
  const { id, made } = page;
  if (contents.get(id) === webContents || !state.loaded.includes(page)) return;
  contents.set(id, webContents);
  const control = pageOf(pageRef(id));
  try {
    await browser.bind(pageRef(id), webContents);
    const { url, scheme } = savedPage(state, id);
    if (scheme !== "system") await control.setScheme(scheme);
    if (!made && url !== "") await control.load(url);
    binding.get(id)?.bound();
  } catch (error) {
    if (made) binding.get(id)?.failed(error);
    else fail(error);
  }
}

// ----- agents at work on pages (`electron/agent.cts`) -----

export const threadAgent = (from: State, thread: string): ThreadAgent | null => from.agents[thread] ?? null;

export function agentOf(from: State, id: PageId): PageAgent | null {
  const { thread, page } = pageRef(id);
  return threadAgent(from, thread)?.pages.find((each) => each.page === page) ?? null;
}

export function setAgent(agent: ThreadAgent): void {
  const { thread, question } = agent;
  const idOf = ({ page }: PageAgent) => pageId({ thread, page });
  // With the line go the field and the keys that could still write into it, all before another event.
  const dismissed = agent.pages.filter((page) => holdsNothing(page, handBackNote(state, idOf(page))));
  const pages = agent.pages.filter((page) => !dismissed.includes(page));
  const others = without(state.agents, new Set([thread]));
  // A note was for this time the user had the page.
  const noted = new Set(pages.filter(({ control }) => control === "user").map(idOf));
  const over = Object.keys(state.handBackNotes).filter((id) => pageRef(id).thread === thread && !noted.has(id));
  set({
    agents: pages.length > 0 || question ? { ...others, [thread]: { ...agent, pages } } : others,
    handBackNotes: without(state.handBackNotes, new Set(over)),
  });
  for (const { page } of dismissed) browser.dismiss({ thread, page }).catch(fail);
}

export const handBackNote = (from: State, id: PageId): string => from.handBackNotes[id] ?? "";

export function setHandBackNote(id: PageId, note: string): void {
  set({ handBackNotes: { ...state.handBackNotes, [id]: note } });
}

export function setAgents(agents: readonly ThreadAgent[]): void {
  set({ agents: {} });
  agents.forEach(setAgent);
}

/** The user has left the field of the note: an empty one that only held the line takes it away. */
export function leaveHandBackNote(id: PageId): void {
  const [agent, own] = [threadAgent(state, pageRef(id).thread), agentOf(state, id)];
  if (agent && own && holdsNothing(own, handBackNote(state, id))) setAgent(agent);
}

/** The pages of a thread as an agent's command finds them. */
export function pagesFor(threadId: string): ThreadPages {
  const { threads } = store().getState();
  const thread = threads[threadId];
  if (!thread || thread.archived) throw new Error("the app does not know this thread");
  const jar = jarOf(thread);
  const ids = pagesOf(threadId);
  const pages = ids.map((id) => ({
    page: pageRef(id).page,
    url: addressOf(state, id),
    loaded: contents.has(id) && state.loaded.some((each) => each.id === id && each.jar === jar),
    own: savedPage(state, id).own,
  }));
  const shown = lookedAt(threadId);
  const card = sentPage(threadId);
  return { project: projectKey(thread, threads), pages, shown: shown && pageRef(shown).page, card };
}

/** Resolves to a page once it has its element: blank if it is new, for `url` to be loaded into. Null for one more tab. */
export async function makePage(thread: string, page: string | null, url: string): Promise<string> {
  if (page === null) assertRoom(thread);
  const id = page === null ? nextId(thread) : pageId({ thread, page });
  save(id, { url, ...(page === null && { own: true }) });
  const ref = pageRef(id);
  // The user finds the page there, and is not taken to it.
  store().addTab(thread, pageTab(ref.page));
  if (pagesFor(thread).pages.find((each) => each.page === ref.page)?.loaded) return ref.page;
  // Not let go for having never been shown.
  wakePage(id);
  const bound = new Promise<void>((done, fail) => binding.set(id, { bound: done, failed: fail }));
  try {
    await load(id, true);
    await bound;
  } finally {
    binding.delete(id);
  }
  return ref.page;
}

/** Gives a page that has a window of its own a tab to stand for it. */
export async function adoptPage(threadId: string, webContents: number, own: boolean): Promise<string> {
  const thread = store().getState().threads[threadId];
  if (!thread) throw new Error("the app does not know this thread");
  assertRoom(threadId);
  const id = nextId(threadId);
  const ref = pageRef(id);
  save(id, { own, apart: true });
  store().addTab(threadId, pageTab(ref.page));
  contents.set(id, webContents);
  set({ loaded: [...state.loaded, { id, jar: jarOf(thread), apart: true }] });
  await browser.bind(ref, webContents);
  return ref.page;
}

/** Whether the page is in view. */
export function wakePage(id: PageId): boolean {
  const shown = state.place?.id === id;
  recent = [...recent.slice(0, 1), id, ...recent.slice(1).filter((each) => each !== id)].slice(0, 50);
  if (!state.awake.has(id)) set({ awake: new Set(state.awake).add(id) });
  return shown;
}

export function sleepPage(id: PageId): void {
  if (!state.awake.has(id)) return;
  set({ awake: new Set([...state.awake].filter((each) => each !== id)) });
}

/** Of the profile the thread's pages have. */
export function clearData(thread: Thread): void {
  browser.clear(jarOf(thread)).then(() => store().notify("The browser data is cleared."), fail);
}

export function chooseProfile(thread: Thread, profile: string, scope: "thread" | "project"): void {
  profilesApi.choose(thread.id, projectKey(thread, store().getState().threads), profile, scope).catch(fail);
}

/** Pages of threads that are archived or gone go with them. */
function forgetGone(): void {
  const { threads, settings, daemon } = store().getState();
  // The threads are listed by the time the settings are there.
  if (daemon.status !== "connected" || settings === null) return;
  const isGone = (id: string) => !threads[id] || threads[id].archived;
  const choices = Object.keys(state.profiles.threads).filter(isGone);
  if (choices.length > 0) profilesApi.forgetThreads(choices).catch((error) => console.error("the browser's profiles:", error));
  const gone = new Set(Object.keys(state.saved).filter(isGone));
  if (gone.size === 0) return;
  unload(new Set(state.loaded.map(({ id }) => id).filter((id) => gone.has(pageRef(id).thread))));
  set({ saved: without(state.saved, gone) });
}

/**
 * At start: windows of their own have not outlived the app, and what has no tab any more, not even
 * among those closed lately, is forgotten.
 */
function settleTabs(): void {
  const elsewhere = pageStandsElsewhere();
  const saved: Record<string, KeptPages> = {};
  for (const [thread, kept] of Object.entries(state.saved)) {
    const apart = Object.keys(kept.pages).filter((page) => kept.pages[page]!.apart);
    store().dropTabs(thread, apart.map((page) => openTabId(PAGE_TAB, page)));
    // Where the browser stood by itself its page had no tab.
    if (elsewhere) for (const [page, { url }] of Object.entries(kept.pages)) if (url !== "" && !apart.includes(page)) store().addTab(thread, pageTab(page));
    const tabs = tabsOf(store().getState().threadTabs, thread);
    const known = new Set([...openPages(tabs), ...openPages({ open: tabs.closed as typeof tabs.open })]);
    saved[thread] = { ...kept, pages: Object.fromEntries(Object.entries(kept.pages).filter(([page]) => known.has(page))) };
  }
  set({ saved });
}

/** Follows the pages and the threads; returns how to stop. */
export function startPages(): () => void {
  settleTabs();
  const stopPages = browser.onPage((page) => {
    const id = pageId(page);
    if (contents.get(id) !== page.contents) return;
    set({ pages: { ...state.pages, [id]: page } });
    if (/^https?:/.test(page.url) && !isApart(state, id)) save(id, { url: page.url, ...servedAt(id, page.url) });
  });
  const stopOpen = browser.onOpen(openFromPage);
  const stopGone = browser.onGone((ref) => forgetPage(pageId(ref)));
  const profilesCame = (profiles: BrowserProfiles) => {
    set({ profiles });
    known();
    followProfiles();
  };
  const stopProfiles = profilesApi.onChange(profilesCame);
  profilesApi.get().then(profilesCame, fail);
  let { threads, threadTabs } = store().getState();
  const stopStore = store().subscribe(() => {
    const next = store().getState();
    if (next.threadTabs !== threadTabs) {
      threadTabs = next.threadTabs;
      keepServers();
    }
    if (next.threads === threads) return;
    threads = next.threads;
    forgetGone();
  });
  keepServers();
  const stopTabs = store().onTabsClosed((thread, closed) => {
    for (const { kind, key } of closed) {
      if (kind !== PAGE_TAB) continue;
      // Where the browser stands by itself its tabs are not shown, so it was not them the user meant.
      if (pageStandsElsewhere()) store().addTab(thread, pageTab(key));
      else closePage(pageId({ thread, page: key }));
    }
  });
  return () => {
    stopTabs();
    stopOpen();
    stopGone();
    stopPages();
    stopProfiles();
    stopStore();
  };
}
