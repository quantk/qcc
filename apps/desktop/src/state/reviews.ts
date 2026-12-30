// The changes that wait for the user's review: what the plugins list, sorted into groups by
// whose move it is, and the tree of files of the one opened. Which code host a review is on
// is told only by what its plugin says of itself.

import type {
  ChangeKind,
  PluginInfo,
  ReviewApprovals,
  ReviewDetail,
  ReviewGetResult,
  ReviewListResult,
  ReviewListScope,
  ReviewProblemKind,
  ReviewRef,
  ReviewSourceInfo,
  ReviewStanding,
  ReviewSummary,
  SecretInfo,
  Settings,
  Thread,
} from "../api/protocol.gen";
import { errorMessage, plural, relativeTime } from "../util/format";

export type ReviewEntry = { plugin: string; source: ReviewSourceInfo; review: ReviewSummary };

export type ReviewTab = "forMe" | "mine" | "all";

/** Why some reviews may be missing; `server` is absent when the plugin itself failed. */
export type ReviewTrouble = {
  plugin: string;
  server?: string;
  kind: ReviewProblemKind;
  message: string;
};

export function reviewKey({ plugin, id }: ReviewRef): string {
  return `${plugin} ${id}`;
}

/**
 * Changes whenever what is shown of the review may have: a server does not always count an
 * approval as an update.
 */
export function stampOf({ updated_at, approvals }: ReviewSummary): string {
  const { given, required, enough, by_me } = approvals ?? {};
  return [updated_at, given, required, enough, by_me].join(" ");
}

export const entryKey = (entry: ReviewEntry): string => reviewKey({ plugin: entry.plugin, id: entry.review.id });

export function entriesOf(result: ReviewListResult | null): ReviewEntry[] {
  return (result?.sources ?? []).flatMap(({ plugin, info, reviews }) =>
    reviews.map((review) => ({ plugin, source: info, review })),
  );
}

export function troublesOf(result: ReviewListResult | null): ReviewTrouble[] {
  return (result?.sources ?? []).flatMap(({ plugin, info, error, servers }): ReviewTrouble[] => [
    ...(error ? [{ plugin, kind: "trouble" as const, message: `${info.name}: ${error}` }] : []),
    ...servers.flatMap(({ name, problem }) => (problem ? [{ plugin, server: name, ...problem }] : [])),
  ]);
}

export function notesOf(result: ReviewListResult | null): string[] {
  return (result?.sources ?? []).flatMap(({ servers }) =>
    servers.flatMap(({ name, note }) => (note ? [`${name}: ${note}`] : [])),
  );
}

/** Whether every server asked needs something of the user before it lists anything. */
export function needsSetup(result: ReviewListResult | null): boolean {
  const servers = (result?.sources ?? []).flatMap((source) => source.servers);
  return servers.length > 0 && servers.every((server) => server.problem?.kind === "setup");
}

export type ReviewGroup = { id: string; title: string; quiet?: boolean; entries: ReviewEntry[] };

const FOR_ME: readonly { standing: ReviewStanding; title: string; quiet?: boolean }[] = [
  { standing: "waitingForMe", title: "Waiting for your review" },
  { standing: "changedSinceReview", title: "Changed since you reviewed" },
  { standing: "waitingForAuthor", title: "You reviewed, waiting for the author", quiet: true },
];

/** When it came to stand as it does, as far as anyone knows. */
const since = ({ review }: ReviewEntry): number =>
  review.standing === "waitingForMe" ? (review.asked_at ?? review.updated_at) : review.updated_at;

const latestFirst = (a: ReviewEntry, b: ReviewEntry) => since(b) - since(a) || entryKey(a).localeCompare(entryKey(b));

/** Every group with something in it, in the order it is worth looking at. */
export function groupsOf(tab: ReviewTab, entries: readonly ReviewEntry[]): ReviewGroup[] {
  if (tab === "forMe") {
    return FOR_ME.map(({ standing, title, quiet }) => ({
      id: standing,
      title,
      quiet,
      entries: entries.filter(({ review }) => review.standing === standing).sort(latestFirst),
    })).filter((group) => group.entries.length > 0);
  }
  if (tab === "mine") {
    const mine = entries.filter(({ review }) => review.standing === "mine").sort(latestFirst);
    return mine.length > 0 ? [{ id: "mine", title: "Opened by you", entries: mine }] : [];
  }
  const repositories = new Map<string, ReviewEntry[]>();
  for (const entry of [...entries].sort(latestFirst)) {
    const key = `${entry.review.server} ${entry.review.repository}`;
    repositories.set(key, [...(repositories.get(key) ?? []), entry]);
  }
  return [...repositories]
    .map(([id, of]) => ({ id, title: of[0]!.review.repository, entries: of }))
    .sort((a, b) => a.title.localeCompare(b.title));
}

/** What the sidebar counts: the reviews that are the user's move. */
export function myMove(entries: readonly ReviewEntry[]): { waiting: number; changed: number } {
  const count = (standing: ReviewStanding) => entries.filter(({ review }) => review.standing === standing).length;
  return { waiting: count("waitingForMe"), changed: count("changedSinceReview") };
}

export function badgeLabel({ waiting, changed }: { waiting: number; changed: number }): string {
  const parts = [waiting > 0 && `${waiting} waiting for your review`, changed > 0 && `${changed} changed since you reviewed`];
  return parts.filter(Boolean).join(", ");
}

export const isLink = (text: string): boolean => /^https?:\/\/\S+$/i.test(text.trim());

/** Every word is found somewhere in what a row shows. */
export function matches({ review }: ReviewEntry, query: string): boolean {
  const text = [review.label, review.title, review.repository, review.author].join("\n").toLowerCase();
  return query.toLowerCase().split(/\s+/).every((word) => text.includes(word));
}

const ago = (ts: number, now: number): string => {
  const time = relativeTime(ts, now);
  return time === "now" ? "just now" : /^\d+[mhd]$/.test(time) ? `${time} ago` : time;
};

/** The second line of a row, after the repository and the author: why it is where it is. */
export function factsOf({ review }: ReviewEntry, now: number): string[] {
  const { standing, answers, new_commits: commits, verdict } = review;
  switch (standing) {
    case "waitingForMe":
      return [review.asked_at ? `asked ${ago(review.asked_at, now)}` : `updated ${ago(review.updated_at, now)}`];
    case "changedSinceReview": {
      const facts = [
        answers && answers.answered > 0 && `${answers.answered} of ${plural(answers.total, "thread")} answered`,
        commits && plural(commits, "new commit"),
      ].filter((fact): fact is string => Boolean(fact));
      return facts.length > 0 ? facts : [`updated ${ago(review.updated_at, now)}`];
    }
    case "waitingForAuthor":
      return [
        verdict === "approved" ? "you approved" : verdict === "changesRequested" ? "you asked for changes" : "you commented",
      ];
    case "mine":
    case "other":
      return [`updated ${ago(review.updated_at, now)}`];
  }
}

export function approvalsLine({ given, required, enough, by_me: mine }: ReviewApprovals): string {
  return [
    required != null ? `${given} of ${plural(required, "approval")}` : plural(given, "approval"),
    mine && "you approved",
    required != null && given >= required && !enough && "a rule waits for somebody else's",
  ]
    .filter(Boolean)
    .join(" · ");
}

/** The review thread opened for it, the newest if there are more. */
export function threadOf(threads: Readonly<Record<string, Thread>>, { plugin, id }: ReviewRef): Thread | undefined {
  return Object.values(threads)
    .filter((thread) => !thread.archived && thread.review?.plugin === plugin && thread.review.id === id)
    .sort((a, b) => b.created_at - a.created_at)[0];
}

/** Why it cannot be started, in a sentence; null when it can. */
export function startBlocker({ review, repository }: ReviewGetResult, agent: boolean): string | null {
  if (review.state !== "open") return `It is ${review.state} already: there is nothing to review.`;
  if (repository.kind === "missing") return repository.reason;
  if (!agent) return "qcc found no agent on this computer, and a review is a thread of one.";
  return null;
}

/** What starting it makes and where: `path` ends the sentence. Null when it cannot be made. */
export function startPlace({ review, repository }: ReviewGetResult): { text: string; path: string } | null {
  switch (repository.kind) {
    case "project":
      return { text: "Opens in a worktree of its own, made from your project's", path: repository.dir };
    case "cloned":
      return { text: `Uses qcc's clone of ${review.summary.repository}, in`, path: repository.dir };
    case "toClone":
      return { text: `First clones ${review.summary.repository}, once for all its reviews, into`, path: repository.dir };
    case "missing":
      return null;
  }
}

/** Whether where its repository is may have changed since it was read: by a clone made or deleted, or the settings. */
export function placeMayChange({ repository }: ReviewGetResult, useProjects: boolean): boolean {
  return repository.kind !== "project" || !useProjects;
}

/** The size of the whole change: from the files when the list does not know it. */
export function sizeOf({ summary, files, files_cut: cut }: ReviewDetail): { additions: number; deletions: number } | null {
  if (summary.additions != null && summary.deletions != null) {
    return { additions: summary.additions, deletions: summary.deletions };
  }
  if (cut || files.some((file) => file.additions == null)) return null;
  return {
    additions: files.reduce((sum, file) => sum + (file.additions ?? 0), 0),
    deletions: files.reduce((sum, file) => sum + (file.deletions ?? 0), 0),
  };
}

type TreeFile = { path: string; kind: ChangeKind; additions?: number | null; deletions?: number | null };

export type ReviewFolder<F extends TreeFile> = {
  type: "folder";
  path: string;
  /** Folders with nothing else in them are one row: `src/webhooks`. */
  name: string;
  children: ReviewNode<F>[];
  /** Every file under it, for its counts. */
  files: F[];
};
export type ReviewNode<F extends TreeFile> = ReviewFolder<F> | { type: "file"; path: string; name: string; file: F };

/** In the order of `files`, which is the order of the diff: git keeps a folder's files together. */
export function reviewTree<F extends TreeFile>(files: readonly F[]): ReviewNode<F>[] {
  return level(files, "");
}

function level<F extends TreeFile>(files: readonly F[], prefix: string): ReviewNode<F>[] {
  const nodes: ReviewNode<F>[] = [];
  const folders = new Map<string, F[]>();
  for (const file of files) {
    const rest = file.path.slice(prefix.length);
    const cut = rest.indexOf("/");
    if (cut < 0) {
      nodes.push({ type: "file", path: file.path, name: rest, file });
      continue;
    }
    const name = rest.slice(0, cut);
    const known = folders.get(name);
    if (known) known.push(file);
    else {
      const inside = [file];
      folders.set(name, inside);
      nodes.push({ type: "folder", path: `${prefix}${name}`, name, children: [], files: inside });
    }
  }
  return nodes.map((node) => {
    if (node.type === "file") return node;
    const children = level(node.files, `${node.path}/`);
    const only = children.length === 1 ? children[0]! : null;
    return only?.type === "folder" ? { ...only, name: `${node.name}/${only.name}` } : { ...node, children };
  });
}

export function linesOf(files: readonly TreeFile[]): { additions: number; deletions: number } {
  return {
    additions: files.reduce((sum, file) => sum + (file.additions ?? 0), 0),
    deletions: files.reduce((sum, file) => sum + (file.deletions ?? 0), 0),
  };
}

/** Of the files there are now: marks may outlive a file that is gone from the change. */
export function viewedCount(files: readonly { path: string }[], viewed: ReadonlySet<string>): number {
  return files.filter((file) => viewed.has(file.path)).length;
}

export const reviewPlugins = (plugins: readonly PluginInfo[]): PluginInfo[] =>
  plugins.filter((plugin) => plugin.enabled && plugin.review_source);

/** Whether the plugin may read the secret `name`, by its permissions: the daemon checks the same. */
function readsSecret({ permissions }: PluginInfo, name: string): boolean {
  return (permissions.secrets ?? []).some((allowed) =>
    allowed.endsWith("*") ? allowed.length > 1 && name.startsWith(allowed.slice(0, -1)) : allowed === name,
  );
}

/**
 * What the lists depend on besides the servers, in a form that changes when it does: the
 * settings of the plugins that list reviews, and the secrets those may read. A value stored
 * anew under the same name has another `updated_at`.
 */
export function listInputs(plugins: readonly PluginInfo[], settings: Settings | undefined, secrets: readonly SecretInfo[]): string {
  return JSON.stringify(
    reviewPlugins(plugins).map((plugin) => [
      plugin.id,
      settings?.plugins?.[plugin.id] ?? {},
      secrets
        .filter(({ name }) => readsSecret(plugin, name))
        .map(({ name, scope, updated_at }) => [name, scope, updated_at]),
    ]),
  );
}

export type ReviewListState = {
  result: ReviewListResult | null;
  /** The question itself failed; what was known before is still in `result`. */
  error: string | null;
  loading: boolean;
  /** When `result` came. */
  at: number | null;
};

export type ReviewDetailState = {
  result: ReviewGetResult | null;
  error: string | null;
  loading: boolean;
  /** The [stampOf] the review it was asked for at, to ask again once the review moved on. */
  seen: string | null;
};

export type ReviewsState = {
  lists: Readonly<Record<ReviewListScope, ReviewListState>>;
  details: ReadonlyMap<string, ReviewDetailState>;
};

const NOT_READ: ReviewListState = { result: null, error: null, loading: false, at: null };
export const NO_DETAIL: ReviewDetailState = { result: null, error: null, loading: false, seen: null };

type Calls = {
  list: (scope: ReviewListScope, fresh: boolean) => Promise<ReviewListResult>;
  get: (ref: ReviewRef) => Promise<ReviewGetResult>;
  now?: () => number;
};

/** One for the window: the sidebar's count and the screen show the same answer. */
export class ReviewsReader {
  private state: ReviewsState = { lists: { involvingMe: NOT_READ, inProjects: NOT_READ }, details: new Map() };
  private listeners = new Set<() => void>();

  constructor(private readonly calls: Calls) {}

  getState = (): ReviewsState => this.state;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private set(patch: Partial<ReviewsState>) {
    this.state = { ...this.state, ...patch };
    for (const listener of this.listeners) listener();
  }

  private setList(scope: ReviewListScope, patch: Partial<ReviewListState>) {
    this.set({ lists: { ...this.state.lists, [scope]: { ...this.state.lists[scope], ...patch } } });
  }

  /** An answer older than `maxAge` is asked for again; `fresh` has the servers asked now. */
  async refresh(scope: ReviewListScope, { maxAge = 0, fresh = false } = {}): Promise<void> {
    const now = this.calls.now ?? Date.now;
    const { loading, at } = this.state.lists[scope];
    if (loading || (at !== null && now() - at < maxAge)) return;
    this.setList(scope, { loading: true });
    try {
      const result = await this.calls.list(scope, fresh);
      this.setList(scope, { result, error: null, loading: false, at: now() });
    } catch (error) {
      this.setList(scope, { error: errorMessage(error), loading: false });
    }
  }

  /** `seen`: the [stampOf] the review in the list; null asks only for one not read yet. */
  async open(ref: ReviewRef, seen: string | null, again = false): Promise<void> {
    const key = reviewKey(ref);
    const known = this.state.details.get(key) ?? NO_DETAIL;
    const current = known.result !== null && (seen === null || known.seen === seen);
    if (known.loading || (!again && (current || (known.error !== null && known.seen === seen)))) return;
    const put = (detail: ReviewDetailState) => this.set({ details: new Map(this.state.details).set(key, detail) });
    put({ ...known, loading: true });
    try {
      const result = await this.calls.get(ref);
      put({ result, error: null, loading: false, seen: seen ?? stampOf(result.review.summary) });
    } catch (error) {
      put({ ...known, error: errorMessage(error), loading: false, seen });
    }
  }
}
