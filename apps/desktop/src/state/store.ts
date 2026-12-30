// The daemon owns the truth; this store mirrors the part the window shows and turns
// user actions into requests.

import { useSyncExternalStore } from "react";

import { type Api, ApiError, type DaemonState, type Notification, codes } from "../api/api";
import type {
  AgentListResult,
  AgentSkill,
  ArchiveProgress,
  AutomationEntry,
  AutomationId,
  AutomationRun,
  AutomationSpec,
  BegunComment,
  CommandRunParams,
  CommandRunResult,
  CommentAddParams,
  CommentId,
  DeliverMode,
  DesktopSettings,
  InteractionId,
  InteractionResolution,
  Item,
  ItemId,
  LineComment,
  McpAuthStatus,
  McpLoginResult,
  MessageContext,
  ModelInfo,
  NewAttachment,
  PermissionMode,
  PluginInfo,
  IconColor,
  Project,
  ProjectIcon,
  ProjectId,
  ProviderId,
  ProviderLimits,
  ProviderLimitsError,
  KeptDiscussions,
  ReviewApproval,
  ReviewApproveResult,
  ReviewAskParams,
  ReviewBeginCommentParams,
  ReviewComment,
  ReviewCommentAbout,
  ReviewDraftCommentParams,
  ReviewRewriteCommentParams,
  ReviewThreadPart,
  ReviewSendCommentParams,
  ReviewSubmitParams,
  ReviewStartParams,
  SendMode,
  Settings,
  SecretInfo,
  SecretListResult,
  SecretScope,
  SettingsResult,
  Severity,
  SkillStatus,
  Thread,
  ThreadEvent,
  ThreadForkParams,
  ThreadRewindParams,
  ThreadRewindResult,
  RewindPreview,
  ThreadId,
  ThreadOutputNotification,
  ThreadSpawnParams,
  ThreadUnqueueResult,
  TurnFiles,
  TurnId,
} from "../api/protocol.gen";
import type { ColorPreview } from "./projectColor";
import { type Stayed, stayedAfter } from "./archive";
import { withAutomation } from "./automations";
import { type Layout, parseLayout } from "./blocks";
import { briefTimeline } from "./briefTimeline";
import {
  type CatalogBlock,
  type DesktopKey,
  catalogOf,
  dropLegacy,
  fittingLayout,
  readCache,
  readLegacy,
  reconcile,
  sameValue,
  saveCache,
  withChanges,
} from "./desktopSettings";
import { sameSettings } from "./settings";
import { type History, type Place, type TabPlace, amend, settle, startHistory, step, visit } from "./history";
import { limitProviders, mergeLimits, wantsRefresh } from "./limits";
import { NARROW, SIDEBAR, SIDE_PANEL_WIDTH, clampWidth, panelFitsBeside, threadRoom } from "./layout";
import { type PickedAgent, REVIEW_AGENT } from "./reviewAgent";
import { REVIEWS_VIEW, type ReviewSize, withQuestions } from "./startedReviews";
import { type FindingFilter, filterOf } from "./findingFilter";
import { type LinesAt, aboutOf } from "./reviewComments";
import { type Seen, markSeen, markUnseen, seenEverything } from "./reads";
import { groupKeys, pruneFolded, withFolded } from "./groups";
import { AgentCatalogs } from "./agentCatalog";
import {
  type ArchivedShown,
  findProvider,
  toggleGroupArchived,
  projectGroupKey,
  unfoldedTo,
  visiblePlugins,
  withPlugin,
} from "./selectors";
import { errorMessage } from "../util/format";
import { readJson, saveJson } from "../util/storage";
import { type Outputs, applyOutput, dropFinished, outputsFrom, withThread } from "./liveOutput";
import { type Timeline, applyEvents, emptyTimeline } from "./timeline";
import { noteUiChange, type UiChanges } from "./uiChanges";
import * as tabs from "./openTabs";
import { readSidebarCollapsed, saveSidebarCollapsed, sidebarColumn } from "./sidebar";
import { listPrefs } from "./threadList";
import { type WholeOutput, type WholeOutputs, wholeOutput } from "./wholeOutputs";

const SEEN = "qcc.seen";
const COLLAPSED = "qcc.collapsed-families";
const FOLDED_GROUPS = "qcc.collapsed-groups";
const ARCHIVED_GROUPS = "qcc.archived-groups";
const REVIEW_SIZES = "qcc.review-sizes";
const SIDE_PANEL = "qcc.side-panel";
const PANEL_TABS = "qcc.panel-tabs";
/** Of the versions that had these tabs over the conversation. */
const OLD_THREAD_TABS = "qcc.thread-tabs";

/** `width`: null while the user has not chosen one. */
export type SidePanel = { open: boolean; width: number | null };

/** What the window leaves to a thread; null where there is no window. */
export function roomForThread(state: Pick<AppState, "sidebarCollapsed" | "sidebarWidth">): number | null {
  const { innerWidth, matchMedia } = globalThis;
  if (innerWidth === undefined || matchMedia === undefined) return null;
  if (matchMedia(NARROW).matches) return innerWidth;
  return threadRoom(innerWidth, sidebarColumn(state.sidebarCollapsed, state.sidebarWidth));
}

/** Otherwise it covers the thread on demand instead of squeezing it. */
export function panelStandsBeside(state: Pick<AppState, "sidebarCollapsed" | "sidebarWidth">): boolean {
  if (globalThis.matchMedia?.(NARROW).matches) return false;
  return panelFitsBeside(roomForThread(state) ?? Number.POSITIVE_INFINITY);
}

/** Whether it is open is this window's; its width is a setting. */
function readSidePanel(width: number | null): SidePanel {
  const saved = readJson(SIDE_PANEL) as { open?: unknown } | null;
  return { open: saved?.open !== false, width };
}

function readPanelTabs(layout: Layout): tabs.TabsByThread {
  const saved = readJson(PANEL_TABS);
  if (saved !== null) return tabs.parseTabs(saved);
  const moved = tabs.migrateTabs(readJson(OLD_THREAD_TABS), layout);
  saveJson(PANEL_TABS, tabs.serializeTabs(moved));
  localStore()?.removeItem(OLD_THREAD_TABS);
  return moved;
}

function localStore(): Storage | undefined {
  try {
    return globalThis.localStorage ?? undefined;
  } catch {
    return undefined;
  }
}

/** Until the daemon answers: its settings as last seen, or what an earlier version kept here. */
function startingDesktop(): { settings: DesktopSettings; pending: Set<DesktopKey> } {
  const storage = localStore();
  if (!storage) return { settings: {}, pending: new Set() };
  const cached = readCache(storage);
  const { settings } = reconcile(cached.settings, cached.settings, new Set(), readLegacy(storage));
  return { settings, pending: new Set(cached.pending) };
}

/** What the rest of the window reads, made from the settings. */
function fromDesktop(desktop: DesktopSettings) {
  return {
    blockLayout: parseLayout(desktop.layout ?? null),
    sidebarWidth: clampWidth(desktop.sidebar_width ?? null, SIDEBAR),
    sidePanelWidth: typeof desktop.side_panel_width === "number" ? clampWidth(desktop.side_panel_width, SIDE_PANEL_WIDTH) : null,
    showExamples: desktop.show_example_plugins ?? false,
  };
}

const PUBLISH_DELAY_MS = 300;

/** Null on the app's first run. */
function readSeen(): Seen | null {
  return readJson(SEEN) as Seen | null;
}

function windowInView(): boolean {
  return typeof document === "undefined" || (document.visibilityState === "visible" && document.hasFocus());
}

function readStringSet(key: string): ReadonlySet<string> {
  const ids = readJson(key);
  return new Set(Array.isArray(ids) ? ids.filter((id): id is string => typeof id === "string") : []);
}

function readReviewSizes(): Readonly<Record<ThreadId, ReviewSize>> {
  const saved = readJson(REVIEW_SIZES);
  if (!saved || typeof saved !== "object" || Array.isArray(saved)) return {};
  return Object.fromEntries(
    Object.entries(saved as Record<string, Partial<ReviewSize> | null>).filter(
      (entry): entry is [string, ReviewSize] => typeof entry[1]?.head === "string" && typeof entry[1].files === "number",
    ),
  );
}

/** Asked once per provider and connection. */
export type ProviderList<T> = { loading: boolean; items: readonly T[]; error: string | null };
export type ModelList = ProviderList<ModelInfo>;
export type AgentSkillList = ProviderList<AgentSkill>;

export type AppState = {
  daemon: DaemonState;
  threads: Readonly<Record<ThreadId, Thread>>;
  /** The first listing is in and the other archived threads are still on their way: a
   *  thread that is not in `threads` may only not have arrived yet. */
  archivePending: boolean;
  /** Example plugins only when `showExamples` is on. */
  plugins: readonly PluginInfo[];
  allPlugins: readonly PluginInfo[];
  showExamples: boolean;
  selected: ThreadId | null;
  /** The selected thread while it is on screen: on a phone the list may be there instead. */
  shown: ThreadId | null;
  /** The app view shown while no thread is selected; null means the first one. */
  view: string | null;
  timelines: Readonly<Record<ThreadId, Timeline>>;
  /** What the running commands of the followed threads have printed so far. */
  outputs: Outputs;
  /** Of the steps whose output came cut, as far as asked for. */
  wholeOutputs: WholeOutputs;
  loading: boolean;
  error: string | null;
  notice: string | null;
  /** What takes back what the notice tells of. */
  noticeUndo: (() => void) | null;
  models: Readonly<Record<ProviderId, ModelList>>;
  /** Oldest first. */
  projects: readonly Project[];
  /** Of this window only: the daemon and `projects` know nothing of it until it is saved. */
  colorPreview: ColorPreview | null;
  /** Oldest first. */
  automations: readonly AutomationEntry[];
  /** Names and scopes, never values, and where the daemon keeps the values. */
  secrets: SecretListResult | null;
  /** How signing in stands for each MCP server that signs in with OAuth, by name. */
  mcpAuth: Readonly<Record<string, McpAuthStatus>>;
  /** Where the browser comes back to the daemon after signing in to a server without a
   *  redirect URI of its own; null while the daemon does not listen. */
  mcpRedirectUri: string | null;
  settings: SettingsResult | null;
  /** Which agents are installed and offered, as the daemon last looked. */
  agents: AgentListResult | null;
  /** What the user chose for the app, kept by the daemon; `blockLayout`, `sidebarWidth`,
   *  `sidePanel.width` and `showExamples` are read from it. */
  desktop: DesktopSettings;
  seen: Seen;
  history: History;
  /**
   * Counts every going somewhere, also to where the window is already: a phone's single
   * column shows what was gone to, even the thread it showed before the list.
   */
  visits: number;
  /** Counts the times something asked for the thread list, which a phone shows as a screen of its own. */
  listAsked: number;
  /** Threads whose children the sidebar folds under them. */
  collapsed: ReadonlySet<ThreadId>;
  /** `ThreadGroup.key`s of folded sidebar groups. */
  foldedGroups: ReadonlySet<string>;
  /** Whether the sidebar lists archived threads: in every group (for this window only), or in
   *  the groups picked by `ThreadGroup.key` (remembered). */
  archivedShown: ArchivedShown;
  /** The number of files of each review opened in this window. */
  reviewSizes: Readonly<Record<ThreadId, ReviewSize>>;
  sidePanel: SidePanel;
  /** The tabs of each thread's side panel. */
  threadTabs: tabs.TabsByThread;
  sidebarWidth: number;
  sidebarCollapsed: boolean;
  blockLayout: Layout;
  /** The side panel covers the thread in a narrow window. Not remembered. */
  sideOverlay: boolean;
  /** Threads whose side panel fills their view, over the conversation. Not remembered. */
  expanded: Readonly<Record<ThreadId, true>>;
  /** Skills plugins offer; whether one is off lives in the settings. */
  skills: readonly SkillStatus[];
  agentSkills: Readonly<Record<ProviderId, AgentSkillList>>;
  /** What people say on the code host about the change of a review, and what the user saw of its
   *  threads. Loaded on demand (`readDiscussions`), then kept current by the daemon. */
  discussions: Readonly<Record<ThreadId, KeptDiscussions>>;
  /** Resolved ones too, oldest first. Loaded on demand (`loadComments`), then kept
   * current by the daemon. */
  comments: Readonly<Record<ThreadId, readonly LineComment[]>>;
  uiChanges: UiChanges;
  limits: Readonly<Record<ProviderId, ProviderLimits>>;
  limitsRefreshing: boolean;
  limitErrors: readonly ProviderLimitsError[];
  /** Archives started from this window, by the thread asked for, with the daemon's
   * latest progress; empty until it first reports. */
  archives: Readonly<Record<ThreadId, readonly ArchiveProgress[]>>;
};

type Live = {
  id: number;
  threadId: ThreadId;
  ready: boolean;
  buffer: ThreadEvent[];
  outputs: ThreadOutputNotification[];
};

type Followed = { holders: number; live: Live | null };

type TabsClosedListener = (threadId: ThreadId, closed: readonly tabs.OpenTab[], before: readonly tabs.OpenTab[]) => void;

const defaultSchedule = (run: () => void) => {
  if (typeof requestAnimationFrame === "function") requestAnimationFrame(run);
  else queueMicrotask(run);
};

export class AppStore {
  private readonly starting = startingDesktop();
  private readonly startingView = fromDesktop(this.starting.settings);
  private state: AppState = {
    daemon: { status: "connecting" },
    threads: {},
    archivePending: false,
    plugins: [],
    allPlugins: [],
    showExamples: this.startingView.showExamples,
    selected: null,
    shown: null,
    view: null,
    timelines: {},
    outputs: {},
    wholeOutputs: {},
    loading: false,
    error: null,
    notice: null,
    noticeUndo: null,
    models: {},
    projects: [],
    colorPreview: null,
    automations: [],
    secrets: null,
    mcpAuth: {},
    mcpRedirectUri: null,
    settings: null,
    agents: null,
    desktop: this.starting.settings,
    seen: readSeen() ?? {},
    history: startHistory,
    visits: 0,
    listAsked: 0,
    collapsed: readStringSet(COLLAPSED),
    foldedGroups: readStringSet(FOLDED_GROUPS),
    archivedShown: { all: false, groups: readStringSet(ARCHIVED_GROUPS) },
    reviewSizes: readReviewSizes(),
    sidePanel: readSidePanel(this.startingView.sidePanelWidth),
    threadTabs: readPanelTabs(this.startingView.blockLayout),
    sidebarWidth: this.startingView.sidebarWidth,
    sidebarCollapsed: readSidebarCollapsed(),
    blockLayout: this.startingView.blockLayout,
    sideOverlay: false,
    expanded: {},
    skills: [],
    agentSkills: {},
    discussions: {},
    comments: {},
    uiChanges: {},
    limits: {},
    limitsRefreshing: false,
    limitErrors: [],
    archives: {},
  };
  /** No record existed at start: the first listing counts as seen. */
  private firstRun = readSeen() === null;
  private listeners = new Set<() => void>();
  private notifying = false;
  private nextSubscription = 1;
  private watch: number | null = null;
  private followed = new Map<ThreadId, Followed>();
  /** Threads held in the cut down projection of `thread.list_archived`. */
  private cutDown = new Set<ThreadId>();
  /** Of the archived listing held here; null until one arrives. */
  private archiveRevision: string | null = null;
  private archiveRuns = new Map<number, ThreadId>();
  private closedListeners = new Set<TabsClosedListener>();
  /** By path: attachments never change. */
  private attachmentUrls = new Map<string, Promise<string | null>>();
  /** Settings changed here that the daemon has not confirmed yet. */
  private desktopPending = this.starting.pending;
  /** The daemon's settings were read on this connection: changes go to it from now on. */
  private desktopSynced = false;
  private catalog: string | null = null;
  private publishedCatalog: string | null = null;
  private filtering: Promise<void> = Promise.resolve();
  private publishTimer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    readonly api: Api,
    /** Coalesces redraws: streamed text arrives far faster than frames. */
    private readonly schedule: (run: () => void) => void = defaultSchedule,
  ) {}

  getState = (): AppState => this.state;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private set(patch: Partial<AppState>) {
    this.state = { ...this.state, ...patch };
    if (this.notifying) return;
    this.notifying = true;
    this.schedule(() => {
      this.notifying = false;
      for (const listener of this.listeners) listener();
    });
  }

  start(): () => void {
    // Coming back to the window shows the thread that was left open.
    const onFocus = () => this.seeSelected();
    globalThis.addEventListener?.("focus", onFocus);
    const stops = [
      () => globalThis.removeEventListener?.("focus", onFocus),
      this.api.onDaemonState((state) => this.daemonChanged(state)),
      this.api.onNotification((notification) => this.notified(notification)),
    ];
    void this.api.daemonState().then((state) => this.daemonChanged(state));
    return () => stops.forEach((stop) => stop());
  }

  private daemonChanged(daemon: DaemonState) {
    const was = this.state.daemon.status;
    this.set({ daemon });
    if (daemon.status === "connected" && was !== "connected") void this.connected();
    if (daemon.status !== "connected") {
      // Subscriptions die with the connection, and a daemon that comes back may have
      // other plugins.
      this.watch = null;
      this.desktopSynced = false;
      this.publishedCatalog = null;
      for (const entry of this.followed.values()) entry.live = null;
      this.set({ models: {}, agentSkills: {} });
      this.agentCatalogs.clear();
    }
  }

  private async connected() {
    const watch = this.nextSubscription++;
    this.watch = watch;
    try {
      const [list, plugins, projects, settings, skills, automations, limits, secrets, mcpAuth, agents] = await Promise.all([
        this.api.call("thread.watch", { subscription: watch }),
        this.api.call("plugin.list", {}),
        this.api.call("project.list", {}),
        this.api.call("settings.get", {}),
        this.api.call("skill.list", {}),
        this.api.call("automation.list", {}),
        this.api.call("provider.limits", {}),
        this.api.call("secret.list", {}),
        this.api.call("mcp.status", {}),
        this.api.call("agent.list", {}),
      ]);
      if (this.watch !== watch) return;
      if (this.archiveRevision === null) this.set({ archivePending: true });
      this.mergeThreads(list.threads);
      // A thread restored as selected was opened before its parents were known.
      if (this.state.selected !== null) this.unfoldTo(this.state.selected);
      // Every thread that is not archived is listed: tabs of the others go.
      const listed = new Map(list.threads.map((thread) => [thread.id, thread]));
      this.setThreadTabs(tabs.prune(this.state.threadTabs, (id) => {
        const thread = listed.get(id);
        return thread !== undefined && !thread.archived;
      }));
      this.set({
        projects: projects.projects,
        settings,
        agents,
        skills: skills.skills,
        automations: automations.automations,
        secrets,
        mcpAuth: mcpAuth.servers,
        mcpRedirectUri: mcpAuth.redirect_uri ?? null,
        limits: mergeLimits(this.state.limits, limits.limits),
      });
      this.setPlugins(plugins.plugins);
      void this.syncDesktop(watch);
      // A thread opened before the connection, by the link of a notification, may be one
      // the listing leaves out.
      for (const threadId of this.followed.keys()) this.completeThread(threadId);
      // The next frame draws what was just set; the archive is asked for after it.
      this.schedule(() => setTimeout(() => void this.loadArchive(watch), 0));
      // The daemon's remembered limits may be stale: refresh without holding up the rest.
      if (wantsRefresh(limitProviders(this.state.allPlugins), this.state.limits, Date.now())) {
        void this.refreshLimits();
      }
      await Promise.all([...this.followed.keys()].map((threadId) => this.followLive(threadId)));
    } catch (error) {
      this.fail(error);
    }
  }

  /** The archived threads `thread.watch` leaves out. */
  private async loadArchive(watch: number) {
    if (this.watch !== watch) return;
    try {
      const { revision, threads } = await this.api.call("thread.list_archived", { have: this.archiveRevision });
      if (this.watch !== watch) return;
      this.archiveRevision = revision;
      if (threads) this.mergeThreads(threads, true);
      for (const threadId of this.followed.keys()) this.completeThread(threadId);
      if (!this.state.archivePending) return;
      this.set({ archivePending: false });
      // Opened before its parents were known.
      const { selected } = this.state;
      if (selected !== null && this.state.threads[selected]?.archived) this.unfoldTo(selected);
    } catch (error) {
      this.fail(error);
    }
  }

  /** What is on screen is shown from its whole projection. */
  private completeThread(threadId: ThreadId) {
    if (this.state.daemon.status !== "connected") return;
    if (!this.state.threads[threadId] || this.cutDown.has(threadId)) void this.readThread(threadId);
  }

  /** Whether `threads` lacks none the daemon has, so that what is kept of a missing one can be forgotten. */
  knowsEveryThread = () => this.state.daemon.status === "connected" && !this.state.archivePending;

  private notified(notification: Notification) {
    if (notification.method === "thread.updated") {
      if (notification.params.subscription === this.watch) this.mergeThreads([notification.params.thread]);
    } else if (notification.method === "plugins.updated") {
      if (notification.params.subscription === this.watch) this.pluginsChanged(notification.params.plugins);
    } else if (notification.method === "agents.updated") {
      if (notification.params.subscription === this.watch) this.set({ agents: notification.params.result });
    } else if (notification.method === "projects.updated") {
      if (notification.params.subscription === this.watch) this.set({ projects: notification.params.projects });
    } else if (notification.method === "desktop.updated") {
      if (notification.params.subscription === this.watch && this.desktopSynced) this.adoptDesktop(notification.params.settings);
    } else if (notification.method === "settings.updated") {
      if (notification.params.subscription === this.watch) this.adoptSettings(notification.params.result);
    } else if (notification.method === "secrets.updated") {
      const { subscription, backend, secrets } = notification.params;
      if (subscription === this.watch) this.set({ secrets: { backend, secrets } });
    } else if (notification.method === "mcp.auth_updated") {
      if (notification.params.subscription === this.watch) this.set({ mcpAuth: notification.params.servers });
    } else if (notification.method === "automations.updated") {
      if (notification.params.subscription === this.watch) this.set({ automations: notification.params.automations });
    } else if (notification.method === "limits.updated") {
      const { subscription, limits } = notification.params;
      if (subscription === this.watch) this.set({ limits: mergeLimits(this.state.limits, [limits]) });
    } else if (notification.method === "ui.changed") {
      if (notification.params.subscription === this.watch) {
        this.set({ uiChanges: noteUiChange(this.state.uiChanges, notification.params) });
      }
    } else if (notification.method === "review.discussions_changed") {
      const { subscription, thread_id } = notification.params;
      if (subscription === this.watch && this.state.discussions[thread_id]) void this.readDiscussions(thread_id);
    } else if (notification.method === "comments.updated") {
      const { subscription, thread_id, comments } = notification.params;
      if (subscription === this.watch) this.setComments(thread_id, comments);
    } else if (notification.method === "thread.archive_progress") {
      const root = this.archiveRuns.get(notification.params.progress);
      if (root) this.set({ archives: { ...this.state.archives, [root]: notification.params.threads } });
    } else if (notification.method === "thread.event") {
      const live = this.liveOf(notification.params.subscription);
      if (!live) return;
      // Until the backlog is in, live events wait: the fold needs them in order.
      if (live.ready) this.fold(live.threadId, [notification.params.event]);
      else live.buffer.push(notification.params.event);
    } else if (notification.method === "thread.output") {
      const live = this.liveOf(notification.params.subscription);
      if (!live) return;
      if (live.ready) this.printed(live.threadId, [notification.params]);
      else live.outputs.push(notification.params);
    }
  }

  private liveOf(subscription: number): Live | null {
    return [...this.followed.values()].find((entry) => entry.live?.id === subscription)?.live ?? null;
  }

  private printed(threadId: ThreadId, updates: readonly ThreadOutputNotification[]) {
    const now = Date.now();
    const outputs = updates.reduce((known, update) => applyOutput(known, update, now), this.state.outputs[threadId] ?? {});
    this.set({ outputs: withThread(this.state.outputs, threadId, outputs) });
  }

  /**
   * A projection never goes back in time: updates may overtake a listing. `cutDown`: the
   * threads are of the archived listing, which never takes the place of a whole
   * projection as recent.
   */
  private mergeThreads(threads: readonly Thread[], cutDown = false) {
    const next = { ...this.state.threads };
    for (const thread of threads) {
      const known = next[thread.id];
      if (known) {
        const keepsWhole = cutDown && !this.cutDown.has(thread.id);
        if (known.last_seq > thread.last_seq || (keepsWhole && known.last_seq === thread.last_seq)) continue;
      }
      next[thread.id] = thread;
      if (cutDown) this.cutDown.add(thread.id);
      else this.cutDown.delete(thread.id);
    }
    this.set({ threads: next });
    // The first listing let the tabs of the archived threads go: those opened since stay.
    const archived = cutDown ? [] : threads.filter((thread) => thread.archived && thread.id in this.state.threadTabs);
    if (archived.length > 0) {
      const gone = new Set(archived.map((thread) => thread.id));
      this.setThreadTabs(tabs.prune(this.state.threadTabs, (id) => !gone.has(id)));
    }
    if (this.firstRun) {
      this.firstRun = false;
      this.setSeen(seenEverything(Object.values(next)));
    }
    this.seeSelected();
  }

  /** Returns a function that takes it off the screen. */
  show = (threadId: ThreadId): (() => void) => {
    this.set({ shown: threadId });
    return () => {
      if (this.state.shown === threadId) this.set({ shown: null });
    };
  };

  seeSelected = () => {
    const thread = this.state.selected ? this.state.threads[this.state.selected] : undefined;
    if (thread && windowInView()) this.markRead(thread.id);
  };

  private setSeen(seen: Seen) {
    if (seen === this.state.seen) return;
    this.set({ seen });
    saveJson(SEEN, seen);
  }

  markUnread = (threadId: ThreadId) => {
    const thread = this.state.threads[threadId];
    if (!thread) return;
    const latest = withQuestions(thread, this.state.threads).reduce((last, each) =>
      (each.last_turn_at ?? 0) > (last.last_turn_at ?? 0) ? each : last,
    );
    this.setSeen(markUnseen(this.state.seen, latest));
  };

  markRead = (threadId: ThreadId) => {
    const thread = this.state.threads[threadId];
    if (thread) this.setSeen(withQuestions(thread, this.state.threads).reduce(markSeen, this.state.seen));
  };

  private fold(threadId: ThreadId, events: readonly ThreadEvent[]) {
    if (events.length === 0) return;
    const timeline = applyEvents(this.state.timelines[threadId] ?? emptyTimeline, events);
    const outputs = this.state.outputs[threadId];
    this.set({
      timelines: { ...this.state.timelines, [threadId]: timeline },
      outputs: outputs ? withThread(this.state.outputs, threadId, dropFinished(outputs, events)) : this.state.outputs,
    });
  }

  /** Holds are counted; a held thread is followed again after the daemon comes back. */
  hold = (threadId: ThreadId): (() => void) => {
    const entry = this.followed.get(threadId);
    if (entry) entry.holders += 1;
    else {
      this.followed.set(threadId, { holders: 1, live: null });
      if (this.state.daemon.status === "connected") void this.followLive(threadId);
      this.completeThread(threadId);
    }
    let held = true;
    return () => {
      if (!held) return;
      held = false;
      this.release(threadId);
    };
  };

  private release(threadId: ThreadId) {
    const entry = this.followed.get(threadId);
    if (!entry) return;
    entry.holders -= 1;
    if (entry.holders > 0) return;
    this.followed.delete(threadId);
    this.set({ outputs: withThread(this.state.outputs, threadId, null) });
    const live = entry.live;
    if (live) void this.api.call("thread.unsubscribe", { subscription: live.id }).catch(() => {});
  }

  private selectedHold: (() => void) | null = null;
  private positions = new Map<string, () => tabs.TabParams | null>();

  private async followLive(threadId: ThreadId) {
    const entry = this.followed.get(threadId);
    if (!entry) return;
    const live: Live = { id: this.nextSubscription++, threadId, ready: false, buffer: [], outputs: [] };
    entry.live = live;
    const current = () => this.followed.get(threadId)?.live === live;
    const shown = () => this.state.selected === threadId;
    if (shown()) this.set({ loading: !this.state.timelines[threadId] });
    try {
      const after = this.state.timelines[threadId]?.lastSeq ?? 0;
      const { events, outputs } = await this.api.call("thread.events", {
        thread_id: threadId,
        after,
        subscription: live.id,
        brief: briefTimeline(this.state.threads[threadId]?.waits),
      });
      this.fold(threadId, events);
      if (!current()) {
        // Let go while the backlog was on its way: the daemon is still sending.
        void this.api.call("thread.unsubscribe", { subscription: live.id }).catch(() => {});
        return;
      }
      this.set({ outputs: withThread(this.state.outputs, threadId, outputsFrom(outputs ?? [])) });
      this.printed(threadId, live.outputs);
      this.fold(threadId, live.buffer);
      live.buffer = [];
      live.outputs = [];
      live.ready = true;
      if (!this.state.timelines[threadId]) {
        this.set({ timelines: { ...this.state.timelines, [threadId]: emptyTimeline } });
      }
    } catch (error) {
      if (current()) entry.live = null;
      this.fail(error);
    } finally {
      if (shown()) this.set({ loading: false });
    }
  }

  private readingOutputs = new Map<ItemId, Promise<string | null>>();

  /** The whole output of a step, asked for unless known; null when it could not be read, which `wholeOutputs` tells of. */
  readOutput = (threadId: ThreadId, item: Item): Promise<string | null> => {
    const { id, cut } = item;
    const known = wholeOutput(item, this.state.wholeOutputs);
    if (known !== null || !cut) return Promise.resolve(known);
    const reading = this.readingOutputs.get(id);
    if (reading) return reading;
    const put = (output: WholeOutput) => this.set({ wholeOutputs: { ...this.state.wholeOutputs, [id]: output } });
    put({ state: "loading" });
    const asked = this.api.call("thread.item_output", { thread_id: threadId, item_id: id, seq: cut.seq }).then(
      ({ output }) => {
        put({ state: "ready", text: output });
        return output;
      },
      (error: unknown) => {
        put({ state: "failed", error: errorMessage(error) });
        return null;
      },
    );
    this.readingOutputs.set(id, asked);
    void asked.then(() => this.readingOutputs.delete(id));
    return asked;
  };

  private fail(error: unknown) {
    // A lost connection is already on screen as the daemon's state.
    if (error instanceof ApiError && error.code === codes.notConnected) return;
    this.set({ error: errorMessage(error) });
  }

  private async attempt<T>(action: () => Promise<T>): Promise<T | null> {
    try {
      return await action();
    } catch (error) {
      this.fail(error);
      return null;
    }
  }

  showError = (message: string) => this.set({ error: message });

  dismissError = () => this.set({ error: null });

  notify = (notice: string, undo?: () => void) => this.set({ notice, noticeUndo: undo ?? null });

  dismissNotice = () => this.set({ notice: null, noticeUndo: null });

  /** A refusal comes back to the asking dialog instead of the global error. */
  async runCommand(params: CommandRunParams): Promise<CommandRunResult | { error: string }> {
    try {
      return await this.api.call("command.run", params);
    } catch (error) {
      return { error: errorMessage(error) };
    }
  }

  loadModels = (provider: ProviderId, refresh = false) =>
    this.loadList(
      () => this.state.models[provider],
      (list) => this.set({ models: { ...this.state.models, [provider]: list } }),
      refresh,
      async () => (await this.api.call("provider.models", { provider, refresh })).models,
    );

  loadAgentSkills = (provider: ProviderId, refresh = false) =>
    this.loadList(
      () => this.state.agentSkills[provider],
      (list) => this.set({ agentSkills: { ...this.state.agentSkills, [provider]: list } }),
      refresh,
      async () => (await this.api.call("provider.skills", { provider, refresh })).skills,
    );

  /** Per-thread skills and slash commands, revalidated in the background; see `agentCatalog.ts`. */
  readonly agentCatalogs = new AgentCatalogs(async (provider, thread, refresh) => {
    // A failed request answers `null`, which is not an empty list.
    const capabilities = findProvider(this.state.allPlugins, provider)?.capabilities;
    const [skills, commands] = await Promise.all([
      capabilities?.list_skills
        ? this.api.call("provider.skills", { provider, refresh, thread }).then((r) => r.skills, () => null)
        : [],
      capabilities?.list_commands
        ? this.api.call("provider.commands", { provider, refresh, thread }).then((r) => r.commands, () => null)
        : [],
    ]);
    return { skills, commands };
  });

  findPaths = (thread: ThreadId, query: string, limit = 50) =>
    this.api.call("thread.paths", { thread_id: thread, query, limit });

  /** Each agent runs briefly without a prompt; answers also arrive as `limits.updated`. */
  refreshLimits = async () => {
    if (this.state.limitsRefreshing) return;
    this.set({ limitsRefreshing: true });
    try {
      const result = await this.api.call("provider.limits", { refresh: true });
      this.set({ limits: mergeLimits(this.state.limits, result.limits), limitErrors: result.errors ?? [] });
    } catch (error) {
      this.fail(error);
    } finally {
      this.set({ limitsRefreshing: false });
    }
  };

  private async loadList<T>(
    known: () => ProviderList<T> | undefined,
    put: (list: ProviderList<T>) => void,
    refresh: boolean,
    fetch: () => Promise<readonly T[]>,
  ) {
    const list = known();
    if (list?.loading || (list && !refresh && !list.error)) return;
    put({ loading: true, items: list?.items ?? [], error: null });
    try {
      put({ loading: false, items: await fetch(), error: null });
    } catch (error) {
      put({ loading: false, items: [], error: errorMessage(error) });
    }
  }

  private setPlugins(allPlugins: readonly PluginInfo[]) {
    this.set({ allPlugins, plugins: visiblePlugins(allPlugins, this.state.showExamples) });
  }

  /** The settings list plugins' programs and skills, so both are read again. */
  private pluginsChanged(allPlugins: readonly PluginInfo[]) {
    this.setPlugins(allPlugins);
    void this.reloadSettings();
    void this.attempt(() => this.api.call("skill.list", {})).then((skills) => {
      if (skills) this.set({ skills: skills.skills });
    });
  }

  /**
   * Turning off a plugin whose agents are working is refused unless `force`; that
   * refusal comes back as `busy` for the user to confirm, not as the error.
   */
  setPluginEnabled = async (id: string, enabled: boolean, force = false): Promise<{ ok: boolean; busy?: string }> => {
    try {
      const result = enabled
        ? await this.api.call("plugin.enable", { id })
        : await this.api.call("plugin.disable", { id, force });
      this.pluginsChanged(withPlugin(this.state.allPlugins, result.plugin));
      return { ok: true };
    } catch (error) {
      if (!enabled && !force && error instanceof ApiError && error.code === codes.threadBusy) {
        return { ok: false, busy: error.message };
      }
      this.fail(error);
      return { ok: false };
    }
  };

  /**
   * Shown at once and sent to the daemon, which tells every window. `null` goes back to the
   * default. While the daemon is away the change waits and is sent when it is back.
   */
  setDesktop = (patch: Partial<DesktopSettings>) => {
    const next = withChanges(this.state.desktop, patch);
    for (const key of Object.keys(patch) as DesktopKey[]) {
      if (!sameValue(next, this.state.desktop, key)) this.desktopPending.add(key);
    }
    this.showDesktop(next);
    void this.pushDesktop();
  };

  /** The daemon's settings, with the changes it has not confirmed yet on top. */
  private adoptDesktop(daemon: DesktopSettings) {
    const mine: Partial<Record<DesktopKey, unknown>> = {};
    for (const key of this.desktopPending) mine[key] = this.state.desktop[key] ?? null;
    this.showDesktop(withChanges(daemon, mine as Partial<DesktopSettings>));
  }

  private showDesktop(desktop: DesktopSettings) {
    const view = fromDesktop(desktop);
    const { state } = this;
    this.set({
      desktop,
      // The same objects while unchanged, so what reads them is not drawn again.
      blockLayout: sameValue(desktop, state.desktop, "layout") ? state.blockLayout : view.blockLayout,
      sidebarWidth: view.sidebarWidth,
      sidePanel: view.sidePanelWidth === state.sidePanel.width ? state.sidePanel : { ...state.sidePanel, width: view.sidePanelWidth },
      showExamples: view.showExamples,
      plugins: view.showExamples === state.showExamples ? state.plugins : visiblePlugins(state.allPlugins, view.showExamples),
    });
    const storage = localStore();
    if (storage) saveCache(storage, { settings: desktop, pending: [...this.desktopPending] });
  }

  private async pushDesktop() {
    if (!this.desktopSynced || this.desktopPending.size === 0) return;
    const sent = this.state.desktop;
    const keys = [...this.desktopPending];
    try {
      const result = await this.api.call("desktop.set", { settings: sent });
      for (const key of keys) if (sameValue(this.state.desktop, sent, key)) this.desktopPending.delete(key);
      this.adoptDesktop(result.settings);
    } catch (error) {
      if (error instanceof ApiError && error.code === codes.notConnected) return;
      // Refused: the daemon's settings stand.
      for (const key of keys) this.desktopPending.delete(key);
      this.fail(error);
      const current = await this.attempt(() => this.api.call("desktop.get", {}));
      if (current) this.adoptDesktop(current.settings);
    }
  }

  /**
   * On connecting: the blocks go first, so the daemon checks places against them; then the
   * daemon's settings are read, with what changed here meanwhile and what an earlier version
   * kept in local storage sent back once.
   */
  private async syncDesktop(watch: number) {
    try {
      await this.publishCatalog();
      const { settings: daemon, catalog } = await this.api.call("desktop.get", {});
      if (this.watch !== watch) return;
      const storage = localStore();
      const legacy = storage ? readLegacy(storage) : {};
      const merged = reconcile(daemon, this.state.desktop, this.desktopPending, legacy);
      const sent = { ...merged.settings };
      let settings = daemon;
      let refused = false;
      if (merged.push) {
        if (sent.layout && catalog) sent.layout = fittingLayout(sent.layout, catalog);
        try {
          settings = (await this.api.call("desktop.set", { settings: sent })).settings;
        } catch (error) {
          if (!(error instanceof ApiError && error.code === codes.invalidParams)) throw error;
          // What this window had does not fit the daemon: its settings stand.
          refused = true;
          this.fail(error);
        }
        if (this.watch !== watch) return;
      }
      // A change made while this was on its way is still to be sent.
      for (const key of [...this.desktopPending]) {
        if (refused || sameValue(this.state.desktop, sent, key)) this.desktopPending.delete(key);
      }
      if (storage) dropLegacy(storage);
      this.desktopSynced = true;
      this.adoptDesktop(settings);
      void this.pushDesktop();
    } catch (error) {
      this.fail(error);
    }
  }

  /** The app's blocks, for the CLI to name and check places against. Sent when they settle. */
  publishBlocks = (blocks: readonly CatalogBlock[]) => {
    this.catalog = JSON.stringify(catalogOf(blocks));
    if (this.publishTimer !== null) clearTimeout(this.publishTimer);
    this.publishTimer = setTimeout(() => {
      this.publishTimer = null;
      if (this.desktopSynced) void this.publishCatalog().catch((error: unknown) => this.fail(error));
    }, PUBLISH_DELAY_MS);
  };

  private async publishCatalog() {
    const catalog = this.catalog;
    if (catalog === null || catalog === this.publishedCatalog) return;
    await this.api.call("desktop.publish", { catalog: JSON.parse(catalog) });
    this.publishedCatalog = catalog;
  }

  setShowExamples = (show: boolean) => this.setDesktop({ show_example_plugins: show || null });

  private setPanelOpen(open: boolean) {
    if (open === this.state.sidePanel.open) return;
    saveJson(SIDE_PANEL, { open });
    this.set({ sidePanel: { ...this.state.sidePanel, open } });
  }

  /** Whether the side panel is in view in the thread shown. */
  panelShown(): boolean {
    const { selected, expanded } = this.state;
    if (selected !== null && expanded[selected]) return true;
    return panelStandsBeside(this.state) ? this.state.sidePanel.open : this.state.sideOverlay;
  }

  private showPanel(shown: boolean) {
    if (panelStandsBeside(this.state)) this.setPanelOpen(shown);
    else if (this.state.sideOverlay !== shown) this.set({ sideOverlay: shown });
  }

  /** A drag passes `save = false` and saves once, when it ends. */
  setSidebarWidth = (width: number, save = true) => {
    const sidebarWidth = clampWidth(width, SIDEBAR);
    if (save) this.setDesktop({ sidebar_width: sidebarWidth });
    else if (sidebarWidth !== this.state.sidebarWidth) this.set({ sidebarWidth });
  };

  setSidebarCollapsed = (sidebarCollapsed: boolean) => {
    if (sidebarCollapsed === this.state.sidebarCollapsed) return;
    if (sidebarCollapsed) listPrefs.dropSearchFocus();
    saveSidebarCollapsed(sidebarCollapsed);
    this.set({ sidebarCollapsed });
  };

  toggleSidebar = () => this.setSidebarCollapsed(!this.state.sidebarCollapsed);

  setBlockLayout = (blockLayout: Layout) => {
    this.setDesktop({ layout: blockLayout as DesktopSettings["layout"] });
  };

  /** Null goes back to the width it has by itself. */
  setSidePanelWidth = (chosen: number | null, save = true) => {
    const width = chosen === null ? null : clampWidth(chosen, SIDE_PANEL_WIDTH);
    if (save) this.setDesktop({ side_panel_width: width });
    else if (width !== this.state.sidePanel.width) this.set({ sidePanel: { ...this.state.sidePanel, width } });
  };

  private setThreadTabs(threadTabs: tabs.TabsByThread) {
    if (threadTabs === this.state.threadTabs) return;
    saveJson(PANEL_TABS, tabs.serializeTabs(threadTabs));
    this.set({ threadTabs });
  }

  /** Shows a tab over the conversation, null the first one. */
  showCentre = (threadId: ThreadId, block: string | null) => {
    this.showChat(threadId);
    this.change(threadId, (state) => tabs.activateCentre(state, threadId, block));
  };

  /**
   * Shows an open tab or a pinned block of the side panel, null its first page. On the shown
   * thread this is a history entry for back and forward, and the panel comes into view.
   */
  showTab = (threadId: ThreadId, id: string | null) => {
    this.change(threadId, (state) => tabs.activate(state, threadId, id), true);
  };

  private change(threadId: ThreadId, change: (state: tabs.TabsByThread) => tabs.TabsByThread, reveal = false) {
    if (threadId === this.state.selected) this.goToThread(threadId, change, reveal);
    else this.setThreadTabs(change(this.state.threadTabs));
  }

  /**
   * Opens a tab in the side panel and brings that into view; a tab with the same key is shown
   * instead of opening a second. With `record` (the default) it becomes a history entry;
   * unrecorded, the current entry is amended so a tab's own switches stay one place.
   */
  openTab = (
    threadId: ThreadId,
    tab: { kind: string; key: string; params: tabs.TabParams },
    options: { select?: boolean; record?: boolean } = {},
  ) => {
    const change = (state: tabs.TabsByThread) => tabs.open(state, threadId, tab);
    const shown = threadId === this.state.selected;
    if ((options.record ?? true) && (shown || options.select)) {
      this.goToThread(threadId, change, true);
      return;
    }
    this.setThreadTabs(change(this.state.threadTabs));
    if (shown) {
      this.showPanel(true);
      this.set({ history: amend(this.state.history, this.here()) });
    } else if (options.select) this.select(threadId);
  };

  /** Adds a tab the user did not ask for: what they look at stays as it is. */
  addTab = (threadId: ThreadId, tab: tabs.ClosedTab) => {
    this.setThreadTabs(tabs.open(this.state.threadTabs, threadId, tab, true));
  };

  moveTab = (threadId: ThreadId, id: string, before: string | null) => {
    this.setThreadTabs(tabs.move(this.state.threadTabs, threadId, id, before));
  };

  /**
   * `read` returns the tab's params as they would reopen it at its current position;
   * it is asked before navigating away so back returns there.
   */
  trackTabPosition = (threadId: ThreadId, tabId: string, read: () => tabs.TabParams | null): (() => void) => {
    const key = positionKey(threadId, tabId);
    this.positions.set(key, read);
    return () => {
      if (this.positions.get(key) === read) this.positions.delete(key);
    };
  };

  /** Without `within`, a tab's params as opened: a tab just opened is not drawn yet. */
  private tabPlace(threadId: ThreadId, within = true): TabPlace | null {
    const { open, active } = tabs.tabsOf(this.state.threadTabs, threadId);
    if (active === null) return null;
    const tab = open.find((candidate) => candidate.id === active);
    if (!tab) return { id: active };
    const params = (within ? this.positions.get(positionKey(threadId, active))?.() : null) ?? tab.params;
    return { id: active, open: { kind: tab.kind, key: tab.key, params } };
  }

  private here(): Place {
    const { selected, view, threadTabs } = this.state;
    if (selected === null) return { thread: null, view };
    const { block } = tabs.tabsOf(threadTabs, selected);
    return { thread: selected, view, tab: this.tabPlace(selected), centre: block, panel: this.panelShown() };
  }

  private goToThread(
    threadId: ThreadId,
    change: (state: tabs.TabsByThread) => tabs.TabsByThread = (state) => state,
    reveal = false,
  ) {
    this.set({ history: settle(this.state.history, this.here()) });
    // Only a tab opened or shown here is new: one shown already is where it is.
    const before = this.state.threadTabs;
    this.setThreadTabs(change(before));
    if (reveal) this.showPanel(true);
    const changed = this.state.threadTabs !== before;
    const { block } = tabs.tabsOf(this.state.threadTabs, threadId);
    const tab = this.tabPlace(threadId, !changed);
    this.go({ thread: threadId, view: this.state.view, tab, centre: block, panel: this.panelShown() }, true);
  }

  /** Told of the tabs the user closes, and of all the tabs as they stood. */
  onTabsClosed = (listener: TabsClosedListener): (() => void) => {
    this.closedListeners.add(listener);
    return () => this.closedListeners.delete(listener);
  };

  private closing(threadId: ThreadId, change: (state: tabs.TabsByThread) => tabs.TabsByThread) {
    const before = tabs.tabsOf(this.state.threadTabs, threadId).open;
    this.setThreadTabs(change(this.state.threadTabs));
    const left = new Set(tabs.tabsOf(this.state.threadTabs, threadId).open);
    const closed = before.filter((tab) => !left.has(tab));
    if (closed.length > 0) for (const listener of this.closedListeners) listener(threadId, closed, before);
  }

  closeTabs = (threadId: ThreadId, ids: readonly string[]) => {
    this.closing(threadId, (state) => tabs.close(state, threadId, ids));
  };

  closeOtherTabs = (threadId: ThreadId, keep: string) => {
    this.closing(threadId, (state) => tabs.closeOthers(state, threadId, keep));
  };

  closeAllTabs = (threadId: ThreadId) => {
    this.closing(threadId, (state) => tabs.closeAll(state, threadId));
  };

  /** Takes tabs away without the user having closed them, and so without telling anyone. */
  dropTabs = (threadId: ThreadId, ids: readonly string[]) => {
    this.setThreadTabs(tabs.drop(this.state.threadTabs, threadId, ids));
  };

  /** Call only once every module has registered its tab kinds. */
  dropUnknownTabKinds = (known: (kind: string) => boolean) => {
    this.setThreadTabs(tabs.withKnownKinds(this.state.threadTabs, (kind) => kind === tabs.BLOCK_TAB || known(kind)));
  };

  /** Lets the side panel fill the thread's view, or puts it back beside the conversation. */
  expandPanel = (threadId: ThreadId, expand: boolean) => {
    if ((this.state.expanded[threadId] ?? false) === expand) return;
    const { [threadId]: _, ...others } = this.state.expanded;
    this.set({ expanded: expand ? { ...others, [threadId]: true } : others });
  };

  /** Takes away what covers the conversation. */
  showChat = (threadId: ThreadId) => {
    this.expandPanel(threadId, false);
    if (!panelStandsBeside(this.state)) this.set({ sideOverlay: false });
  };

  toggleSidePanel = () => {
    const { selected, expanded } = this.state;
    if (selected !== null && expanded[selected]) {
      // Hiding what covers the conversation is asking for the two side by side.
      this.expandPanel(selected, false);
      this.showPanel(panelStandsBeside(this.state));
      return;
    }
    this.showPanel(!this.panelShown());
  };

  toggleCollapsed = (threadId: ThreadId) => {
    const collapsed = new Set(this.state.collapsed);
    if (!collapsed.delete(threadId)) collapsed.add(threadId);
    if (this.knowsEveryThread()) for (const id of collapsed) if (!this.state.threads[id]) collapsed.delete(id);
    saveJson(COLLAPSED, [...collapsed]);
    this.set({ collapsed });
  };

  private unfoldTo(threadId: ThreadId) {
    const collapsed = unfoldedTo(this.state.collapsed, this.state.threads, threadId);
    if (collapsed === this.state.collapsed) return;
    saveJson(COLLAPSED, [...collapsed]);
    this.set({ collapsed });
  }

  foldGroups = (keys: readonly string[], fold: boolean) => {
    let folded = withFolded(this.state.foldedGroups, keys, fold);
    // Until the daemon has said which groups exist, every one is kept.
    if (this.knowsEveryThread()) folded = pruneFolded(folded, groupKeys(this.state.threads, this.state.projects));
    saveJson(FOLDED_GROUPS, [...folded]);
    this.set({ foldedGroups: folded });
  };

  showAllArchived = (shown: boolean, ofReviews = false) => {
    this.set({ archivedShown: { ...this.state.archivedShown, [ofReviews ? "allReviews" : "all"]: shown } });
  };

  noteReviewSize = (threadId: ThreadId, size: ReviewSize) => {
    const known = this.state.reviewSizes[threadId];
    if (known?.head === size.head && known.files === size.files) return;
    const live = Object.entries(this.state.reviewSizes).filter(([id]) => this.state.threads[id] && !this.state.threads[id].archived);
    const reviewSizes = { ...Object.fromEntries(live), [threadId]: size };
    saveJson(REVIEW_SIZES, reviewSizes);
    this.set({ reviewSizes });
  };

  toggleArchivedInGroup = (key: string) => {
    // Until the daemon has said which groups exist, every one is kept.
    const existing = this.knowsEveryThread() ? groupKeys(this.state.threads, this.state.projects) : null;
    const groups = toggleGroupArchived(this.state.archivedShown.groups, key, existing);
    saveJson(ARCHIVED_GROUPS, [...groups]);
    this.set({ archivedShown: { ...this.state.archivedShown, groups } });
  };

  select = (threadId: ThreadId | null) => {
    if (threadId === null) {
      this.set({ history: settle(this.state.history, this.here()) });
      this.go({ thread: null, view: this.state.view }, true);
    } else this.goToThread(threadId);
  };

  /** Null: the screen the app starts on. */
  openView = (view: string | null) => {
    this.set({ history: settle(this.state.history, this.here()) });
    this.go({ thread: null, view }, true);
  };

  /** On a phone; beside the list there is nothing to do. */
  showList = () => this.set({ listAsked: this.state.listAsked + 1 });

  navigate = (by: -1 | 1) => {
    const next = step(amend(this.state.history, this.here()), by);
    if (!next) return;
    this.set({ history: next.history });
    this.goBackTo(next.place, false);
  };

  /** To the last place visited that is `wanted`, as a new step; whether there is one. */
  revisit = (wanted: (place: Place) => boolean): boolean => {
    const { places, index } = settle(this.state.history, this.here());
    const place = places.slice(0, index + 1).findLast(wanted);
    if (!place) return false;
    this.set({ history: { places, index } });
    this.goBackTo(place, true);
    return true;
  };

  /** The tab a place showed is opened again if it was closed since. */
  private goBackTo(place: Place, record: boolean) {
    if (place.thread !== null && place.tab !== undefined) {
      const { thread, tab, centre = null, panel } = place;
      const { threadTabs } = this.state;
      this.setThreadTabs(
        tabs.activateCentre(
          tab?.open ? tabs.open(threadTabs, thread, tab.open) : tabs.activate(threadTabs, thread, tab?.id ?? null),
          thread,
          centre,
        ),
      );
      // Open or not is one for all threads: only going about within one changes it.
      if (panel !== undefined && thread === this.state.selected) {
        if (!panel) this.expandPanel(thread, false);
        this.showPanel(panel);
      }
    }
    this.go(place, record);
  }

  private go(place: Place, record: boolean) {
    this.set({ visits: this.state.visits + 1 });
    if (record) this.set({ history: visit(this.state.history, place) });
    if (place.view !== this.state.view) this.set({ view: place.view });
    const threadId = place.thread;
    if (threadId === this.state.selected) return;
    this.set({ selected: threadId, loading: false });
    if (threadId !== null) this.unfoldTo(threadId);
    this.selectedHold?.();
    this.selectedHold = threadId === null ? null : this.hold(threadId);
    this.seeSelected();
  }

  private async readThread(threadId: ThreadId) {
    const result = await this.attempt(() => this.api.call("thread.get", { thread_id: threadId }));
    if (!result) return;
    this.mergeThreads([result.thread]);
    if (this.state.selected === threadId) this.unfoldTo(threadId);
  }

  async spawn(params: ThreadSpawnParams): Promise<Thread | null> {
    const result = await this.attempt(() => this.api.call("thread.spawn", params));
    if (!result) return null;
    this.mergeThreads([result.thread]);
    this.select(result.thread.id);
    return result.thread;
  }

  /** A refusal comes back to where the review was to be started. */
  async startReview(params: ReviewStartParams): Promise<{ thread: Thread } | { error: string }> {
    try {
      const { thread } = await this.api.call("review.start", params);
      this.mergeThreads([thread]);
      this.select(thread.id);
      return { thread };
    } catch (error) {
      return { error: errorMessage(error) };
    }
  }

  async stopClone(threadId: ThreadId): Promise<void> {
    const result = await this.attempt(() => this.api.call("review.stop_clone", { thread_id: threadId }));
    if (result) this.mergeThreads([result.thread]);
  }

  /** `reformat`: only the last answer again, as a report. Why it does not run, if it does not. */
  async runPrereview(threadId: ThreadId, reformat = false): Promise<string | null> {
    try {
      const { thread } = await this.api.call("review.prereview", { thread_id: threadId, reformat });
      this.mergeThreads([thread]);
      return null;
    } catch (error) {
      return errorMessage(error);
    }
  }

  async setFindingDismissed(threadId: ThreadId, finding: string, dismissed: boolean): Promise<void> {
    const params = { thread_id: threadId, finding, dismissed };
    const result = await this.attempt(() => this.api.call("review.set_finding_dismissed", params));
    if (result) this.mergeThreads([result.thread]);
  }

  /** Null: it has none. A finding is back to what the agent says of it once that is what is said. */
  async setSeverity(threadId: ThreadId, about: ReviewCommentAbout, severity: Severity | null): Promise<void> {
    const kept = await this.attempt(() => this.api.call("review.set_severity", { thread_id: threadId, about, severity }));
    if (kept) this.keepDiscussions(threadId, kept);
  }

  /** `change` gets the filter as the clicks before this one left it. */
  setFindingFilter(threadId: ThreadId, change: (now: FindingFilter) => FindingFilter): Promise<void> {
    this.filtering = this.filtering.then(async () => {
      const { hidden, off } = change(filterOf(this.state.threads[threadId]?.prereview));
      const params = { thread_id: threadId, hidden, severities: [...off] };
      const result = await this.attempt(() => this.api.call("review.set_findings_hidden", params));
      if (result) this.mergeThreads([result.thread]);
    });
    return this.filtering;
  }

  async setViewed(threadId: ThreadId, path: string, viewed: boolean): Promise<void> {
    const result = await this.attempt(() => this.api.call("review.set_viewed", { thread_id: threadId, path, viewed }));
    if (result) this.mergeThreads([result.thread]);
  }

  /** Takes the review on to the newest commit; why it stays where it is, if it does. */
  async updateReview(threadId: ThreadId): Promise<string | null> {
    try {
      const { thread } = await this.api.call("review.update", { thread_id: threadId });
      this.mergeThreads([thread]);
      return null;
    } catch (error) {
      return errorMessage(error);
    }
  }

  /** A refusal comes back to the field the question is in. */
  async ask(params: ReviewAskParams): Promise<{ thread: Thread } | { error: string }> {
    try {
      const { thread } = await this.api.call("review.ask", params);
      this.mergeThreads([thread]);
      return { thread };
    } catch (error) {
      return { error: errorMessage(error) };
    }
  }

  /**
   * Keeps what the user typed to the author, brings back the draft there was, or has the agent
   * write one. Why not, if it is refused.
   */
  draftComment(params: ReviewDraftCommentParams): Promise<string | null> {
    return this.orRefusal(() => this.api.call("review.draft_comment", params));
  }

  /** A draft of the user, or one the agent writes out; `comment`: its id. A refusal comes back to the field. */
  async beginComment(params: ReviewBeginCommentParams): Promise<{ comment: string } | { error: string }> {
    try {
      const { thread, comment } = await this.api.call("review.begin_comment", params);
      this.mergeThreads([thread]);
      return { comment };
    } catch (error) {
      return { error: errorMessage(error) };
    }
  }

  /** Its text is kept, and can be brought back from the notice. */
  async putCommentAside(threadId: ThreadId, comment: string): Promise<void> {
    await this.changeComment("review.put_comment_aside", threadId, comment);
    const { threads } = this.state;
    const aside = threads[threadId]?.review_comments?.find(({ id }) => id === comment);
    if (!aside?.text || aside.wanted) return;
    this.notify("The draft is discarded", () => void this.bringBack(threadId, aside));
  }

  private async bringBack(threadId: ThreadId, comment: ReviewComment): Promise<void> {
    const refused = await this.draftComment({ thread_id: threadId, about: aboutOf(comment) });
    if (refused) this.showError(refused);
  }

  async stopComment(threadId: ThreadId, comment: string): Promise<void> {
    await this.changeComment("review.stop_comment", threadId, comment);
  }

  /** Back to the text before this one, or to what the user had typed. */
  async restoreComment(threadId: ThreadId, comment: string, yours = false): Promise<void> {
    const result = await this.attempt(() => this.api.call("review.restore_comment", { thread_id: threadId, comment, yours }));
    if (result) this.mergeThreads([result.thread]);
  }

  /** Whether a link to its lines goes along with it. */
  async linkComment(threadId: ThreadId, comment: string, linked: boolean): Promise<void> {
    const result = await this.attempt(() => this.api.call("review.link_comment", { thread_id: threadId, comment, linked }));
    if (result) this.mergeThreads([result.thread]);
  }

  /** Null when the code host has no page for them. */
  async linesUrl(threadId: ThreadId, { path, commit, first, last }: LinesAt): Promise<string | null> {
    const { url } = await this.api.call("review.lines_url", { thread_id: threadId, path, commit, first, last });
    return url ?? null;
  }

  /** Asks the server whether a comment that nobody saw arrive is there. */
  async checkComment(threadId: ThreadId, comment: string): Promise<void> {
    await this.changeComment("review.check_comment", threadId, comment);
  }

  private async changeComment(
    method: "review.put_comment_aside" | "review.stop_comment" | "review.check_comment",
    threadId: ThreadId,
    comment: string,
  ): Promise<void> {
    const result = await this.attempt(() => this.api.call(method, { thread_id: threadId, comment }));
    if (result) this.mergeThreads([result.thread]);
  }

  /** Why not, if it is refused. */
  rewriteComment(params: ReviewRewriteCommentParams): Promise<string | null> {
    return this.orRefusal(() => this.api.call("review.rewrite_comment", params));
  }

  editComment(threadId: ThreadId, comment: string, text: string): Promise<string | null> {
    return this.orRefusal(() => this.api.call("review.edit_comment", { thread_id: threadId, comment, text }));
  }

  /** Whether it arrived comes with the thread; a refusal means that nothing was sent. */
  sendComment(params: ReviewSendCommentParams): Promise<string | null> {
    return this.orRefusal(() => this.api.call("review.send_comment", params));
  }

  /** What came of it comes with the thread; a refusal means that nothing was sent. */
  submitReview(params: ReviewSubmitParams): Promise<string | null> {
    return this.orRefusal(() => this.api.call("review.submit", params));
  }

  /** The comments the user began on the code host's own site. */
  async reviewBegun(threadId: ThreadId): Promise<{ begun: BegunComment[] } | { error: string }> {
    try {
      const { comments } = await this.api.call("review.begun", { thread_id: threadId });
      return { begun: comments };
    } catch (error) {
      return { error: errorMessage(error) };
    }
  }

  /** `fresh`: as the code host has them now. What came of asking it is in the answer. */
  async readDiscussions(threadId: ThreadId, fresh = false): Promise<void> {
    try {
      this.keepDiscussions(threadId, await this.api.call("review.discussions", { thread_id: threadId, fresh }));
    } catch (error) {
      const problem = errorMessage(error);
      this.keepDiscussions(threadId, { ...this.state.discussions[threadId], problem });
    }
  }

  /** Closes a discussion for everybody on the code host, or opens it again. */
  async resolveDiscussion(threadId: ThreadId, discussion: string, resolved: boolean): Promise<boolean> {
    const params = { thread_id: threadId, discussion, resolved };
    const kept = await this.attempt(() => this.api.call("review.resolve", params));
    if (kept) this.keepDiscussions(threadId, kept);
    return Boolean(kept);
  }

  /** An agent compares that thread with the code, or without one all that are open, and looks for
   *  new problems. Why it does not begin, if it does not. */
  async checkThreads(threadId: ThreadId, about?: ReviewCommentAbout): Promise<string | null> {
    try {
      this.keepDiscussions(threadId, await this.api.call("review.check", { thread_id: threadId, about }));
      return null;
    } catch (error) {
      return errorMessage(error);
    }
  }

  /** Stops the check, or puts away one that came to nothing. */
  async stopCheck(threadId: ThreadId, about?: ReviewCommentAbout): Promise<void> {
    const kept = await this.attempt(() => this.api.call("review.stop_check", { thread_id: threadId, about }));
    if (kept) this.keepDiscussions(threadId, kept);
  }

  /** The user looks at that part of a thread of the review. */
  async seeReviewThread(threadId: ThreadId, about: ReviewCommentAbout, part: ReviewThreadPart): Promise<void> {
    const kept = await this.attempt(() => this.api.call("review.see", { thread_id: threadId, about, part }));
    if (kept) this.keepDiscussions(threadId, kept);
  }

  private keepDiscussions(threadId: ThreadId, kept: KeptDiscussions) {
    this.set({ discussions: { ...this.state.discussions, [threadId]: kept } });
  }

  async reviewApproval(threadId: ThreadId): Promise<{ approval: ReviewApproval } | { error: string }> {
    try {
      return { approval: await this.api.call("review.approval", { thread_id: threadId }) };
    } catch (error) {
      return { error: errorMessage(error) };
    }
  }

  /** Approves of the commit `head`, or without one takes the approval back. */
  async decideReview(threadId: ThreadId, head: string | null): Promise<ReviewApproveResult> {
    try {
      return await (head === null
        ? this.api.call("review.take_back_approval", { thread_id: threadId })
        : this.api.call("review.approve", { thread_id: threadId, head }));
    } catch (error) {
      return { outcome: { kind: "refused", message: errorMessage(error) } };
    }
  }

  private async orRefusal(call: () => Promise<{ thread: Thread }>): Promise<string | null> {
    try {
      const { thread } = await call();
      this.mergeThreads([thread]);
      return null;
    } catch (error) {
      return errorMessage(error);
    }
  }

  async setQuestionDone(threadId: ThreadId, done: boolean): Promise<void> {
    const result = await this.attempt(() => this.api.call("review.set_question_done", { thread_id: threadId, done }));
    if (result) this.mergeThreads([result.thread]);
  }

  /** A thread made by a call of someone else's: it is known before the daemon tells of it. */
  adopt = (thread: Thread) => this.mergeThreads([thread]);

  async deleteQuestion(threadId: ThreadId): Promise<void> {
    const result = await this.attempt(() => this.api.call("review.delete_question", { thread_id: threadId }));
    if (result) this.mergeThreads([result.thread]);
  }

  async fork(params: ThreadForkParams): Promise<Thread | null> {
    const result = await this.attempt(() => this.api.call("thread.fork", params));
    if (!result) return null;
    this.mergeThreads([result.thread]);
    this.select(result.thread.id);
    return result.thread;
  }

  /** What a rewind would do; a refusal comes back as the preview's blocker. */
  async rewindPreview(params: ThreadRewindParams): Promise<RewindPreview> {
    try {
      return await this.api.call("thread.rewind_preview", params);
    } catch (error) {
      return { number: 0, later_turns: 0, blocker: errorMessage(error), files: [] };
    }
  }

  /** A refusal comes back to the asking dialog instead of the global error. */
  async rewind(params: ThreadRewindParams): Promise<ThreadRewindResult | { error: string }> {
    try {
      const result = await this.api.call("thread.rewind", params);
      this.mergeThreads([result.thread]);
      return result;
    } catch (error) {
      return { error: errorMessage(error) };
    }
  }

  /** Where the files as they stood after a turn would come from in a fork; null when nothing holds them. */
  async turnFiles(threadId: ThreadId, turnId: TurnId): Promise<TurnFiles | null> {
    try {
      const { turns } = await this.api.call("thread.turns", { thread_id: threadId });
      return turns.find((turn) => turn.turn_id === turnId)?.files ?? null;
    } catch {
      return null;
    }
  }

  /** The source thread and its timeline up to the fork point. */
  async forkOrigin(fork: Thread): Promise<{ source: Thread; timeline: Timeline } | null> {
    const origin = fork.forked_from;
    if (!origin) return null;
    return this.attempt(async () => {
      const [{ thread }, { events }] = await Promise.all([
        this.api.call("thread.get", { thread_id: origin.thread }),
        this.api.call("thread.events", { thread_id: origin.thread, after: 0, until: origin.seq, brief: briefTimeline() }),
      ]);
      return { source: thread, timeline: applyEvents(emptyTimeline, events) };
    });
  }

  /** `context` reaches the agent as a note. */
  async send(
    threadId: ThreadId,
    text: string,
    delivery: SendMode,
    context: MessageContext[] = [],
    attachments: NewAttachment[] = [],
  ): Promise<boolean> {
    const result = await this.attempt(() =>
      this.api.call("thread.send", { thread_id: threadId, text, delivery, context, attachments }),
    );
    return result !== null;
  }

  private setComments(threadId: ThreadId, comments: readonly LineComment[]) {
    this.set({ comments: { ...this.state.comments, [threadId]: comments } });
  }

  /** The daemon keeps them current afterwards. */
  async loadComments(threadId: ThreadId): Promise<void> {
    const result = await this.attempt(() =>
      this.api.call("comment.list", { thread_id: threadId, include_resolved: true }),
    );
    if (result) this.setComments(threadId, result.comments);
  }

  async addComment(params: CommentAddParams): Promise<boolean> {
    const result = await this.attempt(() => this.api.call("comment.add", params));
    if (!result) return false;
    const known = this.state.comments[params.thread_id] ?? [];
    if (!known.some((comment) => comment.id === result.comment.id)) {
      this.setComments(params.thread_id, [...known, result.comment]);
    }
    return true;
  }

  async resolveComments(threadId: ThreadId, ids: CommentId[], reopen = false): Promise<void> {
    const result = await this.attempt(() => this.api.call("comment.resolve", { comment_ids: ids, reopen }));
    if (!result) return;
    const changed = new Map(result.comments.map((comment) => [comment.id, comment]));
    const known = this.state.comments[threadId] ?? [];
    this.setComments(threadId, known.map((comment) => changed.get(comment.id) ?? comment));
  }

  async deleteComment(threadId: ThreadId, id: CommentId): Promise<void> {
    const result = await this.attempt(() => this.api.call("comment.delete", { comment_id: id }));
    if (!result) return;
    const known = this.state.comments[threadId] ?? [];
    this.setComments(threadId, known.filter((comment) => comment.id !== id));
  }

  async unqueue(threadId: ThreadId, queueId: string): Promise<ThreadUnqueueResult | null> {
    return this.attempt(() => this.api.call("thread.unqueue", { thread_id: threadId, queue_id: queueId }));
  }

  attachmentUrl(threadId: ThreadId, path: string): Promise<string | null> {
    const known = this.attachmentUrls.get(path);
    if (known) return known;
    const read = this.api
      .call("thread.attachment", { thread_id: threadId, path })
      .then(({ mime, data }) => `data:${mime};base64,${data}`)
      .catch(() => {
        // Failures are not cached: the next look asks again.
        this.attachmentUrls.delete(path);
        return null;
      });
    this.attachmentUrls.set(path, read);
    return read;
  }

  async resetConversation(threadId: ThreadId): Promise<boolean> {
    const result = await this.attempt(() => this.api.call("thread.reset", { thread_id: threadId }));
    if (result) this.mergeThreads([result.thread]);
    return result !== null;
  }

  async compact(threadId: ThreadId): Promise<boolean> {
    const result = await this.attempt(() => this.api.call("thread.compact", { thread_id: threadId }));
    if (result) this.mergeThreads([result.thread]);
    return result !== null;
  }

  stop(threadId: ThreadId) {
    return this.attempt(() => this.api.call("thread.stop", { thread_id: threadId, mode: "interrupt" }));
  }

  /** Resolves once the task ended; until then the thread itself says that it is stopping. */
  async stopTask(threadId: ThreadId, task: string, what: string) {
    try {
      await this.api.call("thread.stop_task", { thread_id: threadId, task_id: task });
    } catch (error) {
      this.showError(`Could not stop ${what}: ${errorMessage(error)}`);
    }
  }

  /** Has the agent told now of what the user stopped, instead of with the next message. */
  reportStopped(threadId: ThreadId) {
    return this.attempt(() => this.api.call("thread.report_stopped", { thread_id: threadId }));
  }

  resolve(threadId: ThreadId, interactionId: InteractionId, resolution: InteractionResolution) {
    return this.attempt(() =>
      this.api.call("interaction.resolve", {
        thread_id: threadId,
        interaction_id: interactionId,
        resolution,
      }),
    );
  }

  /** The value goes to the daemon's store and is not kept here. */
  async answerSecret(threadId: ThreadId, interactionId: InteractionId, value: string | null) {
    const done = await this.attempt(() =>
      this.api.call("secret.answer", { thread_id: threadId, interaction_id: interactionId, value }),
    );
    return done !== null;
  }

  async setSecret(name: string, scope: SecretScope, value: string): Promise<SecretInfo | { error: string }> {
    try {
      return (await this.api.call("secret.set", { name, scope, value })).secret;
    } catch (error) {
      return { error: errorMessage(error) };
    }
  }

  /** Begin signing in to an MCP server: the page to open and the sign-in to finish. */
  /** With `paste`, the daemon does not listen: the address the browser ends on is pasted. */
  async mcpLogin(name: string, paste = false): Promise<McpLoginResult | { error: string }> {
    try {
      return await this.api.call("mcp.login", { name, ...(paste ? { paste } : {}) });
    } catch (error) {
      return { error: errorMessage(error) };
    }
  }

  /** Resolves once signed in: when the browser comes back, or with the address it was sent to. */
  async mcpLoginFinish(loginId: string, response?: string): Promise<{ error: string } | null> {
    try {
      await this.api.call("mcp.login_finish", { login_id: loginId, ...(response ? { response } : {}) });
      return null;
    } catch (error) {
      return { error: errorMessage(error) };
    }
  }

  async mcpLogout(name: string) {
    return (await this.attempt(() => this.api.call("mcp.logout", { name }))) !== null;
  }

  /** Whether an HTTP server answers 401, so it signs in with OAuth; false when it cannot be asked. */
  async mcpProbe(url: string, headers: Record<string, string>): Promise<boolean> {
    try {
      return (await this.api.call("mcp.probe", { url, headers })).oauth;
    } catch {
      return false;
    }
  }

  async deleteSecret(name: string, scope: SecretScope) {
    return (await this.attempt(() => this.api.call("secret.delete", { name, scope }))) !== null;
  }

  async setMode(threadId: ThreadId, mode: PermissionMode | null) {
    const result = await this.attempt(() =>
      this.api.call("thread.set_mode", { thread_id: threadId, permission_mode: mode }),
    );
    if (result) this.mergeThreads([result.thread]);
  }

  async setAutoResume(threadId: ThreadId, enabled: boolean | null) {
    const result = await this.attempt(() => this.api.call("thread.set_auto_resume", { thread_id: threadId, enabled }));
    if (result) this.mergeThreads([result.thread]);
  }

  async cancelResume(threadId: ThreadId) {
    const result = await this.attempt(() => this.api.call("thread.cancel_resume", { thread_id: threadId }));
    if (result) this.mergeThreads([result.thread]);
  }

  async deliver(threadId: ThreadId, mode: DeliverMode): Promise<string | null> {
    const result = await this.attempt(() => this.api.call("thread.deliver", { thread_id: threadId, mode }));
    if (result) this.notify(result.message);
    return result?.message ?? null;
  }

  async isolate(threadId: ThreadId, environment: string, carryChanges: boolean): Promise<boolean> {
    const result = await this.attempt(() =>
      this.api.call("thread.isolate", { thread_id: threadId, environment, carry_changes: carryChanges }),
    );
    if (result) this.mergeThreads([result.thread]);
    return result !== null;
  }

  async rename(threadId: ThreadId, title: string): Promise<boolean> {
    const result = await this.attempt(() => this.api.call("thread.rename", { thread_id: threadId, title }));
    if (result) this.mergeThreads([result.thread]);
    return result !== null;
  }

  async setAgent(
    threadId: ThreadId,
    provider: ProviderId,
    model: string | null,
    effort: string | null,
  ): Promise<boolean> {
    const result = await this.attempt(() =>
      this.api.call("thread.set_agent", { thread_id: threadId, provider, model, effort }),
    );
    if (result) this.mergeThreads([result.thread]);
    // Until the settings name an agent for reviews, the next one starts with it.
    if (result?.thread.review && !this.state.settings?.settings.reviews?.agent) {
      saveJson(REVIEW_AGENT, { provider, model, effort } satisfies PickedAgent);
    }
    return result !== null;
  }

  /**
   * The daemon's settings as they are now. Another program or environment may offer other
   * models, so then the lists already read are asked for again.
   */
  private adoptSettings(result: SettingsResult) {
    const was = this.state.settings?.settings;
    this.set({ settings: result });
    if (!was || sameSettings({ programs: was.programs, providers: was.providers }, { programs: result.settings.programs, providers: result.settings.providers })) {
      return;
    }
    const listed = Object.keys(this.state.models) as ProviderId[];
    this.set({ models: {} });
    for (const provider of listed) void this.loadModels(provider);
  }

  /** A program may have been installed meanwhile. */
  async reloadSettings() {
    const settings = await this.attempt(() => this.api.call("settings.get", {}));
    if (settings) this.adoptSettings(settings);
  }

  /** Has the daemon look for the agents' programs again: where agents are picked, and on demand. */
  reloadAgents = async () => {
    const agents = await this.attempt(() => this.api.call("agent.list", {}));
    if (agents) this.set({ agents });
  };

  async saveSettings(settings: Settings): Promise<boolean> {
    const result = await this.attempt(() => this.api.call("settings.set", { settings }));
    if (result) this.adoptSettings(result);
    return result !== null;
  }

  /**
   * The settings are read again first, so neither a change from the CLI nor an
   * unsaved draft of the settings screen is lost.
   */
  async changeSettings(change: (settings: Settings) => Settings): Promise<boolean> {
    const current = await this.attempt(() => this.api.call("settings.get", {}));
    if (!current) return false;
    const result = await this.attempt(() => this.api.call("settings.set", { settings: change(current.settings) }));
    if (result) this.adoptSettings(result);
    return result !== null;
  }

  previewColor(id: ProjectId, color: IconColor | null) {
    this.set({ colorPreview: { id, color } });
  }

  dropColorPreview(id: ProjectId) {
    if (this.state.colorPreview?.id === id) this.set({ colorPreview: null });
  }

  /** A `null` icon or color means the default and clears one the project had. */
  async saveProject(
    id: ProjectId | null,
    name: string,
    folders: string[],
    icon: ProjectIcon | null,
    color: IconColor | null,
  ): Promise<Project | null> {
    const result = await this.attempt(() =>
      id
        ? this.api.call("project.update", { id, name, folders, icon, color })
        : this.api.call("project.create", { name, folders, icon, color }),
    );
    if (!result) return null;
    const others = this.state.projects.filter((project) => project.id !== result.project.id);
    const projects = id ? this.state.projects.map((p) => (p.id === id ? result.project : p)) : [...others, result.project];
    this.set({ projects });
    return result.project;
  }

  async deleteProject(id: ProjectId) {
    const done = await this.attempt(() => this.api.call("project.delete", { id }));
    if (done) this.set({ projects: this.state.projects.filter((project) => project.id !== id) });
  }

  /** The daemon's refusal comes back to the dialog instead of the global error. */
  async saveAutomation(id: AutomationId | null, spec: AutomationSpec): Promise<AutomationEntry | { error: string }> {
    try {
      const { automation } = id
        ? await this.api.call("automation.update", { id, spec })
        : await this.api.call("automation.create", spec);
      this.putAutomation(automation);
      return automation;
    } catch (error) {
      return { error: errorMessage(error) };
    }
  }

  async setAutomationEnabled(id: AutomationId, enabled: boolean) {
    const result = await this.attempt(() => this.api.call("automation.set_enabled", { id, enabled }));
    if (result) this.putAutomation(result.automation);
  }

  async deleteAutomation(id: AutomationId) {
    const done = await this.attempt(() => this.api.call("automation.delete", { id }));
    if (done) this.set({ automations: this.state.automations.filter((entry) => entry.automation.id !== id) });
  }

  /** The run may have been skipped. */
  async runAutomation(id: AutomationId): Promise<AutomationRun | null> {
    const result = await this.attempt(() => this.api.call("automation.run", { id }));
    if (!result) return null;
    const known = this.state.automations.find((entry) => entry.automation.id === id);
    if (known) this.putAutomation({ ...known, last_run: result.run });
    return result.run;
  }

  automationRuns(id: AutomationId, limit?: number): Promise<AutomationRun[] | null> {
    return this.attempt(async () => (await this.api.call("automation.runs", { id, limit: limit ?? null })).runs);
  }

  private putAutomation(entry: AutomationEntry) {
    this.set({ automations: withAutomation(this.state.automations, entry) });
  }

  async setThreadMcp(threadId: ThreadId, server: string, enabled: boolean): Promise<boolean> {
    const result = await this.attempt(() =>
      this.api.call("thread.set_mcp", { thread_id: threadId, server, enabled }),
    );
    if (result) this.mergeThreads([result.thread]);
    return result !== null;
  }

  async setParent(threadId: ThreadId, parent: ThreadId | null) {
    const result = await this.attempt(() =>
      this.api.call("thread.set_parent", { thread_id: threadId, parent }),
    );
    if (result) this.mergeThreads([result.thread]);
  }

  async setProject(threadId: ThreadId, project: ProjectId | null) {
    const result = await this.attempt(() =>
      this.api.call("thread.set_project", { thread_id: threadId, project }),
    );
    if (result) {
      this.mergeThreads([result.thread]);
      // Moved into a folded project it would vanish; unfold it so it is seen landing.
      const key = project && projectGroupKey(project);
      if (key && this.state.foldedGroups.has(key)) this.foldGroups([key], false);
    }
  }

  /**
   * Archives the whole subtree. Threads that stayed (refused, or kept for a refusal
   * under them) come back with the reason for the user to confirm with `force`.
   * `stopTerminals`: the user was told of what runs in their terminals and would end.
   * From a review that goes while it is open, the window goes to the other reviews.
   */
  async archive(threadId: ThreadId, force: boolean, stopTerminals = false): Promise<Stayed[] | null> {
    const progress = this.nextSubscription++;
    this.archiveRuns.set(progress, threadId);
    this.set({ archives: { ...this.state.archives, [threadId]: [] } });
    try {
      const result = await this.api.call("thread.archive", {
        thread_id: threadId,
        force,
        descendants: true,
        progress,
        ...(stopTerminals && { stop_terminals: true }),
      });
      const changed = [result.thread, ...(result.archived ?? [])];
      this.mergeThreads(changed);
      const gone = changed.filter((thread) => thread.archived);
      if (gone.some((thread) => thread.review) && gone.some((thread) => thread.id === this.state.selected)) {
        const fromList = this.state.shown === null;
        this.openView(REVIEWS_VIEW);
        if (fromList) this.showList();
      }
      return stayedAfter(result, this.state.threads);
    } catch (error) {
      this.fail(error);
      return null;
    } finally {
      this.archiveRuns.delete(progress);
      const archives = { ...this.state.archives };
      delete archives[threadId];
      this.set({ archives });
    }
  }

  /** A thread that could not be checked is left out: archiving then refuses it and says why. */
  async uncommitted(threads: readonly Thread[]): Promise<Set<ThreadId>> {
    const found = await Promise.all(
      threads.map((thread) =>
        this.api
          .call("thread.changes", { thread_id: thread.id, scope: { kind: "unsaved" } })
          .then(({ changes }) => (changes.files.length > 0 ? thread.id : null))
          .catch(() => null),
      ),
    );
    return new Set(found.filter((id): id is ThreadId => id !== null));
  }
}

function positionKey(threadId: ThreadId, tabId: string): string {
  return `${threadId}\n${tabId}`;
}

let appStore: AppStore | null = null;

export function provideStore(store: AppStore) {
  appStore = store;
}

export function store(): AppStore {
  if (!appStore) throw new Error("the store is not set up");
  return appStore;
}

/** `select` must return a stable value, as `useSyncExternalStore` requires. */
export function useApp<T>(select: (state: AppState) => T): T {
  const current = store();
  return useSyncExternalStore(current.subscribe, () => select(current.getState()));
}
