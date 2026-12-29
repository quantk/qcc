// The file list is read at once, each file's diff only when it is in view, so a large
// change costs what the screen shows, not what the agent did.

import type {
  ChangeScope,
  ChangedFile,
  EnvironmentChanges,
  MovedFile,
  Revision,
  ThreadDiffParams,
  ThreadDiffResult,
} from "../api/protocol.gen";
import { ALL, sameScope, scopeHolds } from "./changeScope";
import { type DiffFile, parseDiff } from "./diff";
import { type ExpandHow, type Expansion, expandFile, expandGap, revealLines, unchangedLines } from "./diffGaps";
import { onlyMoved } from "./renames";

/** Files with more changed lines than this start folded; their diff is read when opened. */
export const FOLD_ABOVE = 400;

/** Enough for a screen and what lies just past it. */
export const BATCH = 24;

const GENERATED = [
  /(^|\/)(package-lock\.json|npm-shrinkwrap\.json|yarn\.lock|pnpm-lock\.yaml|bun\.lockb?|deno\.lock)$/,
  /(^|\/)(Cargo\.lock|flake\.lock|go\.sum|poetry\.lock|uv\.lock|Pipfile\.lock|Gemfile\.lock)$/,
  /(^|\/)(composer\.lock|mix\.lock|Podfile\.lock|pubspec\.lock|packages\.lock\.json|gradle\.lockfile)$/,
  /\.min\.(js|css)$/,
  /\.(js|css)\.map$/,
];

export function isGenerated(path: string): boolean {
  return GENERATED.some((pattern) => pattern.test(path));
}

/** Git counts no lines in a binary file; a new file is not counted at all. */
export function isBinary(file: ChangedFile): boolean {
  return file.kind !== "untracked" && (file.additions === null || file.additions === undefined);
}

/** Null for untracked files: git does not count them. */
export function changedLines(file: ChangedFile): number | null {
  if (file.additions === null || file.additions === undefined) return null;
  return file.additions + (file.deletions ?? 0);
}

/** An untracked file has no counts and is measured once its diff is read. */
export function startsFolded(file: ChangedFile, diff?: DiffFile): boolean {
  if (isGenerated(file.path)) return true;
  const lines = changedLines(file) ?? diff?.lines.length ?? 0;
  return lines > FOLD_ABOVE;
}

/** `full`: the whole file was read, not just context around each change. */
export type FileDiff =
  /** `alone`: went missing from a shared answer, so it is read again on its own. */
  | { state: "unread"; alone?: boolean }
  /** `file` is what was shown before, kept until the new one comes. */
  | { state: "reading"; file?: DiffFile; truncated?: boolean; full?: boolean }
  /** `stale`: the agent may have changed it since; still shown, read again when in view. */
  | { state: "read"; file: DiffFile; truncated: boolean; stale: boolean; full?: boolean }
  | { state: "failed"; error: string };

/** A file's diff with the whole file as context, where the lines hidden between hunks are taken from. */
export type WholeFile = { state: "reading" } | { state: "read"; file: DiffFile } | { state: "failed"; error: string };

export type ChangesState = {
  scope: ChangeScope;
  changes: EnvironmentChanges | null;
  /** Commits since the base as last read in any scope: what can be picked. */
  revisions: readonly Revision[];
  error: string | null;
  loading: boolean;
  diffs: ReadonlyMap<string, FileDiff>;
  full: ReadonlySet<string>;
  wholes: ReadonlyMap<string, WholeFile>;
  /** The hidden lines the user asked to see, by file; dropped when the file's diff changes. */
  expansions: ReadonlyMap<string, Expansion>;
};

const NO_REVISIONS: readonly Revision[] = [];

export const EMPTY: ChangesState = {
  scope: ALL,
  changes: null,
  revisions: NO_REVISIONS,
  error: null,
  loading: false,
  diffs: new Map(),
  full: new Set(),
  wholes: new Map(),
  expansions: new Map(),
};

/** Kept diffs are marked stale, since a file can change and keep its counts. */
export function withChanges(state: ChangesState, changes: EnvironmentChanges): ChangesState {
  const paths = new Set(changes.files.map((file) => file.path));
  const were = new Map(state.changes?.files.map((file) => [file.path, file.old_path]));
  const only = new Map(changes.files.flatMap((file) => (onlyMoved(file) ? [[file.path, file.old_path!] as const] : [])));
  const diffs = new Map<string, FileDiff>();
  for (const { path, old_path } of changes.files) {
    const diff = state.diffs.get(path);
    const oldPath = only.get(path);
    if (oldPath !== undefined) {
      const file: DiffFile = { ...emptyFile(path, "modified"), oldPath };
      const kept = diff?.state === "read" && !diff.full && sameFile(diff.file, file);
      diffs.set(path, kept ? diff : { state: "read", file, truncated: false, stale: false });
      continue;
    }
    if (!diff) continue;
    // Asked for as a file that was elsewhere before: the answer is of another diff.
    if (diff.state === "reading" && (were.get(path) ?? null) !== (old_path ?? null)) diffs.set(path, { state: "unread" });
    else if (diff.state === "read") diffs.set(path, diff.stale ? diff : { ...diff, stale: true });
    else if (diff.state === "failed") diffs.set(path, { state: "unread" });
    else diffs.set(path, diff);
  }
  const revisions = sameRevisions(state.revisions, changes.revisions ?? NO_REVISIONS)
    ? state.revisions
    : (changes.revisions ?? NO_REVISIONS);
  const full = [...state.full].every((path) => paths.has(path))
    ? state.full
    : new Set([...state.full].filter((path) => paths.has(path)));
  return {
    ...state,
    changes,
    revisions,
    error: null,
    loading: false,
    diffs,
    full,
    wholes: onlyPaths(state.wholes, paths),
    expansions: onlyPaths(state.expansions, paths),
  };
}

function onlyPaths<T>(map: ReadonlyMap<string, T>, paths: ReadonlySet<string>): ReadonlyMap<string, T> {
  return [...map.keys()].every((path) => paths.has(path)) ? map : new Map([...map].filter(([path]) => paths.has(path)));
}

function sameRevisions(a: readonly Revision[], b: readonly Revision[]): boolean {
  return a.length === b.length && a.every((revision, index) => revision.id === b[index]!.id && revision.title === b[index]!.title);
}

export function withScope(state: ChangesState, scope: ChangeScope): ChangesState {
  if (sameScope(state.scope, scope)) return state;
  // Which files the user wants whole survives a scope change.
  return { ...EMPTY, scope, revisions: state.revisions, loading: true, full: state.full };
}

/** What is shown stays until the other mode is read, when the file is next wanted. */
export function withFull(state: ChangesState, path: string, on: boolean): ChangesState {
  if (state.full.has(path) === on) return state;
  const full = new Set(state.full);
  if (on) full.add(path);
  else full.delete(path);
  return { ...state, full };
}

function needsReading(diff: FileDiff | undefined, full: boolean): boolean {
  if (!diff) return true;
  if (diff.state === "unread") return true;
  return diff.state === "read" && (diff.stale || Boolean(diff.full) !== full);
}

/**
 * A file shown whole or missing from a shared answer is asked for on its own: a whole
 * file can be long and must not crowd out the others' diffs.
 */
export function nextBatch(state: ChangesState, wanted: readonly string[]): string[] {
  const byPath = new Map(state.changes?.files.map((file) => [file.path, file]));
  const batch: string[] = [];
  for (const path of wanted) {
    const file = byPath.get(path);
    if (!file || isBinary(file) || onlyMoved(file)) continue;
    const diff = state.diffs.get(path);
    const full = state.full.has(path);
    if (!needsReading(diff, full)) continue;
    if (full || (diff?.state === "unread" && diff.alone)) {
      if (batch.length === 0) return [path];
      continue;
    }
    batch.push(path);
    if (batch.length >= BATCH) break;
  }
  return batch;
}

export function isFullBatch(state: ChangesState, paths: readonly string[]): boolean {
  return paths.length === 1 && state.full.has(paths[0]!);
}

export function reading(state: ChangesState, paths: readonly string[]): ChangesState {
  const diffs = new Map(state.diffs);
  for (const path of paths) {
    const diff = diffs.get(path);
    diffs.set(
      path,
      diff?.state === "read"
        ? { state: "reading", file: diff.file, truncated: diff.truncated, full: diff.full }
        : { state: "reading" },
    );
  }
  return { ...state, diffs };
}

export function sameFile(a: DiffFile, b: DiffFile): boolean {
  if (a === b) return true;
  if (a.path !== b.path || a.oldPath !== b.oldPath || a.status !== b.status || a.binary !== b.binary || a.lines.length !== b.lines.length) {
    return false;
  }
  for (let index = 0; index < a.lines.length; index++) {
    const x = a.lines[index]!;
    const y = b.lines[index]!;
    if (x.kind !== y.kind || x.text !== y.text || x.oldNo !== y.oldNo || x.newNo !== y.newNo) return false;
  }
  return true;
}

function emptyFile(path: string, status: DiffFile["status"]): DiffFile {
  return { path, status, binary: false, additions: 0, deletions: 0, lines: [] };
}

/** The diff of a file by the paths the list has: the answer may write them another way. */
function named(state: ChangesState, path: string, file: DiffFile): DiffFile {
  const [moved] = movedAmong(state, [path]);
  const oldPath = moved?.old_path;
  return file.path === path && file.oldPath === oldPath ? file : { ...file, path, oldPath };
}

const statusOf: Record<ChangedFile["kind"], DiffFile["status"]> = {
  added: "added",
  untracked: "added",
  deleted: "deleted",
  modified: "modified",
};

/**
 * An unchanged file keeps the object shown before, so a view does not redraw or
 * re-highlight it. A file the answer has nothing for has no textual change (a mode,
 * say); one missing from a truncated answer, or that git named differently (quoted,
 * escaped), is read again on its own.
 */
export function withDiff(
  state: ChangesState,
  paths: readonly string[],
  result: ThreadDiffResult,
  full = false,
): ChangesState {
  const parsed = parseDiff(result.diff);
  const found = new Map(parsed.map((file) => [file.path, file]));
  const last = parsed.at(-1);
  const kinds = new Map(state.changes?.files.map((file) => [file.path, file.kind]));
  const diffs = new Map(state.diffs);
  const wholes = new Map(state.wholes);
  const expansions = new Map(state.expansions);
  const single = paths.length === 1;
  for (const path of paths) {
    const before = diffs.get(path);
    // The list changed while this was read.
    if (before?.state !== "reading") continue;
    let file = found.get(path) ?? (single ? parsed[0] : undefined);
    if (!file) {
      if (paths.length > 1 && (result.truncated || parsed.length > 0)) {
        diffs.set(path, { state: "unread", alone: true });
        continue;
      }
      file = emptyFile(path, statusOf[kinds.get(path) ?? "modified"]);
    }
    file = named(state, path, file);
    const shown = before.file;
    const truncated = Boolean(result.truncated) && file === last;
    const same = shown !== undefined && sameFile(shown, file);
    // A file read whole is where the hidden lines of its diff come from, so what the user
    // expanded is still there when they go back to the changes alone.
    const otherMode = Boolean(before.full) !== full;
    if (full) wholes.set(path, { state: "read", file });
    else if (!same && !otherMode) {
      // Another diff has other gaps, and the whole file read for the old one may be out of date.
      wholes.delete(path);
      expansions.delete(path);
    }
    diffs.set(path, {
      state: "read",
      file: same ? shown : file,
      truncated,
      stale: false,
      ...(full ? { full } : {}),
    });
  }
  const kept = <T,>(before: ReadonlyMap<string, T>, after: Map<string, T>) =>
    after.size === before.size && [...after].every(([path, value]) => before.get(path) === value) ? before : after;
  return { ...state, diffs, wholes: kept(state.wholes, wholes), expansions: kept(state.expansions, expansions) };
}

export function withExpanded(state: ChangesState, path: string, gap: number, how: ExpandHow): ChangesState {
  const expansions = new Map(state.expansions).set(path, expandGap(state.expansions.get(path), gap, how));
  return { ...state, expansions };
}

/** Shows unchanged lines hidden between the hunks, by their numbers in the new version. */
export function withRevealed(state: ChangesState, path: string, lines: { from: number; to: number }): ChangesState {
  const diff = state.diffs.get(path);
  const whole = state.wholes.get(path);
  if (whole?.state !== "read" || (diff?.state !== "read" && diff?.state !== "reading") || !diff.file || diff.full) return state;
  const before = state.expansions.get(path);
  const after = revealLines(diff.file, unchangedLines(whole.file), before, lines);
  return after === before || !after ? state : { ...state, expansions: new Map(state.expansions).set(path, after) };
}

/** Asked for when a gap is expanded and not read yet, or read and failed. */
export function needsWhole(state: ChangesState, path: string): boolean {
  const whole = state.wholes.get(path);
  return state.expansions.has(path) && (!whole || whole.state === "failed");
}

export function withWhole(state: ChangesState, path: string, whole: WholeFile): ChangesState {
  return { ...state, wholes: new Map(state.wholes).set(path, whole) };
}

const shownCache = new WeakMap<
  ReadonlyMap<string, FileDiff>,
  { wholes: ChangesState["wholes"]; expansions: ChangesState["expansions"]; shown: ReadonlyMap<string, FileDiff> }
>();

/**
 * The diffs as views show them: with the gaps between hunks marked and the hidden lines the
 * user asked for. The same map, and the same files in it, while nothing they depend on changed.
 */
export function shownDiffs(state: ChangesState): ReadonlyMap<string, FileDiff> {
  const cached = shownCache.get(state.diffs);
  if (cached && cached.wholes === state.wholes && cached.expansions === state.expansions) return cached.shown;
  const shown = new Map<string, FileDiff>();
  for (const [path, diff] of state.diffs) {
    if ((diff.state !== "read" && diff.state !== "reading") || !diff.file || diff.full) {
      shown.set(path, diff);
      continue;
    }
    const whole = state.wholes.get(path);
    const unchanged = whole?.state === "read" ? unchangedLines(whole.file) : undefined;
    const file = expandFile(diff.file, unchanged, state.expansions.get(path));
    shown.set(path, file === diff.file ? diff : { ...diff, file });
  }
  shownCache.set(state.diffs, { wholes: state.wholes, expansions: state.expansions, shown });
  return shown;
}

export function withDiffError(state: ChangesState, paths: readonly string[], error: string): ChangesState {
  const diffs = new Map(state.diffs);
  for (const path of paths) {
    if (diffs.get(path)?.state === "reading") diffs.set(path, { state: "failed", error });
  }
  return { ...state, diffs };
}

/** Where the files to diff were before, of those that moved. */
export function movedAmong(state: ChangesState, paths: readonly string[]): MovedFile[] {
  const wanted = new Set(paths);
  return (state.changes?.files ?? []).flatMap(({ path, old_path }) => (old_path && wanted.has(path) ? [{ path, old_path }] : []));
}

export function totals(changes: EnvironmentChanges | null): { additions: number; deletions: number } {
  let additions = 0;
  let deletions = 0;
  for (const file of changes?.files ?? []) {
    additions += file.additions ?? 0;
    deletions += file.deletions ?? 0;
  }
  return { additions, deletions };
}

export type ChangesApi = {
  changes(threadId: string, scope: ChangeScope): Promise<EnvironmentChanges>;
  diff(params: ThreadDiffParams): Promise<ThreadDiffResult>;
};

/** Shared by every view of a thread, so the tab and the side panel read once between them. */
export class ThreadChangesReader {
  private state: ChangesState = EMPTY;
  private listeners = new Set<() => void>();
  private listing: Promise<void> | null = null;
  private again = false;
  private lastKey: string | null = null;
  private askedAt = -Infinity;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private inFlight = 0;
  /** Bumped per scope; an answer read for an earlier one is dropped. */
  private generation = 0;

  constructor(
    readonly threadId: string,
    private readonly api: ChangesApi,
    private readonly errorText: (error: unknown) => string = String,
  ) {}

  getState = (): ChangesState => this.state;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private set(state: ChangesState) {
    if (state === this.state) return;
    this.state = state;
    for (const listener of this.listeners) listener();
  }

  /** A read already waiting is put off to the new delay. */
  reload(delay = 0) {
    this.askedAt = Date.now();
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      this.list();
    }, delay);
  }

  /**
   * Views that saw the same event pass the same key and only the first one reloads;
   * the very first key only sets the starting point.
   */
  follow(key: string, delay: number) {
    const known = this.lastKey;
    this.lastKey = key;
    if (known !== null && known !== key) this.reload(delay);
  }

  refresh(ms: number) {
    if (Date.now() - this.askedAt >= ms) this.reload(0);
  }

  setFull(path: string, on: boolean) {
    this.set(withFull(this.state, path, on));
  }

  /** Shows hidden lines of a gap, reading the whole file first if need be. */
  expand(path: string, gap: number, how: ExpandHow) {
    this.set(withExpanded(this.state, path, gap, how));
    if (needsWhole(this.state, path)) this.readWhole(path);
  }

  /** Reads the whole file, once, for the lines its diff leaves out. */
  wantWhole(path: string) {
    if (!this.state.wholes.has(path)) this.readWhole(path);
  }

  reveal(path: string, lines: { from: number; to: number }) {
    this.set(withRevealed(this.state, path, lines));
  }

  private readWhole(path: string) {
    this.set(withWhole(this.state, path, { state: "reading" }));
    const generation = this.generation;
    const current = () => generation === this.generation && this.state.wholes.get(path)?.state === "reading";
    const params = { ...this.diffParams([path]), full: true };
    this.api.diff(params).then(
      (result) => {
        if (!current()) return;
        const parsed = parseDiff(result.diff);
        const file = parsed.find((found) => found.path === path) ?? parsed[0];
        const whole: WholeFile = file ? { state: "read", file: named(this.state, path, file) } : { state: "failed", error: "the file is not in the diff" };
        this.set(withWhole(this.state, path, whole));
      },
      (error: unknown) => {
        if (current()) this.set(withWhole(this.state, path, { state: "failed", error: this.errorText(error) }));
      },
    );
  }

  private diffParams(paths: string[]): ThreadDiffParams {
    const { scope } = this.state;
    const moved = movedAmong(this.state, paths);
    return {
      thread_id: this.threadId,
      paths,
      ...(moved.length > 0 ? { moved } : {}),
      ...(scope.kind === "all" ? {} : { scope }),
    };
  }

  setScope(scope: ChangeScope) {
    const next = withScope(this.state, scope);
    if (next === this.state) return;
    this.generation++;
    this.set(next);
    this.reload(0);
  }

  private list() {
    if (this.listing) {
      this.again = true;
      return;
    }
    const generation = this.generation;
    const current = () => generation === this.generation;
    this.set({ ...this.state, loading: true });
    this.listing = this.api
      .changes(this.threadId, this.state.scope)
      .then(
        (changes) => {
          if (!current()) return;
          // The commits it named are gone (amended, rebased): show all the work.
          const revisions = changes.revisions ?? NO_REVISIONS;
          if (!scopeHolds(this.state.scope, revisions)) {
            this.set({ ...this.state, revisions });
            this.setScope(ALL);
            return;
          }
          this.set(withChanges(this.state, changes));
        },
        (error: unknown) => {
          if (current()) this.set({ ...this.state, loading: false, error: this.errorText(error) });
        },
      )
      .finally(() => {
        this.listing = null;
        if (this.again) {
          this.again = false;
          this.list();
        }
      });
  }

  /**
   * One batch at a time, so scrolling past a hundred files does not queue a hundred
   * reads; the view asks again when it lands.
   */
  want(paths: readonly string[]) {
    if (this.inFlight > 0 || !this.state.changes) return;
    const batch = nextBatch(this.state, paths);
    if (batch.length === 0) return;
    this.inFlight++;
    const full = isFullBatch(this.state, batch);
    this.set(reading(this.state, batch));
    const generation = this.generation;
    const current = () => generation === this.generation;
    const params = this.diffParams(batch);
    if (full) params.full = true;
    this.api
      .diff(params)
      .then(
        (result) => current() && this.set(withDiff(this.state, batch, result, full)),
        (error: unknown) => current() && this.set(withDiffError(this.state, batch, this.errorText(error))),
      )
      .finally(() => {
        this.inFlight--;
        // The view's wish is kept by its effect; tell it the reader is free.
        for (const listener of this.listeners) listener();
      });
  }

  get busy(): boolean {
    return this.inFlight > 0;
  }

  dispose() {
    if (this.timer !== null) clearTimeout(this.timer);
    this.listeners.clear();
  }
}

/** Idle readers of the last few threads are kept, so going back to one shows it at once. */
export class ChangesReaders {
  private readers = new Map<string, { reader: ThreadChangesReader; holders: number }>();

  constructor(
    private readonly make: (threadId: string) => ThreadChangesReader,
    private readonly keep = 4,
  ) {}

  /** Does not hold the reader. */
  get(threadId: string): ThreadChangesReader {
    return this.entry(threadId).reader;
  }

  private entry(threadId: string) {
    let entry = this.readers.get(threadId);
    if (entry) this.readers.delete(threadId);
    else entry = { reader: this.make(threadId), holders: 0 };
    // Most recent last.
    this.readers.set(threadId, entry);
    this.evict();
    return entry;
  }

  hold(threadId: string): [ThreadChangesReader, () => void] {
    const entry = this.entry(threadId);
    entry.holders++;
    let held = true;
    const release = () => {
      if (!held) return;
      held = false;
      entry.holders--;
      this.evict();
    };
    return [entry.reader, release];
  }

  private evict() {
    // The most recent stays, held or not: it was just asked for.
    const idle = [...this.readers].slice(0, -1).filter(([, entry]) => entry.holders === 0);
    for (const [threadId, entry] of idle.slice(0, Math.max(0, idle.length - this.keep))) {
      this.readers.delete(threadId);
      entry.reader.dispose();
    }
  }
}

const readCache = new WeakMap<ReadonlyMap<string, FileDiff>, DiffFile[]>();

/** The same array while the diffs are the same. */
export function readFiles(state: ChangesState): DiffFile[] {
  const diffs = shownDiffs(state);
  let files = readCache.get(diffs);
  if (!files) {
    files = [];
    for (const diff of diffs.values()) {
      if ((diff.state === "read" || diff.state === "reading") && diff.file) files.push(diff.file);
    }
    readCache.set(diffs, files);
  }
  return files;
}
