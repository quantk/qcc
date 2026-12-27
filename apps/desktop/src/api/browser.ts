// The narrow door to the pages of the in-app browser. Everything but the element that shows a
// page (`modules/browser/PageView.tsx`) speaks to it through this, so that what stands behind it,
// today Electron's `<webview>`, can be replaced.

import type {
  AgentRule,
  AllowedSite,
  BrowserProfile,
  BrowserProfiles,
  ColorScheme,
  ImportReport,
  ImportSites,
  ImportSource,
  LinkRule,
  MissedReason,
  PageAgent,
  PageKey,
  PageOpened,
  PageRef,
  PageState,
  Picture,
  ServedFile,
  SiteAnswer,
  SitePermission,
  SiteQuestion,
  ThreadAgent,
  ThreadPage,
  ThreadPages,
  WindowRequest,
} from "../../electron/bridge.cjs";
import type { Box, Inspected } from "../../electron/inspect.cjs";
import { errorMessage } from "../util/format";
import { invoke, subscribe } from "./invoke";

export type {
  AgentRule, AllowedSite, BrowserProfile, BrowserProfiles, ImportReport, ImportSites, ImportSource, LinkRule, MissedReason,
  Box, ColorScheme, Inspected, PageAgent, PageKey, PageOpened, PageRef, PageState, Picture, ServedFile, SiteAnswer, SitePermission, SiteQuestion, ThreadAgent, ThreadPage, ThreadPages, WindowRequest,
};

export type PageMove = "back" | "forward" | "reload" | "reload-all" | "stop";

/** Points and boxes are fractions of the page's viewport, whatever its size and scale. */
export interface PageControl {
  load(url: string): Promise<void>;
  go(move: PageMove): Promise<void>;
  /** An empty text ends the search. `next`: another match of the same text. */
  find(text: string, options?: { forward?: boolean; next?: boolean }): Promise<void>;
  setScheme(scheme: ColorScheme): Promise<void>;
  toggleDevTools(): Promise<void>;
  inspect(x: number, y: number): Promise<Inspected | null>;
  /** The file a development build says the element there comes from, as the build names it. */
  source(x: number, y: number): Promise<string | null>;
  scroll(x: number, y: number, byX: number, byY: number): Promise<void>;
  /** Resolves once the page has drawn what it was last asked for. */
  drawn(): Promise<void>;
  /** Only of a page that is drawn, and as sharp as it is drawn: `modules/browser/capture.ts` takes it in full. */
  capture(box?: Box): Promise<Picture>;
  clearProblems(): Promise<void>;
}

/** The page of a tab; every call fails while it is not loaded. */
export function pageOf({ thread, page }: PageRef): PageControl {
  const ask = <T>(command: string, args: Record<string, unknown> = {}) => invoke<T>(command, { thread, page, ...args });
  return {
    load: (url) => ask("browser_load", { url }),
    go: (action) => ask("browser_go", { action }),
    find: (text, { forward = true, next = false } = {}) => ask("browser_find", { text, forward, next }),
    setScheme: (scheme) => ask("browser_scheme", { scheme }),
    toggleDevTools: () => ask("browser_devtools"),
    inspect: (x, y) => ask("browser_inspect", { x, y }),
    source: (x, y) => ask("browser_source", { x, y }),
    scroll: (x, y, byX, byY) => ask("browser_scroll", { x, y, byX, byY }),
    drawn: () => ask("browser_drawn"),
    capture: (box) => ask("browser_capture", { box: box ?? null }),
    clearProblems: () => ask("browser_clear_problems"),
  };
}

export const browser = {
  /**
   * The address at which a file of the thread's folder is served to the browser, with what it
   * names beside it. `port`: the one the folder's server had before.
   */
  serveFile: (thread: string, path: string, port?: number) => invoke<ServedFile>("files_serve", { thread, path, port }),
  /** Which origins tabs need: the file servers of no other stay. `seen`: those just given. */
  keepServers: (origins: readonly string[], seen: readonly string[]) => invoke<void>("files_keep", { origins, seen }),
  /** Sets up a set of cookies and storage (`cookieJar`); resolves to its partition. */
  prepare: (jar: string) => invoke<string>("browser_prepare", { jar }),
  /** Forgets everything sites have kept in a jar, and reloads its pages. */
  clear: (jar: string) => invoke<void>("browser_clear", { jar }),
  /** Says which tab the page is of that an element or a window shows, by the id of its web contents. */
  bind: ({ thread, page }: PageRef, contents: number) => invoke<void>("browser_bind", { thread, page, contents }),
  /** What a part of the window looks like; `part` is in the screen's pixels. */
  still: (part: Box) => invoke<Picture>("browser_still", { box: part }),
  /** The keys pages give up to the window; they come back through `onKey`. */
  setShortcuts: (shortcuts: readonly string[]) => invoke<void>("browser_shortcuts", { shortcuts }),
  onPage: (handler: (page: PageState) => void) => subscribe("browser-page", handler),
  onKey: (handler: (key: PageKey) => void) => subscribe("browser-key", handler),
  /** Agents at work on pages, as they are now; what changes comes through `onAgent`. */
  agents: () => invoke<ThreadAgent[]>("browser_agents"),
  onAgent: (handler: (agent: ThreadAgent) => void) => subscribe("browser-agent", handler),
  /** A page the user is at asks for a tab more. */
  onOpen: (handler: (opened: PageOpened) => void) => subscribe("browser-open", handler),
  /** A page that had a window of its own is gone. */
  onGone: (handler: (page: PageRef) => void) => subscribe("browser-gone", handler),
  showWindow: ({ thread, page }: PageRef) => invoke<void>("browser_show_window", { thread, page }),
  /** Presses a key in a page, for the user, whose key came to the window instead. */
  press: ({ thread, page }: PageRef, key: string, shift: boolean) => invoke<void>("browser_press", { thread, page, key, shift }),
  takeOver: ({ thread, page }: PageRef) => invoke<void>("browser_take_over", { thread, page }),
  /** Sends the thread a message that the page is the agent's again, with the user's `note`. */
  handBack: ({ thread, page }: PageRef, note: string) => invoke<void>("browser_hand_back", { thread, page, note }),
  /** The user closes a tab: an agent at work there is told. The element goes after this. */
  close: ({ thread, page }: PageRef) => invoke<void>("browser_close", { thread, page }),
  /** A tab is gone without the user having closed it: a window of its own goes with it. */
  letGo: ({ thread, page }: PageRef) => invoke<void>("browser_let_go", { thread, page }),
  /** Lets the line under a page go, once nothing is written there (`PageAgent.dismissible`). */
  dismiss: ({ thread, page }: PageRef) => invoke<void>("browser_dismiss", { thread, page }),
  answerSite: (thread: string, question: number, answer: SiteAnswer) =>
    invoke<void>("browser_answer_site", { thread, question, answer }),
  /** What agents may use with the profile the thread's pages have now. */
  sites: (thread: string, project: string) => invoke<SitePermission[]>("browser_sites", { thread, project }),
  revokeSite: (thread: string, project: string, { site, scope }: SitePermission) =>
    invoke<void>("browser_revoke_site", { thread, project, site, scope }),
  /** Does for the main process what only the window can; whatever `serve` throws, it is told. */
  serve: (serve: (request: WindowRequest) => Promise<unknown>) =>
    subscribe<{ id: number; request: WindowRequest }>("browser-ask", ({ id, request }) => {
      serve(request)
        .then((value) => ({ value }), (error: unknown) => ({ error: errorMessage(error) }))
        .then((answer) => invoke("browser_answered", { id, ...answer }))
        .catch((error) => console.error("the browser's answer:", error));
    }),
};

/** Profiles and what is set for the browser. The main process keeps them; every change comes back through `onChange`. */
export const profiles = {
  get: () => invoke<BrowserProfiles>("browser_profiles"),
  onChange: (handler: (profiles: BrowserProfiles) => void) => subscribe("browser-profiles", handler),
  choose: (thread: string, project: string, profile: string, scope: "thread" | "project") =>
    invoke<void>("browser_choose_profile", { thread, project, profile, scope }),
  /** Drops the choices of threads that are gone. */
  forgetThreads: (threads: readonly string[]) => invoke<void>("browser_forget_threads", { threads }),
  add: (name: string) => invoke<string>("browser_new_profile", { name }),
  rename: (profile: string, name: string) => invoke<void>("browser_rename_profile", { profile, name }),
  setDefault: (profile: string) => invoke<void>("browser_default_profile", { profile }),
  setAgents: (profile: string, agents: AgentRule) => invoke<void>("browser_profile_agents", { profile, agents }),
  /** With its cookies and what was allowed with it. */
  remove: (profile: string) => invoke<void>("browser_delete_profile", { profile }),
  set: (settings: Partial<Pick<BrowserProfiles, "agents" | "links" | "size">>) => invoke<void>("browser_set", settings),
  /** By profile, how many sites have cookies there. */
  sites: () => invoke<Record<string, number>>("browser_profile_sites"),
  allowed: () => invoke<AllowedSite[]>("browser_allowed_sites"),
  disallow: ({ site, project, profile }: AllowedSite) => invoke<void>("browser_disallow_site", { site, project, profile }),
  importSources: () => invoke<ImportSource[]>("browser_import_sources"),
  importSites: ({ browser, profile }: ImportSource) => invoke<ImportSites>("browser_import_sites", { browser, profile }),
  /** `into`: the profile to bring up to date; null for a new one called `name`. */
  import: ({ browser, profile }: ImportSource, sites: "all" | readonly string[], name: string, into: string | null) =>
    invoke<ImportReport>("browser_import", { browser, profile, sites, name, into }),
};
