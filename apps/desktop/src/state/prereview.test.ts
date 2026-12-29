import { describe, expect, it } from "vitest";

import type { Finding, PrereviewState, Thread, ThreadPrereview } from "../api/protocol.gen";
import {
  dismissedFindings,
  emptyVerdict,
  fileFindings,
  kindLabel,
  openFindings,
  prereviewPhase,
  prereviewStatus,
  prereviewWork,
} from "./prereview";
import { type Entry, emptyTimeline } from "./timeline";

function finding(id: string, fields: Partial<Finding> = {}): Finding {
  const place = { path: "a.rs", lines: [{ new: 1, text: "x" }] };
  return { id, title: id, severity: "medium", kind: "bug", seen: true, place, ...fields };
}

function prereview(findings: Finding[], fields: Partial<ThreadPrereview> = {}): ThreadPrereview {
  return { runs: 1, report: { head: "abc", at: 1, findings }, ...fields };
}

function review(state: PrereviewState | null, fields: Partial<Thread> = {}): Thread {
  const run = state && { number: 1, head: "abc", started_at: 100, state };
  return { id: "review", status: "idle", prereview: { runs: 1, run }, ...fields } as Thread;
}

describe("prereviewPhase", () => {
  const running = (fields: Partial<Thread> = {}) => prereviewPhase(review({ kind: "running" }, fields));

  it("is what the daemon says once the run is over, or before it begins", () => {
    expect(prereviewPhase({ status: "idle" } as Thread)).toBe("none");
    expect(prereviewPhase(review(null))).toBe("none");
    expect(prereviewPhase(review({ kind: "waiting" }))).toBe("getting");
    expect(prereviewPhase(review({ kind: "refused", message: "" }))).toBe("refused");
    // A later turn of the thread has nothing to do with it.
    expect(prereviewPhase(review({ kind: "reported" }, { status: "active" }))).toBe("reported");
  });

  it("follows the thread while it runs", () => {
    expect(running({ status: "active" })).toBe("working");
    expect(running({ status: "active", pending_interactions: [{} as never] })).toBe("waiting");
    expect(running({ last_turn_status: "failed", last_turn_at: 200 })).toBe("failed");
    expect(running({ last_turn_status: "failed", last_turn_at: 200, pending_resume: { at: 1, window: "5h" } })).toBe("limited");
    expect(running({ last_turn_status: "interrupted", last_turn_at: 200 })).toBe("stopped");
    expect(running({ status: "failed" })).toBe("failed");
  });

  it("does not take the end of an earlier turn for its own", () => {
    expect(running({ last_turn_status: "interrupted", last_turn_at: 50 })).toBe("working");
    expect(running({ last_turn_status: "failed", last_turn_at: 50 })).toBe("working");
    // Its turn ended and the daemon reads what it came to.
    expect(running({ last_turn_status: "completed", last_turn_at: 200 })).toBe("working");
  });
});

describe("prereviewStatus", () => {
  it("counts what is left to look at", () => {
    const [a, b] = [finding("a"), finding("b")];
    const reported = (findings: Finding[], dismissed: Finding[] = [], commented: string[] = []) => {
      const review_comments = commented.map((id) => ({ id, subject: { kind: "finding", finding: { id } }, wanted: true, state: { kind: "draft" } }));
      const run = { number: 1, head: "abc", started_at: 1, state: { kind: "reported" as const } };
      return prereviewStatus({ status: "idle", prereview: prereview(findings, { run, dismissed }), review_comments } as unknown as Thread);
    };
    expect(reported([a, b])).toBe("2 findings");
    expect(reported([a, b], [a])).toBe("1 finding");
    expect(reported([a], [a])).toBe("all skipped");
    expect(reported([a, b], [], ["a"])).toBe("1 finding");
    expect(reported([a, b], [b], ["a"])).toBe("none left");
    expect(reported([])).toBe("no findings");
    expect(prereviewStatus({ status: "idle" } as Thread)).toBe("Not run");
  });
});

describe("findings", () => {
  it("are open until they are put aside", () => {
    const [a, b, outside, nowhere] = [
      finding("a"),
      finding("b"),
      finding("outside", { outside: true }),
      finding("nowhere", { place: null }),
    ];
    const all = prereview([a, b, outside, nowhere], { dismissed: [b, finding("old")] });
    expect(openFindings(all).map(({ id }) => id)).toEqual(["a", "outside", "nowhere"]);
    expect(dismissedFindings(all).map(({ id }) => id)).toEqual(["b"]);
    expect(openFindings(null)).toEqual([]);
  });

  it("mark a file by the most serious", () => {
    const elsewhere = { path: "b.rs", lines: [] };
    const files = fileFindings([
      finding("1", { severity: "low" }),
      finding("2", { severity: "high" }),
      finding("3", { place: elsewhere }),
      finding("4", { place: null }),
    ]);
    expect([...files].map(([path, { count, worst }]) => [path, count, worst.id])).toEqual([
      ["a.rs", 2, "2"],
      ["b.rs", 1, "3"],
    ]);
  });

  it("are named by their kind", () => {
    expect(kindLabel(finding("a"))).toBe("Bug");
    expect(kindLabel(finding("a", { kind: "error_handling" }))).toBe("Error handling");
    expect(kindLabel(finding("a", { kind: undefined }))).toBe("");
  });

  it("say how far nothing goes", () => {
    expect(emptyVerdict({ head: "a", at: 1, unchecked: ["the tests"] })).toContain("below");
    expect(emptyVerdict({ head: "a", at: 1 })).toContain("did not say");
  });
});

describe("prereviewWork", () => {
  it("is of the latest run, whoever wrote to the agent since", () => {
    const user = (key: string, prereview: boolean) =>
      ({ kind: "user", key, text: "", ...(prereview ? { origin: { kind: "prereview" } } : {}) }) as Entry;
    const item = (key: string) => ({ kind: "item", key, item: { type: "reasoning", text: "" } }) as Entry;
    const entries = [user("1", true), item("old"), user("2", true), item("a"), user("3", false), item("b")];
    const work = prereviewWork({ ...emptyTimeline, entries });
    expect(work.steps.map(({ key }) => key)).toEqual(["a", "b"]);
    expect(prereviewWork(emptyTimeline).steps).toEqual([]);
  });

  it("leaves the report itself out of what the agent said", () => {
    const start = { kind: "user", key: "1", text: "", origin: { kind: "prereview" } } as Entry;
    const said = (key: string, text: string) => ({ kind: "item", key, item: { type: "agentMessage", text } }) as Entry;
    const only = said("a", "```qcc-review\n{");
    const work = prereviewWork({ ...emptyTimeline, entries: [start, said("b", "Done.\n\n```qcc-review\n{}\n```"), only] });
    expect(work.writing).toBe(true);
    expect(work.steps.map(({ item }) => "text" in item && item.text)).toEqual(["Done."]);
  });
});
