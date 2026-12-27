// The daemon archives the whole tree under a thread (`thread.archive` with
// `descendants`); this is what the app tells the user before and after.

import type { ArchiveProgress, ArchiveRefusal, ArchiveStep, Thread, ThreadArchiveResult, ThreadId } from "../api/protocol.gen";
import { threadTitle } from "./selectors";

/** A guard against a cycle of parents, not a limit anyone reaches. */
const MAX_DEPTH = 32;

export type TreeMember = { thread: Thread; depth: number };

/**
 * Mirrors the daemon: an archived thread in between is looked through, and a
 * plugin's hidden threads count too, since they go all the same.
 */
export function liveDescendants(threads: readonly Thread[], id: ThreadId): TreeMember[] {
  const byParent = new Map<string, Thread[]>();
  for (const thread of threads) {
    if (!thread.parent) continue;
    const siblings = byParent.get(thread.parent) ?? [];
    siblings.push(thread);
    byParent.set(thread.parent, siblings);
  }
  for (const siblings of byParent.values()) siblings.sort((a, b) => a.created_at - b.created_at);
  const out: TreeMember[] = [];
  const visit = (parent: string, depth: number) => {
    if (depth > MAX_DEPTH) return;
    for (const thread of byParent.get(parent) ?? []) {
      if (!thread.archived) out.push({ thread, depth });
      visit(thread.id, depth + 1);
    }
  };
  visit(id, 1);
  return out;
}

export function isWorking(thread: Thread): boolean {
  return thread.status === "active";
}

export function hasWorkdir(thread: Thread): boolean {
  return thread.environment?.state === "ready";
}

export type TreeWarning = {
  title: string;
  working: number;
  /** The archived thread included. */
  uncommitted: number;
  /** Still asking the environments: the confirmation waits for the answer. */
  checking: boolean;
  confirm: string;
  /** Archive with `force`: the user was told what uncommitted work is discarded. */
  force: boolean;
};

/** `uncommitted` is null while it is still being checked. */
export function treeWarning(
  root: Thread,
  members: readonly TreeMember[],
  uncommitted: ReadonlySet<ThreadId> | null,
): TreeWarning {
  const count = members.length;
  const working = members.filter((member) => isWorking(member.thread)).length;
  const dirty = uncommitted === null ? 0 : [root, ...members.map((m) => m.thread)].filter((t) => uncommitted.has(t.id)).length;
  const others = count > 0 ? ` and ${count} ${count === 1 ? "thread" : "threads"} under it` : "";
  const what = count > 0 ? `Archive ${count + 1}` : "Archive";
  return {
    title: `Archive "${threadTitle(root)}"${others}?`,
    working,
    uncommitted: dirty,
    checking: uncommitted === null,
    confirm: dirty > 0 ? `${what} and discard changes` : count > 0 ? `${what} threads` : "Archive and end it",
    force: dirty > 0,
  };
}

export type Stayed = { id: ThreadId; title: string; reason: string };

export function stayedAfter(
  result: Pick<ThreadArchiveResult, "refused" | "kept">,
  threads: Readonly<Record<ThreadId, Thread>>,
): Stayed[] | null {
  const refused: readonly ArchiveRefusal[] = result.refused ?? [];
  const kept = result.kept ?? [];
  if (refused.length === 0 && kept.length === 0) return null;
  const title = (id: ThreadId) => (threads[id] ? threadTitle(threads[id]) : id);
  return [
    ...refused.map((refusal) => ({ id: refusal.thread_id, title: title(refusal.thread_id), reason: refusal.message })),
    ...kept.map((id) => ({ id, title: title(id), reason: "a thread under it stayed" })),
  ];
}

/** Most archives are over sooner, so progress is not flashed for them. */
export const PROGRESS_DELAY_MS = 300;

export function isFinal(step: ArchiveStep): boolean {
  return step.kind === "archived" || step.kind === "refused" || step.kind === "kept";
}

export function stepLabel(step: ArchiveStep): string {
  switch (step.kind) {
    case "waiting":
      return "Waiting";
    case "stopping_session":
      return step.working ? "Stopping the agent" : "Closing the session";
    case "removing_environment":
      return `Removing its ${step.environment}`;
    case "archived":
      return "Archived";
    case "refused":
      return step.message;
    case "kept":
      return "Kept: a thread under it stays";
  }
}

export type ArchiveSummary = {
  total: number;
  done: number;
  /** 0 to 100. A thread under way counts half, so the bar moves while it is. */
  percent: number;
  current: ArchiveProgress | null;
  headline: string;
};

export function archiveSummary(threads: readonly ArchiveProgress[]): ArchiveSummary {
  const total = threads.length;
  const done = threads.filter((thread) => isFinal(thread.step)).length;
  const current = threads.find((thread) => !isFinal(thread.step) && thread.step.kind !== "waiting") ?? null;
  const percent = total === 0 ? 0 : Math.round(((done + (current ? 0.5 : 0)) / total) * 100);
  const only = total === 1 ? threads[0] : undefined;
  const headline = only
    ? `Archiving "${only.title ?? only.thread_id}"`
    : `Archiving ${total} threads`;
  return { total, done, percent, current, headline };
}

/**
 * The daemon reports threads deepest first with siblings unordered, so they are
 * re-sorted here. A thread whose parent is not in the archive (an archived one in
 * between) stands under the thread asked for.
 */
export function treeOrder(
  threads: readonly ArchiveProgress[],
  startedAt: (id: ThreadId) => number | undefined = () => undefined,
): { thread: ArchiveProgress; depth: number }[] {
  const ids = new Set(threads.map((thread) => thread.thread_id));
  const root = threads.find((thread) => !thread.parent);
  const children = new Map<string, ArchiveProgress[]>();
  const orphans: ArchiveProgress[] = [];
  const when = (thread: ArchiveProgress) => startedAt(thread.thread_id) ?? Number.MAX_SAFE_INTEGER;
  const sorted = [...threads].sort((a, b) => when(a) - when(b));
  for (const thread of sorted) {
    if (thread === root) continue;
    if (thread.parent && ids.has(thread.parent)) {
      const siblings = children.get(thread.parent) ?? [];
      siblings.push(thread);
      children.set(thread.parent, siblings);
    } else {
      orphans.push(thread);
    }
  }
  const out: { thread: ArchiveProgress; depth: number }[] = [];
  const visit = (thread: ArchiveProgress, depth: number) => {
    if (depth > MAX_DEPTH) return;
    out.push({ thread, depth });
    for (const child of children.get(thread.thread_id) ?? []) visit(child, depth + 1);
  };
  if (root) visit(root, 0);
  for (const orphan of orphans) visit(orphan, root ? 1 : 0);
  return out;
}
