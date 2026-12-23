import { describe, expect, it } from "vitest";

import type { Item, ThreadEvent } from "../api/protocol.gen";
import { type Timeline, applyEvents, emptyTimeline } from "./timeline";
import { turnSummary } from "./turnSummary";

type Body = Record<string, unknown>;

let ids = 0;
const item = (body: Body): Item => ({ id: `i${++ids}`, status: "completed", ...body }) as Item;
const reply = () => item({ type: "agentMessage", text: "Done." });
const edit = (path: string, diff: string | null = "-a\n+b\n+c", extra: Body = {}) =>
  item({ type: "fileChange", path, diff, ...extra });
const command = (text: string, extra: Body = {}) => item({ type: "command", command: text, exit_code: 0, ...extra });

/** One event list per turn. */
function timeline(...turns: Item[][]): Timeline {
  let seq = 0;
  const events = turns.flatMap((items, turn) =>
    [
      { type: "turn/started", turn_id: `t${turn}` },
      ...items.map((item) => ({ type: "item/completed", turn_id: `t${turn}`, item })),
      { type: "turn/completed", turn_id: `t${turn}`, status: "completed" },
    ].map((event) => ({ ...event, seq: ++seq, ts: seq }) as unknown as ThreadEvent),
  );
  return applyEvents(emptyTimeline, events);
}

function summary(...items: Item[]) {
  const last = reply();
  return turnSummary(timeline([...items, last]), last.id, "/w");
}

describe("turnSummary", () => {
  it("is nothing for a turn without edits, commits or tests", () => {
    expect(summary(command("ls"), item({ type: "fileRead", path: "/w/a" }))).toBeNull();
  });

  it("counts a file edited several times once and sums its lines", () => {
    const found = summary(edit("/w/a.ts"), edit("a.ts", "@@ -1 +1 @@\n-x\n+y"), edit("/w/b.ts", "+n"));
    expect(found?.files).toEqual([
      { path: "/w/a.ts", lines: { additions: 3, deletions: 2 } },
      { path: "/w/b.ts", lines: { additions: 1, deletions: 0 } },
    ]);
    expect(found?.lines).toEqual({ additions: 4, deletions: 2 });
  });

  it("gives no total when an edit came without a countable diff", () => {
    const found = summary(edit("/w/a", null), edit("/w/b"));
    expect(found?.files.map((file) => file.lines)).toEqual([null, { additions: 2, deletions: 1 }]);
    expect(found?.lines).toBeNull();
    expect(summary(edit("/w/a", "just text"))?.lines).toBeNull();
  });

  it("counts the files of one patch apart", () => {
    const found = summary(edit("/w/a, /w/b", "@@ -0,0 +1 @@\n+x\n@@ -0,0 +1 @@\n+y"));
    expect(found?.files.map((file) => file.path)).toEqual(["/w/a", "/w/b"]);
    expect(found?.lines).toEqual({ additions: 2, deletions: 0 });
  });

  it("leaves out refused and failed edits, but not what a failed command was seen to change", () => {
    expect(summary(edit("/w/a", "+x", { status: "declined" }), edit("/w/b", "+x", { status: "failed" }))).toBeNull();
    const call = command("sed -i s/a/b/ c && false", { status: "failed", exit_code: 1 });
    expect(summary(call, edit("/w/c", "+x", { status: "failed", parent: call.id }))?.files).toHaveLength(1);
  });

  it("includes the steps of sub-agents", () => {
    const call = item({ type: "tool", name: "Agent" });
    expect(summary(call, edit("/w/sub", "+x", { parent: call.id }))?.files).toHaveLength(1);
  });

  it("takes commits from git's own line", () => {
    const commit = command(`git add -A && git commit -m "$(cat <<'EOF'\nFix it\nEOF\n)"`, {
      output: "[main 1a2b3c4] Fix it\r\n 1 file changed, 1 insertion(+)\n",
    });
    const other = command("git -C /x commit -qm y", { output: "" });
    const root = command("git commit -m first", { output: "[task/a-b (root-commit) abcdef0] first\n" });
    expect(summary(commit, other, root)?.commits).toEqual([
      { hash: "1a2b3c4", subject: "Fix it" },
      { hash: "abcdef0", subject: "first" },
    ]);
  });

  it("does not take a commit from anything else", () => {
    const output = "[main 1a2b3c4] Fix it\n";
    expect(summary(command("cat notes", { output }))).toBeNull();
    expect(summary(command("git commit --dry-run", { output }))).toBeNull();
    expect(summary(command("git commit -m x", { output, status: "failed", exit_code: 1 }))).toBeNull();
    expect(summary(command("git commit -m x", { output: "nothing to commit" }))).toBeNull();
  });

  it("keeps the amended commit instead of the one it replaced", () => {
    const first = command("git commit -m x", { output: "[main 1111111] x\n" });
    const amend = command("git commit --amend --no-edit", { output: "[main 2222222] x\n" });
    expect(summary(first, amend)?.commits.map((commit) => commit.hash)).toEqual(["2222222"]);
  });

  it("reports the last test run and whether files changed after it", () => {
    const failing = command("cargo test", { status: "failed", exit_code: 101 });
    const passing = command("cargo test");
    expect(summary(failing, edit("/w/a"), passing)?.tests).toEqual({ outcome: "passed", beforeLastEdit: false });
    expect(summary(passing, edit("/w/a"))?.tests).toEqual({ outcome: "passed", beforeLastEdit: true });
    expect(summary(command("cargo test", { status: "failed", exit_code: 101 }))?.tests?.outcome).toBe("failed");
  });

  it("says nothing of tests when the last run's end is unknown", () => {
    expect(summary(command("cargo test"), command("cargo test | tail"))).toBeNull();
  });

  it("does not count what the test command itself rewrote as a later edit", () => {
    const run = command("pytest --snapshot-update");
    expect(summary(run, edit("/w/snap", "+x", { parent: run.id }))?.tests?.beforeLastEdit).toBe(false);
  });

  it("keeps each turn to itself and shows nothing for a running one", () => {
    const first = reply();
    const second = reply();
    const both = timeline([edit("/w/a"), first], [command("cargo test"), second]);
    expect(turnSummary(both, first.id, "/w")?.tests).toBeNull();
    expect(turnSummary(both, second.id, "/w")?.files).toEqual([]);

    const running = applyEvents(emptyTimeline, [
      { type: "turn/started", turn_id: "t", seq: 1, ts: 1 },
      { type: "item/completed", turn_id: "t", item: edit("/w/a"), seq: 2, ts: 2 },
      { type: "item/completed", turn_id: "t", item: first, seq: 3, ts: 3 },
    ] as unknown as ThreadEvent[]);
    expect(turnSummary(running, first.id, "/w")).toBeNull();
  });

  it("is the same object while later turns stream", () => {
    const first = reply();
    const before = timeline([edit("/w/a"), first]);
    const after = applyEvents(before, [
      { type: "turn/started", turn_id: "n", seq: 100, ts: 100 },
      { type: "item/completed", turn_id: "n", item: edit("/w/b"), seq: 101, ts: 101 },
    ] as unknown as ThreadEvent[]);
    expect(turnSummary(after, first.id, "/w")).toBe(turnSummary(before, first.id, "/w"));
  });
});
