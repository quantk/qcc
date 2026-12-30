// Pure: how the window asks for a thread's backlog. Steps are folded, so their long outputs come
// as excerpts (`Item.cut`) and each is read whole once it is unfolded; see `wholeOutputs.ts`.

import type { AgentWait, BriefTimeline } from "../api/protocol.gen";
import { LOOPBACK_LINE } from "./browser";
import { PAGE_LINES } from "./browserSteps";
import { MIN_WAIT_ID } from "./subthreads";
import { VERDICT_LINES } from "./testRuns";
import { THREAD_LINE } from "./threadRefs";
import { COMMITTED } from "./turnSummary";

/**
 * The lines of outputs that something shown without unfolding is read off. Whatever reads an output
 * for more than its first and last lines names its lines here, or an excerpt will not have them.
 */
export const TELLING_LINES: readonly RegExp[] = [THREAD_LINE, COMMITTED, LOOPBACK_LINE, ...VERDICT_LINES, ...PAGE_LINES];

/** As Rust's `regex` reads it, which has no lookaround and takes `\b` for the edge of a word in any script. */
export function rustPattern({ source, flags }: RegExp): string {
  return `${flags.includes("i") ? "(?i)" : ""}${source.replaceAll("\\b", "(?-u:\\b)")}`;
}

const TELLING = TELLING_LINES.map(rustPattern);

/** `waits`: what the agent waits on now. A step from before items named their task is found by its id. */
export function briefTimeline(waits: readonly AgentWait[] = []): BriefTimeline {
  const ids = waits.filter(({ id }) => id.length >= MIN_WAIT_ID).map(({ id }) => id.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&"));
  return { keep: ids.length > 0 ? [...TELLING, ids.join("|")] : [...TELLING] };
}
