// How an ended turn came out: the files its edits named, the commits it made and the last
// test run. Read from the timeline's items alone, whichever agent they came from.

import type { Item, ItemId } from "../api/protocol.gen";
import { parseDiff } from "./diff";
import { programName, shellSteps } from "./shell";
import { type TestOutcome, testOutcome } from "./testRuns";
import type { ItemEntry, Timeline } from "./timeline";

export type LineCounts = { additions: number; deletions: number };

export type EditedFile = {
  /** As the agent named it. */
  path: string;
  /** Summed over its edits; null when one of them came without a countable diff. */
  lines: LineCounts | null;
};

export type TurnCommit = { hash: string; subject: string };

export type TurnSummary = {
  files: readonly EditedFile[];
  lines: LineCounts | null;
  commits: readonly TurnCommit[];
  tests: { outcome: "passed" | "failed"; beforeLastEdit: boolean } | null;
};

type FileChange = Extract<Item, { type: "fileChange" }>;
type Command = Extract<Item, { type: "command" }>;

type Edit = { path: string; lines: LineCounts | null };
type CommandFacts = { tests: TestOutcome | null; commits: readonly TurnCommit[]; amends: boolean };

// Items never change in place, so each is read once however often the timeline moves.
const edits = new WeakMap<FileChange, readonly Edit[]>();
const commands = new WeakMap<Command, CommandFacts>();

function countLines(diff: string, path: string): LineCounts | null {
  const files = parseDiff(diff, path);
  let additions = 0;
  let deletions = 0;
  for (const file of files) {
    additions += file.additions;
    deletions += file.deletions;
  }
  if (additions + deletions > 0) return { additions, deletions };
  // Bare `+`/`-` lines, as some agents report an edit they have only asked for.
  const lines = diff.split("\n").filter((line) => line !== "");
  if (files.length > 0 || lines.length === 0 || !lines.every((line) => line[0] === "+" || line[0] === "-")) return null;
  const added = lines.filter((line) => line[0] === "+").length;
  return { additions: added, deletions: lines.length - added };
}

function editsOf(item: FileChange): readonly Edit[] {
  let found = edits.get(item);
  if (found) return found;
  // One item may stand for a patch over several files, their absolute paths in a list.
  const listed = item.path.split(", ");
  const paths = listed.length > 1 && listed.every((path) => path.startsWith("/")) ? listed : [item.path];
  if (paths.length === 1) {
    found = [{ path: item.path, lines: item.diff ? countLines(item.diff, item.path) : null }];
  } else {
    const parsed = item.diff ? parseDiff(item.diff) : [];
    const total = item.diff ? countLines(item.diff, "") : null;
    found = paths.map((path, index) => {
      const own = parsed.filter((file) => file.path !== "" && path.endsWith(`/${file.path.replace(/^\//, "")}`));
      // Without headers naming them only the sum is known; it stays on the first.
      const lines =
        own.length > 0
          ? {
              additions: own.reduce((sum, file) => sum + file.additions, 0),
              deletions: own.reduce((sum, file) => sum + file.deletions, 0),
            }
          : total && parsed.every((file) => file.path === "")
            ? index === 0
              ? total
              : { additions: 0, deletions: 0 }
            : null;
      return { path, lines };
    });
  }
  edits.set(item, found);
  return found;
}

/** `[main 1a2b3c4] Subject`, which git prints only for a commit it has made. */
export const COMMITTED = /^\[(?:detached HEAD|[^\s\]]+)(?: \(root-commit\))? ([0-9a-f]{7,40})\] (.*)$/gm;
const GIT_VALUES = new Set(["-C", "-c", "--git-dir", "--work-tree"]);

/** The arguments of a `git commit`; null for any other command. */
function commitArgs(words: readonly string[]): readonly string[] | null {
  if (words.length === 0 || programName(words[0]!) !== "git") return null;
  let at = 1;
  while (words[at]?.startsWith("-")) at += GIT_VALUES.has(words[at]!) ? 2 : 1;
  return words[at] === "commit" && !words.includes("--dry-run") ? words.slice(at + 1) : null;
}

function factsOf(item: Command): CommandFacts {
  let found = commands.get(item);
  if (found) return found;
  const args = shellSteps(item.command)
    .steps.map((step) => commitArgs(step.words))
    .filter((args) => args !== null);
  const succeeded = item.status === "completed" && (item.exit_code ?? 0) === 0;
  const commits =
    args.length > 0 && succeeded
      ? [...(item.output ?? "").replace(/\r/g, "").matchAll(COMMITTED)].map((match) => ({
          hash: match[1]!,
          subject: match[2]!,
        }))
      : [];
  found = { tests: testOutcome(item), commits, amends: args.some((own) => own.includes("--amend")) };
  commands.set(item, found);
  return found;
}

type Walked = { item: Item; parent: Item | undefined };

/** `items` in the order they ran, a sub-agent's steps right after its call. */
export function summarize(items: readonly Walked[], cwd: string): TurnSummary | null {
  const files = new Map<string, EditedFile>();
  let commits: TurnCommit[] = [];
  let tests: { outcome: TestOutcome; by: ItemId; edited: boolean } | null = null;
  for (const { item, parent } of items) {
    if (item.type === "fileChange") {
      // Changes a command is seen to have made happened even if it then failed.
      const made = item.status === "completed" || (parent?.type === "command" && item.status === "failed");
      if (!made) continue;
      // What the test command itself rewrote is what it tested.
      if (tests && item.parent !== tests.by) tests.edited = true;
      for (const edit of editsOf(item)) {
        const key = edit.path.startsWith("/") ? edit.path : `${cwd}/${edit.path.replace(/^\.\//, "")}`;
        const before = files.get(key);
        const lines = !before
          ? edit.lines
          : before.lines && edit.lines
            ? {
                additions: before.lines.additions + edit.lines.additions,
                deletions: before.lines.deletions + edit.lines.deletions,
              }
            : null;
        files.set(key, { path: before?.path ?? edit.path, lines });
      }
    } else if (item.type === "command") {
      const facts = factsOf(item);
      if (facts.tests) tests = { outcome: facts.tests, by: item.id, edited: false };
      // An amended commit takes the place of the one before it.
      if (facts.amends && facts.commits.length > 0) commits.pop();
      commits = [...commits, ...facts.commits];
    }
  }
  const list = [...files.values()];
  let lines: LineCounts | null = { additions: 0, deletions: 0 };
  for (const file of list) {
    lines =
      lines && file.lines
        ? { additions: lines.additions + file.lines.additions, deletions: lines.deletions + file.lines.deletions }
        : null;
  }
  const verdict =
    tests && tests.outcome !== "unknown" ? { outcome: tests.outcome, beforeLastEdit: tests.edited } : null;
  if (list.length === 0 && commits.length === 0 && !verdict) return null;
  return { files: list, lines: list.length > 0 ? lines : null, commits, tests: verdict };
}

/** The first entry that began after `seq`; entries stand in the order they began. */
function after(timeline: Timeline, seq: number): number {
  let low = 0;
  let high = timeline.entries.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((timeline.seqOf[timeline.entries[middle]!.key] ?? 0) > seq) high = middle;
    else low = middle + 1;
  }
  return low;
}

function turnItems(timeline: Timeline, from: number, to: number): Walked[] {
  const items: Walked[] = [];
  const walk = (entry: ItemEntry, parent: Item | undefined) => {
    items.push({ item: entry.item, parent });
    for (const step of timeline.steps[entry.item.id] ?? []) walk(step, entry.item);
  };
  for (let index = after(timeline, from); index < timeline.entries.length; index++) {
    const entry = timeline.entries[index]!;
    if ((timeline.seqOf[entry.key] ?? 0) > to) break;
    if (entry.kind === "item") walk(entry, undefined);
  }
  return items;
}

type Cached = { cwd: string; items: readonly Walked[]; summary: TurnSummary | null };
const summaries = new WeakMap<object, Cached>();

/**
 * Of the ended turn that `replyItem` is the last reply of; null for any other item and for a
 * turn with nothing to report. The same object until one of the turn's items changes.
 */
export function turnSummary(timeline: Timeline, replyItem: ItemId, cwd: string): TurnSummary | null {
  const { ended } = timeline.turns;
  const index = ended.findLastIndex((turn) => turn.replyItem === replyItem);
  if (index < 0) return null;
  const turn = ended[index]!;
  const items = turnItems(timeline, ended[index - 1]?.seq ?? 0, turn.seq);
  const cached = summaries.get(turn);
  if (
    cached &&
    cached.cwd === cwd &&
    cached.items.length === items.length &&
    cached.items.every((walked, at) => walked.item === items[at]!.item)
  ) {
    return cached.summary;
  }
  const summary = summarize(items, cwd);
  summaries.set(turn, { cwd, items, summary });
  return summary;
}
