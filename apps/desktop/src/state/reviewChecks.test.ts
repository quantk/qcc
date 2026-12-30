import { describe, expect, it } from "vitest";

import type { CheckRun, ClosedThread, Finding, KeptDiscussion, KeptDiscussions, Thread, ThreadCheck, ThreadPrereview } from "../api/protocol.gen";
import { checkAllPlan, checkOf, progressLine, readUpTo } from "./reviewChecks";
import { type ReviewThread, isLeft, reviewThreads } from "./reviewThreads";

const check = (fields: Partial<ThreadCheck> = {}): ThreadCheck => ({ verdict: "relevant", text: "Why.", head: "bbb", at: 50, ...fields });
const run = (fields: Partial<CheckRun> = {}): CheckRun => ({ id: 1, started_at: 1, step: { kind: "reading" }, ...fields });
const finding = (id: string): Finding => ({ id, title: id, severity: "low", kind: "bug", seen: true });
const said = (mine: boolean, resolved = false, may_resolve = true): KeptDiscussion => ({
  discussion: { id: "d1", notes: [{ id: "n1", author: "x", mine, text: "Hm", at: 10, url: "" }], resolution: { resolved }, may_resolve, may_reply: true },
});

const closedAt = (at: number): ClosedThread => ({ at, head: "aaa", stood: true, changed: false });

function only(kept: KeptDiscussions, prereview?: Partial<ThreadPrereview>): ReviewThread {
  const review = { review: { head: "bbb" }, prereview } as Thread;
  const threads = reviewThreads({ review, questions: [], kept });
  expect(threads).toHaveLength(1);
  return threads[0]!;
}
const found: Partial<ThreadPrereview> = { report: { head: "bbb", at: 1, findings: [finding("1-1")] } };
const skipped: Partial<ThreadPrereview> = { ...found, dismissed: [finding("1-1")] };

describe("what an agent said of a thread", () => {
  it("is found by any name the thread had, the latest of them", () => {
    const checks = { "question:q1": check({ at: 5 }), "discussion:d1": check({ at: 9 }), "finding:1-1": check({ at: 99 }) };
    expect(checkOf({ checks }, ["question:q1", "discussion:d1"])?.at).toBe(9);
    expect(checkOf({ checks }, ["comment:c1"])).toBeUndefined();
    expect(checkOf({}, ["comment:c1"])).toBeUndefined();
  });

  it("is of an earlier commit once the review went on", () => {
    expect(only({ checks: { "finding:1-1": check() } }, found).stale).toBe(false);
    expect(only({ checks: { "finding:1-1": check({ head: "aaa" }) } }, found).stale).toBe(true);
    expect(only({}, found).stale).toBe(false);
  });

  it("is news once it says otherwise, until the user looks", () => {
    const checks = { "finding:1-1": check({ verdict: "looksFixed", turned_at: 50 }) };
    expect(only({ checks }, found)).toMatchObject({ news: true, turned: true, unmarked: { host: true, agent: true } });
    expect(only({ checks, seen: { "finding:1-1": { at: 60, head: "bbb" } } }, found)).toMatchObject({ news: false, turned: false, unmarked: { host: false, agent: false } });
    expect(only({ checks: { "finding:1-1": check() } }, found).news).toBe(false);
  });

  it("opens nothing the user closed, and says so only of what is relevant after all", () => {
    const closed = { "finding:1-1": closedAt(40) };
    const again = only({ closed, checks: { "finding:1-1": check({ turned_at: 50 }) } }, skipped);
    expect(again).toMatchObject({ status: "closed", news: false, unlooked: true, unmarked: { host: true, agent: true } });
    const fine = only({ closed, checks: { "finding:1-1": check({ verdict: "looksFixed", turned_at: 50 }) } }, skipped);
    expect(fine).toMatchObject({ status: "closed", unlooked: false });
    // Closed after the agent said it: the user knew.
    const known = only({ closed: { "finding:1-1": closedAt(70) }, checks: { "finding:1-1": check({ turned_at: 50 }) } }, skipped);
    expect(known.unlooked).toBe(false);
  });

  it("gives back to the user what waited for the author", () => {
    const of = (verdict: ThreadCheck["verdict"], discussion = said(true), fields: Partial<ThreadCheck> = {}) =>
      isLeft(only({ discussions: [discussion], checks: { "discussion:d1": check({ verdict, ...fields }) } }));
    expect(isLeft(only({ discussions: [said(true)] }))).toBe(false);
    expect(of("relevant")).toBe(false);
    expect(of(null)).toBe(false);
    expect(of("looksFixed")).toBe(true);
    expect(of("notRelevant")).toBe(true);
    expect(of("looksFixed", said(true, true))).toBe(false);
    // There is nothing the user could do about it.
    expect(of("looksFixed", said(true, false, false))).toBe(false);
    expect(of("relevant", said(true), { turned_at: 50 })).toBe(true);
  });

  it("is on its way while a check has the thread before it", () => {
    const checking = only({ check_runs: [run({ all: true, threads: ["finding:1-1"] })] }, found);
    expect(checking).toMatchObject({ checking: true });
    expect(checking.run).toBeUndefined();
    const failed = run({ step: { kind: "failed", message: "No." }, threads: ["finding:1-1"] });
    expect(only({ check_runs: [failed] }, found)).toMatchObject({ checking: false, run: failed });
  });
});

describe("a problem found in the new commits", () => {
  it("is a finding as any other, and news from the start", () => {
    expect(only({}, { added: [finding("c1-1")], additions: 1 })).toMatchObject({ id: "c1-1", status: "open", news: true });
    expect(only({ seen: { "finding:c1-1": { at: 9, head: "bbb" } } }, { added: [finding("c1-1")] }).news).toBe(false);
  });
});

describe("the check of all threads", () => {
  it("tells how far it is", () => {
    expect(progressLine(run({ step: { kind: "preparing" } }))).toBe("Looking for newer commits…");
    expect(progressLine(run({ step: { kind: "updating" } }))).toBe("Updating to the newest commits…");
    expect(progressLine(run({ total: 3, threads: ["finding:1-1"] }))).toBe("2 of 3 checked");
    expect(progressLine(run({ total: 0 }))).toBe("Looking for new problems…");
  });

  it("knows the commit an agent read the code up to", () => {
    expect(readUpTo({}, {})).toBeUndefined();
    expect(readUpTo({ prereview: found }, {})).toBe("bbb");
    expect(readUpTo({ prereview: found }, { searched: { head: "ccc", at: 9 } })).toBe("ccc");
    expect(readUpTo({ prereview: found }, { searched: { head: "aaa", at: 0 } })).toBe("bbb");
  });

  it("says before it begins what it is about to do", () => {
    const review = { review: { head: "bbb" }, prereview: found } as Thread;
    const plan = (open: number, latest: string, kept: KeptDiscussions = {}) => checkAllPlan({ review, kept, open, latest });
    expect(plan(0, "bbb")).toHaveProperty("blocked");
    expect(plan(2, "bbb")).toEqual({ does: "The agent compares 2 open threads with the code. It closes and sends nothing. If the author has pushed since, the review is updated first" });
    expect(plan(1, "ccc")).toEqual({
      does: "The agent compares the open thread with the code and looks for new problems in the new commits. It closes and sends nothing. The review is updated to the newest commits first",
    });
    expect(plan(0, "bbb", { searched: { head: "aaa", at: 5 } })).toEqual({ does: "The agent looks for new problems in the new commits. It closes and sends nothing. If the author has pushed since, the review is updated first" });
    const begun = { review: { head: "bbb", started: "aaa" } } as Thread;
    expect(checkAllPlan({ review: begun, kept: {}, open: 0, latest: "bbb" })).toHaveProperty("does");
  });
});
