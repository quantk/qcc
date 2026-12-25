import type { Thread } from "../api/protocol.gen";

/** What moves with every piece of a streamed answer, and no entry of the timeline draws. */
const PROGRESS: ReadonlySet<string> = new Set<keyof Thread>(["last_seq", "updated_at", "activity", "usage"]);

/**
 * The thread as the timeline's rows see it: `previous` for as long as nothing they draw
 * changed, so that an answer being written renders its own row and not all of them.
 */
export function rowThread(previous: Thread | null, next: Thread): Thread {
  if (!previous || previous === next) return next;
  const keys = new Set([...Object.keys(previous), ...Object.keys(next)]) as Set<keyof Thread>;
  for (const key of keys) {
    if (!PROGRESS.has(key) && !same(previous[key], next[key])) return next;
  }
  return previous;
}

/** Each projection is parsed anew, so equal lists are never the same object. */
function same(a: unknown, b: unknown): boolean {
  return Object.is(a, b) || (typeof a === "object" && typeof b === "object" && JSON.stringify(a) === JSON.stringify(b));
}
