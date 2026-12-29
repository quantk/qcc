import { baseName, elapsed, relativePath, relativeTime, tailPath } from "../util/format";
import type { AgentListResult, PermissionMode, PluginInfo, Project, ProviderInfo, Thread, ThreadReview } from "../api/protocol.gen";
import { agentOf } from "./agents";
import { plainLine } from "./plainLine";
import { doing, progressText, todoProgress, todosOf } from "./todos";

export function visiblePlugins(plugins: readonly PluginInfo[], showExamples: boolean): readonly PluginInfo[] {
  return plugins.filter((plugin) => plugin.enabled !== false && (showExamples || !plugin.example));
}

export function withPlugin(plugins: readonly PluginInfo[], info: PluginInfo): readonly PluginInfo[] {
  return plugins.some((plugin) => plugin.id === info.id)
    ? plugins.map((plugin) => (plugin.id === info.id ? info : plugin))
    : [...plugins, info];
}

export function providersOf(plugins: readonly PluginInfo[]): ProviderInfo[] {
  return plugins.flatMap((plugin) => plugin.providers);
}

/** The agents offered for new threads: on, by the user's choice or because they are installed. */
export function pickableProviders(plugins: readonly PluginInfo[], agents: AgentListResult | null): ProviderInfo[] {
  // Until the daemon says which there are, none is left out.
  return providersOf(plugins).filter((provider) => agentOf(agents, provider.id)?.enabled !== false);
}

export function environmentsOf(plugins: readonly PluginInfo[]) {
  return plugins.flatMap((plugin) => plugin.environments);
}

export function changesShown(thread: Thread, plugins: readonly PluginInfo[]): boolean {
  if (thread.environment) return thread.environment.state === "ready";
  return environmentsOf(plugins).some((environment) => environment.inspects_directories);
}

export function findProvider(plugins: readonly PluginInfo[], id: string): ProviderInfo | undefined {
  return providersOf(plugins).find((provider) => provider.id === id);
}

export function providerName(plugins: readonly PluginInfo[], id: string): string {
  return findProvider(plugins, id)?.name ?? id;
}

export function threadTitle(thread: Pick<Thread, "title"> | undefined): string {
  return thread?.title ?? "New thread";
}

/** Where the thread was asked to work, not its worktree. */
export function folderOf(thread: Thread): string {
  return thread.environment?.source_dir ?? thread.cwd;
}

/**
 * A thread in a worktree is named after the checkout it was made from: the worktree's
 * own folder names the task, not the repository. A review names the repository itself: the
 * folder may be a clone of qcc's own.
 */
export function threadProject(thread: Thread): { name: string; path: string } {
  const path = folderOf(thread);
  return { name: thread.review?.repository ?? baseName(path), path };
}

/** `Claude Code` → `CC`, `Codex` → `Co`. */
export function providerMark(name: string): string {
  const words = name.split(/[\s_-]+/).filter(Boolean);
  const [first, second] = words;
  if (first === undefined) return "?";
  if (second !== undefined) return (initial(first) + initial(second)).toUpperCase();
  const [, next = ""] = [...first];
  return initial(first).toUpperCase() + next;
}

export type AgentMark = { kind: "logo"; name: string; src: string } | { kind: "initials"; name: string; text: string };

export function agentMark(plugins: readonly PluginInfo[], id: string): AgentMark {
  const provider = findProvider(plugins, id);
  const name = provider?.name ?? id;
  const icon = provider?.icon?.trim();
  // The daemon already drops non-SVG icons; this guards against an older daemon.
  // As an image, an SVG runs no scripts of its own.
  if (icon?.startsWith("<svg") && icon.endsWith("</svg>")) {
    return { kind: "logo", name, src: `data:image/svg+xml,${encodeURIComponent(icon)}` };
  }
  return { kind: "initials", name, text: providerMark(name) };
}

/** Whole even when the first character is not one UTF-16 unit. */
function initial(word: string): string {
  return String.fromCodePoint(word.codePointAt(0) ?? 63);
}

type GroupBase = {
  key: string;
  /** Only those shown. */
  threads: Thread[];
  latest: number;
  /** Shown or not. */
  archived: number;
};

export type ThreadGroup =
  | (GroupBase & { kind: "project"; project: Project })
  | (GroupBase & { kind: "folder"; folder: string })
  | (GroupBase & {
      kind: "repository";
      repository: string;
      server: string;
      /** Another server has a repository of the same name in the list. */
      ambiguous: boolean;
    });

/** Begins the keys of the groups in the list of reviews, which are folded and pinned apart from those among the threads. */
export const REVIEW_GROUPS = "reviews/";

/** Which groups list their archived threads: every one, of the threads or of the reviews, or those picked one by one. */
export type ArchivedShown = { all: boolean; allReviews?: boolean; groups: ReadonlySet<string> };

export const ALL_ARCHIVED: ArchivedShown = { all: true, allReviews: true, groups: new Set() };

/** Groups no longer in `existing` are forgotten; with it null, none is. */
export function toggleGroupArchived(
  groups: ReadonlySet<string>,
  key: string,
  existing: ReadonlySet<string> | null,
): Set<string> {
  const next = new Set(groups);
  if (!next.delete(key)) next.add(key);
  if (existing) for (const each of next) if (!existing.has(each)) next.delete(each);
  return next;
}

/** Whether every group beside that one lists them. */
export function showsAllArchived(shown: ArchivedShown, key: string): boolean {
  return key.startsWith(REVIEW_GROUPS) ? (shown.allReviews ?? false) : shown.all;
}

export function showsArchived(shown: ArchivedShown, key: string): boolean {
  return showsAllArchived(shown, key) || shown.groups.has(key);
}

export function projectGroupKey(project: string): string {
  return `project:${project}`;
}

/** The review the thread is or was started from, at any depth; the uppermost if there are more. */
export function reviewOf(thread: Thread, all: Readonly<Record<string, Thread>>): Thread | undefined {
  let found: Thread | undefined;
  let current: Thread | undefined = thread;
  for (let step = 0; current && step <= MAX_ANCESTORS; step++) {
    if (current.review) found = current;
    current = current.parent ? all[current.parent] : undefined;
  }
  return found;
}

/** The server a review is on: what comes before the repository in its address. */
export function reviewServer({ url, repository }: Pick<ThreadReview, "url" | "repository">): string {
  const address = url.replace(/^https?:\/\//i, "");
  const at = address.toLowerCase().indexOf(`/${repository.toLowerCase()}/`);
  return at > 0 ? address.slice(0, at) : address.replace(/\/.*$/, "");
}

function repositoryGroup(review: ThreadReview, scope: string): ThreadGroup & { kind: "repository" } {
  const server = reviewServer(review);
  const key = `${scope}repository:${server}/${review.repository}`.toLowerCase();
  return { kind: "repository", key, repository: review.repository, server, ambiguous: false, threads: [], latest: 0, archived: 0 };
}

function markAmbiguous(groups: Iterable<ThreadGroup>): void {
  const named = new Map<string, (ThreadGroup & { kind: "repository" })[]>();
  for (const group of groups) {
    if (group.kind !== "repository") continue;
    const name = group.repository.toLowerCase();
    named.set(name, [...(named.get(name) ?? []), group]);
  }
  for (const same of named.values()) for (const group of same) group.ambiguous = same.length > 1;
}

/**
 * A family stays together under its root's group, wherever its members work. Every
 * project is listed, even without threads; a folder and a repository only while it has a
 * thread to show. The list of reviews is by repository; among the threads only a review that is
 * in no project is, since its folder may be a clone of qcc's own.
 */
export function threadGroups(
  threads: readonly Thread[],
  all: Readonly<Record<string, Thread>>,
  projects: readonly Project[],
  archived: ArchivedShown = ALL_ARCHIVED,
  scope: "" | typeof REVIEW_GROUPS = "",
): ThreadGroup[] {
  const known = new Map(projects.map((project) => [project.id, project]));
  const groups = new Map<string, ThreadGroup>();
  for (const project of scope === "" ? projects : []) {
    const key = projectGroupKey(project.id);
    groups.set(key, { kind: "project", key, project, threads: [], latest: project.created_at, archived: 0 });
  }
  for (const thread of threads) {
    const root = rootOf(thread, all);
    const project = root.project ? known.get(root.project) : undefined;
    const review = scope === "" ? !project && root.review : reviewOf(thread, all)?.review;
    const made: ThreadGroup = review
      ? repositoryGroup(review, scope)
      : { kind: "folder", key: `folder:${folderOf(root)}`, folder: folderOf(root), threads: [], latest: 0, archived: 0 };
    const key = project && !review ? projectGroupKey(project.id) : made.key;
    const group = groups.get(key) ?? made;
    groups.set(key, group);
    if (thread.archived) group.archived++;
    if (thread.archived && !showsArchived(archived, key)) continue;
    group.threads.push(thread);
    group.latest = Math.max(group.latest, thread.updated_at);
  }
  const ordered = [...groups.values()]
    .filter((group) => group.threads.length > 0 || group.kind === "project")
    .sort((a, b) => b.latest - a.latest);
  markAmbiguous(ordered);
  return [...ordered.filter((group) => group.kind === "project"), ...ordered.filter((group) => group.kind !== "project")];
}

export type Attention = "archived" | "failed" | "waiting" | "active" | "idle";

export function attentionOf(thread: Thread): Attention {
  if (thread.archived) return "archived";
  if ((thread.pending_interactions ?? []).length > 0) return "waiting";
  if (thread.status === "active") return "active";
  if (thread.status === "failed" || thread.last_turn_status === "failed") return "failed";
  return "idle";
}

export function failureText(thread: Thread): string {
  return thread.status === "failed" ? "The session failed" : "The last turn failed";
}

export function cardTime(thread: Thread, now: number): string {
  return attentionOf(thread) === "active" && thread.turn_started_at
    ? elapsed(now - thread.turn_started_at)
    : relativeTime(thread.updated_at, now);
}

export const attentionLabel: Record<Attention, string> = {
  archived: "Archived",
  failed: "Failed",
  waiting: "Waiting for your answer",
  active: "Working",
  idle: "Idle",
};

export const modeLabel: Record<PermissionMode, string> = {
  "read-only": "Read only",
  ask: "Ask every time",
  "accept-edits": "Accept edits",
  auto: "Auto review",
  full: "Full access",
};

/** Strictest first, as the daemon orders them. */
export const MODE_ORDER: readonly PermissionMode[] = ["read-only", "ask", "accept-edits", "auto", "full"];

/**
 * A thread may not run looser than its parent; a parent without a mode allows only
 * `ask` and the agent's own configuration (mirrors the daemon's `check_ceiling`).
 */
export function allowedModes(
  modes: readonly PermissionMode[],
  parent: Thread | undefined,
): { modes: PermissionMode[]; agentDefault: boolean } {
  if (!parent) return { modes: [...modes], agentDefault: true };
  const ceiling = MODE_ORDER.indexOf(parent.permission_mode ?? "ask");
  return {
    modes: modes.filter((mode) => MODE_ORDER.indexOf(mode) <= ceiling),
    agentDefault: !parent.permission_mode,
  };
}

/** `null` is the agent's own configuration, offered only where `allowedModes` allows it. */
export function modeChoices(
  modes: readonly PermissionMode[],
  parent: Thread | undefined,
): { value: PermissionMode | null; label: string }[] {
  const allowed = allowedModes(modes, parent);
  return [
    ...(allowed.agentDefault ? [{ value: null, label: "Agent default" }] : []),
    ...allowed.modes.map((mode) => ({ value: mode, label: modeLabel[mode] })),
  ];
}

export type RowStatus = { text: string; tone: "waiting" | "failed" | "quiet" };

export function rowStatus(thread: Thread, unread: boolean): RowStatus | null {
  const attention = attentionOf(thread);
  if (attention === "waiting") return { text: "Needs your answer", tone: "waiting" };
  if (attention === "idle" && unread) return { text: "New reply", tone: "quiet" };
  if (attention === "failed") return { text: "Failed", tone: "failed" };
  const activity = attention === "active" ? activityText(thread) : "";
  return activity ? { text: activity, tone: "quiet" } : null;
}

/** The line of the agent's last reply, if that is the last thing it did. */
export function saidText(thread: Thread): string {
  return thread.activity?.kind === "agentMessage" ? plainLine(thread.activity.detail) : "";
}

export function childStatus(thread: Thread): string {
  const attention = attentionOf(thread);
  if (attention === "active") return activityText(thread) || "Working";
  if (attention === "waiting") return "Waiting for your answer";
  if (attention === "failed") return failureText(thread);
  if (thread.last_turn_status === "interrupted") return "Stopped";
  if (!thread.last_turn_status) return "Not started";
  return saidText(thread) || "Done";
}

export function activityText(thread: Thread): string {
  if (!thread.activity) return "";
  const { kind, detail, status } = thread.activity;
  // Paths inside the working directory read better without it.
  const path = relativePath(detail, thread.cwd);
  switch (kind) {
    case "agentMessage":
      return saidText(thread) || (status === "pending" ? "Writing…" : "");
    case "reasoning":
      return status === "pending" ? "Thinking…" : "Thought it over";
    case "plan":
      return detail ? `Plan: ${plainLine(detail)}` : "Planning…";
    case "todos": {
      const progress = todoProgress(todosOf(thread));
      if (!progress.current) return `Tasks: ${progressText(progress)} done`;
      // An active form (`Running the tests`) reads on its own; a bare entry needs a label.
      return progress.current.active_form?.trim()
        ? plainLine(doing(progress.current))
        : `Task: ${plainLine(progress.current.text)}`;
    }
    case "command":
      return `Run ${detail}`;
    case "fileChange":
      return `Edit ${tailPath(path, 48)}`;
    case "fileRead":
      return `Read ${tailPath(path, 48)}`;
    case "search":
      return `Search ${detail}`;
    case "tool":
    case "extension":
      return detail;
  }
}

/** A guard against cycles, not a limit anyone reaches. */
const MAX_ANCESTORS = 32;

export function rootOf(thread: Thread, threads: Readonly<Record<string, Thread>>): Thread {
  let current = thread;
  for (let step = 0; step < MAX_ANCESTORS && current.parent; step++) {
    const parent = threads[current.parent];
    if (!parent) break;
    current = parent;
  }
  return current;
}

/** A plugin's `hidden` service threads are left out: the plugin shows them itself. */
export function childrenOf(threads: readonly Thread[], id: string): Thread[] {
  return threads
    .filter((thread) => thread.parent === id && !thread.hidden)
    .sort((a, b) => a.created_at - b.created_at);
}

export type TreeRow = {
  thread: Thread;
  depth: number;
  children: number;
  collapsed: boolean;
  /** At every depth. */
  hidden: number;
  /** The most pressing state among the hidden ones, so a collapsed row still shows it. */
  hiddenAttention: Attention | null;
};

const URGENCY: readonly Attention[] = ["waiting", "failed", "active", "idle", "archived"];

/** `pinned` threads come first among their siblings. */
export function threadTree(
  threads: readonly Thread[],
  collapsed: ReadonlySet<string> = new Set(),
  pinned: ReadonlySet<string> = new Set(),
): TreeRow[] {
  const known = new Set(threads.map((thread) => thread.id));
  const descendants = (thread: Thread, depth: number): Thread[] =>
    depth >= MAX_ANCESTORS
      ? []
      : childrenOf(threads, thread.id).flatMap((child) => [child, ...descendants(child, depth + 1)]);

  const pinnedFirst = (list: Thread[]) =>
    pinned.size === 0 ? list : [...list.filter((each) => pinned.has(each.id)), ...list.filter((each) => !pinned.has(each.id))];

  const rows: TreeRow[] = [];
  const visit = (thread: Thread, depth: number) => {
    const children = pinnedFirst(childrenOf(threads, thread.id));
    const folded = children.length > 0 && collapsed.has(thread.id);
    const hidden = folded ? descendants(thread, depth) : [];
    const states = new Set(hidden.map(attentionOf));
    rows.push({
      thread,
      depth,
      children: children.length,
      collapsed: folded,
      hidden: hidden.length,
      hiddenAttention: URGENCY.find((state) => states.has(state)) ?? null,
    });
    if (!folded && depth < MAX_ANCESTORS) for (const child of children) visit(child, depth + 1);
  };
  const roots = pinnedFirst(
    threads.filter((thread) => !thread.parent || !known.has(thread.parent)).sort((a, b) => b.created_at - a.created_at),
  );
  for (const root of roots) visit(root, 0);
  return rows;
}

/**
 * `collapsed` without the ancestors of `id`, so opening a thread unfolds the families it is
 * in; the same set when none of them was folded. Unfolded for good rather than only while
 * selected: the user can fold the family again with the thread still open.
 */
export function unfoldedTo(
  collapsed: ReadonlySet<string>,
  threads: Readonly<Record<string, Thread>>,
  id: string,
): ReadonlySet<string> {
  let next: Set<string> | null = null;
  for (let parent = threads[id]?.parent, step = 0; parent && step < MAX_ANCESTORS; step++) {
    if (collapsed.has(parent)) {
      next ??= new Set(collapsed);
      next.delete(parent);
    }
    parent = threads[parent]?.parent;
  }
  return next ?? collapsed;
}

/** A family is set apart from the rows around it: before its root and after its last row. */
export function startsBranch(rows: readonly TreeRow[], index: number): boolean {
  const row = rows[index];
  const before = rows[index - 1];
  if (!row || !before || row.depth > 0) return false;
  return row.children > 0 || before.depth > 0 || before.children > 0;
}

export type DropZone = "into" | "beside";

export type Drop = { parent: string | null } | { refused: string };

/**
 * `target` null means the top of the group. The daemon's rules are checked here too,
 * so a drop it would refuse says why before it is let go.
 */
export function dropOf(
  group: readonly Thread[],
  dragged: string,
  target: string | null,
  zone: DropZone,
): Drop | null {
  const byId = new Map(group.map((thread) => [thread.id, thread]));
  const thread = byId.get(dragged);
  if (!thread || (target !== null && !byId.has(target))) return null;
  const onto = target === null ? undefined : byId.get(target);
  let parent: string | null = onto ? (zone === "into" ? onto.id : (onto.parent ?? null)) : null;
  // A parent outside the group is not shown, so beside such a thread is the top.
  if (parent !== null && !byId.has(parent)) parent = null;
  const current = thread.parent && byId.has(thread.parent) ? thread.parent : null;
  if (parent === current) return null;
  if (parent === null) return { parent };
  for (let id: string | null | undefined = parent, step = 0; id && step <= MAX_ANCESTORS; step++) {
    if (id === dragged) return { refused: "A thread cannot go under itself or a thread it started" };
    id = byId.get(id)?.parent;
  }
  const newParent = byId.get(parent);
  const { modes, agentDefault } = allowedModes(MODE_ORDER, newParent);
  const fits = thread.permission_mode ? modes.includes(thread.permission_mode) : agentDefault;
  if (!fits) {
    return { refused: `Runs looser than “${threadTitle(newParent)}” allows` };
  }
  return { parent };
}
