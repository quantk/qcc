// What the preload script puts on `window.qccDesktop`. Types only: a sandboxed preload
// cannot load modules of its own, and the frontend imports this too.

export type CommandError = { code: number; message: string; data?: unknown } | string;

/** Errors travel as values: one thrown across the context bridge keeps only its message. */
export type Reply = { ok: true; value: unknown } | { ok: false; error: CommandError };

export type EventName =
  | "daemon-state"
  | "daemon-notification"
  | "notification-clicked"
  | "browser-page"
  | "browser-key"
  | "browser-gone"
  | "browser-open"
  | "browser-agent"
  | "browser-ask"
  | "browser-profiles";

export type ColorScheme = "system" | "light" | "dark";

/** A file of a thread's folder as the in-app browser reaches it (`fileServers.cts`). */
export type ServedFile = { url: string; origin: string };

/** Where a player takes a video or a sound of a thread from (`media.cts`). */
export type MediaLink = { url: string; size: number; modified: number };

/** Why the page asked for is not there. `retrying`: it comes back by itself. */
export type PageFailure = { url: string; text: string; noAnswer: boolean; retrying: boolean };

/** An error of the console or a request that failed. Its text is the page's: never trusted. */
export type PageProblem = { id: number; kind: "console" | "request"; text: string; where: string; count: number };

/** A page of a thread. `page` is the number its tab has, also for the agent; it is never given twice. */
export type PageRef = { thread: string; page: string };

/** `browser-page`: how a page of the browser stands. */
export type PageState = PageRef & {
  /** Tells the web contents of a page from those it had before. */
  contents: number;
  url: string;
  title: string;
  loading: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  failure: PageFailure | null;
  crashed: boolean;
  devTools: boolean;
  scheme: ColorScheme;
  problems: readonly PageProblem[];
  found: { active: number; total: number } | null;
};

/** `browser-gone`: a page in a window of its own was closed, by itself or by the user. */
export type PageGone = PageRef;

/** `browser-key`: one of the window's shortcuts, pressed while a page had the focus. */
export type PageKey = PageRef & {
  type: string;
  key: string;
  code: string;
  control: boolean;
  meta: boolean;
  shift: boolean;
  alt: boolean;
  repeat: boolean;
};

/** What an agent may do with a profile's pages: ask about each site, or nothing at all. */
export type AgentRule = "ask" | "never";

/** Which links of a thread open beside it: those to this computer, all, or none. */
export type LinkRule = "local" | "all" | "none";

/** A profile of another browser. No paths: `profile` is an id of ours. */
export type ImportSource = { browser: string; browserName: string; profile: string; profileName: string };

/** A set of cookies with a name, which any thread may use. */
export type BrowserProfile = {
  id: string;
  name: string;
  /** Which of the window's icons and colors it has. */
  look: number;
  agents: AgentRule;
  /** Null for one that began empty. */
  imported: { from: ImportSource; sites: "all" | readonly string[]; at: string } | null;
};

/** `browser-profiles`: the profiles, who uses which, and what the user has set for the browser. */
export type BrowserProfiles = {
  /** Besides "Separate for each project", which is always there (`EACH_PROJECT`). */
  named: readonly BrowserProfile[];
  default: string;
  projects: Readonly<Record<string, string>>;
  threads: Readonly<Record<string, string>>;
  /** Whether agents may use the browser at all. */
  agents: boolean;
  links: LinkRule;
  /** Of a page whose thread has not chosen its own. */
  size: "fit" | "desktop" | "tablet" | "phone";
};

/**
 * Why a cookie was left behind. `apart`: of a container or of a site inside another. `bound`: only
 * the other browser itself can open it. `no-key`: the system's keyring did not give the key.
 */
export type MissedReason = "expired" | "apart" | "bound" | "no-key" | "unreadable" | "refused";

export type ImportSites = {
  sites: readonly string[];
  /** Sites that cannot be imported, as only the other browser itself can open their cookies. */
  bound: number;
};

export type ImportReport = {
  profile: string;
  sites: number;
  cookies: number;
  /** Of these, how many have no date to end on and go when qcc closes. */
  session: number;
  missed: readonly { reason: MissedReason; count: number }[];
};

/** `thread`: until the app closes. `always`: in every thread of the project with the same profile. */
export type SiteAnswer = "thread" | "always" | "deny";

export type SitePermission = { site: string; scope: "thread" | "always" };

/** A site allowed for good. */
export type AllowedSite = { site: string; project: string; profile: string };

/** An agent waits for the user to say whether it may use a site. */
export type SiteQuestion = {
  id: number;
  /** The tab it is about; null for one yet to be opened. */
  page: string | null;
  /** An origin: `https://gitlab.com`. */
  site: string;
  /** `open`: the agent named the address. `led`: the page went there. `opened`: it opens a tab there. `read`: it is there already. */
  reason: "open" | "led" | "opened" | "read";
  /** The host that led there. */
  from: string | null;
  /** The profile keeps cookies of the site. */
  cookies: boolean;
  /** The id of the profile the page has. */
  profile: string;
};

/** What the agent of a thread has to do with one of its pages. */
export type PageAgent = {
  page: string;
  /** Who acts on the page. The agent has one at a time; the user may have taken several from it. */
  control: "agent" | "user";
  /** The agent's pointer, in fractions of the page's viewport. */
  cursor: { x: number; y: number } | null;
  /** Goes up with every click, to be shown. */
  presses: number;
  /**
   * The user has the page and nothing of the agent's waits for it: it stays theirs only for what they
   * are writing to go with handing it back. With nothing written the window dismisses it.
   */
  dismissible: boolean;
};

/** `browser-agent`: what the agent of a thread has to do with its pages; those not listed are the user's alone. */
export type ThreadAgent = { thread: string; pages: readonly PageAgent[]; question: SiteQuestion | null };

/** `browser-ask`: what the main process needs of the window to run an agent's command. */
export type WindowRequest =
  /** Of a thread and its pages: `ThreadPages`. */
  | { ask: "pages"; thread: string }
  /**
   * Have the element of a page, blank if it is new, and keep the address: the page. `page`: null for
   * a tab more, which is the agent's own and is not shown to the user.
   */
  | { ask: "make"; thread: string; page: string | null; url: string }
  /** Have a tab for a page that has a window of its own already: the page. */
  | { ask: "adopt"; thread: string; contents: number; own: boolean }
  /** Close a tab the user is not looking at: whether it was. */
  | { ask: "close"; thread: string; page: string }
  /** Have the page drawn though it is out of view, until told otherwise: whether it is in view. */
  | ({ ask: "wake" } & PageRef)
  | ({ ask: "sleep" } & PageRef)
  | ({ ask: "size"; size: "fit" | "desktop" | "tablet" | "phone" } & PageRef)
  /** The page in its full detail, or a part of it: `Picture`. */
  | ({ ask: "picture"; box: { x: number; y: number; width: number; height: number } | null } & PageRef)
  /**
   * Before and after a press of the agent's, which would take the focus from where the user types. The
   * first answers with the page they type in, a `PageRef`, or null for a place of the window's own.
   */
  | ({ ask: "hold-focus" } & PageRef)
  | ({ ask: "give-focus-back" } & PageRef);

/** `browser-open`: a page the user is at opens another address in a tab of its own. */
export type PageOpened = { thread: string; url: string; background: boolean };

export type ThreadPage = {
  page: string;
  /** The address it has or had last; empty for none. */
  url: string;
  /** Its element is there. */
  loaded: boolean;
  /** The agent has opened it, and the user has not made it theirs. */
  own: boolean;
};

export type ThreadPages = {
  /** The project whose cookies they have, unless a profile is chosen. */
  project: string;
  /** In the order of the tabs. */
  pages: readonly ThreadPage[];
  /** The page the user looks at or did last; null for none. */
  shown: string | null;
  /** The page of the card in the user's last message. */
  card: string | null;
};

/** Base64. */
export type Picture = { mime: string; data: string; width: number; height: number };

export type DesktopBridge = {
  invoke(command: string, args: Record<string, unknown>): Promise<Reply>;
  /** Returns a function that stops the listening. */
  on(event: EventName, handler: (payload: unknown) => void): () => void;
  /** Where a dropped file is on disk; empty for one that is not. */
  pathForFile(file: File): string;
};
