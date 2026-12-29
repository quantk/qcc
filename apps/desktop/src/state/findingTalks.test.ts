import { describe, expect, it } from "vitest";

import type { Finding, ReviewComment, Thread, ThreadPrereview } from "../api/protocol.gen";
import {
  arrangeNotes,
  foldOf,
  hasNews,
  isShown,
  opensByItself,
  pressingQuestion,
  shownInDiff,
  skipMark,
  talkState,
  talksOf,
  toClose,
} from "./findingTalks";

function finding(id: string, fields: Partial<Finding> = {}): Finding {
  const place = { path: "a.rs", lines: [{ new: 1, text: "x" }] };
  return { id, title: id, severity: "medium", kind: "bug", seen: true, place, ...fields };
}

const prereview = (findings: Finding[], fields: Partial<ThreadPrereview> = {}): ThreadPrereview => ({
  runs: 1,
  report: { head: "abc", at: 1, findings },
  ...fields,
});

const ANSWERED = { status: "idle", last_turn_status: "completed" } as const;
const WORKING = { status: "active" } as const;
const WAITING: Partial<Thread> = { status: "active", pending_interactions: [{} as never] };
const FAILED = { status: "idle", last_turn_status: "failed" } as const;
const LIMITED = { ...FAILED, pending_resume: { at: 1, window: "5h" } } as const;

function question(id: string, about?: string, how: Partial<Thread> = ANSWERED, done = false): Thread {
  return { id, ...how, question: { head: "abc", done, ...(about ? { finding: { id: about, title: about } } : {}) } } as Thread;
}

const [a, b] = [finding("a"), finding("b")];

function notes(review: ThreadPrereview | null, questions: Thread[], fields: { peeked?: string; asking?: boolean } = {}): string[] {
  const { peeked = null, asking = false } = fields;
  return arrangeNotes({ review: { prereview: review }, questions, peeked, asking }).map((note) => {
    if (note.kind === "draft") return "field";
    const ids = note.questions.map(({ id }) => id).join("+");
    if (note.kind === "finding") return ids ? `${note.id}: ${ids}` : note.id;
    return note.gone ? `gone ${note.gone.id}: ${ids}` : ids;
  });
}

describe("a conversation about a finding", () => {
  it("is all that was asked about it, in the order it was asked", () => {
    const questions = [question("q1"), question("q2", "b"), question("q3", "a"), question("q4", "b")];
    expect([...talksOf(questions)].map(([id, talk]) => [id, talk.map((one) => one.id)])).toEqual([
      ["b", ["q2", "q4"]],
      ["a", ["q3"]],
    ]);
  });

  it("stands as the question that needs the user most, the later of two alike", () => {
    expect(talkState([])).toBeNull();
    const [done, answered, working] = [question("1", "a", ANSWERED, true), question("2", "a"), question("3", "a", WORKING)];
    expect(talkState([done])).toBe("done");
    expect(talkState([done, answered])).toBe("answered");
    expect(talkState([working, answered])).toBe("working");
    expect(talkState([working, question("4", "a", WAITING), question("5", "a", FAILED)])).toBe("waiting");
    expect(pressingQuestion([answered, question("6", "a"), done])?.id).toBe("6");
    expect(pressingQuestion([])).toBeUndefined();
  });

  it("is unfolded until it is skipped", () => {
    expect(opensByItself(null)).toBe(false);
    expect(opensByItself("done")).toBe(false);
    for (const state of ["waiting", "working", "answered", "failed"] as const) expect(opensByItself(state)).toBe(true);
  });

  it("is closed where the agent is through, and opened again whole", () => {
    const all = [
      question("answered", "a"),
      question("failed", "a", FAILED),
      question("done", "a", ANSWERED, true),
      question("working", "a", WORKING),
      question("waiting", "a", WAITING),
      question("limited", "a", LIMITED),
    ];
    expect(toClose(all, true).map(({ id }) => id)).toEqual(["answered", "failed"]);
    expect(toClose(all, false).map(({ id }) => id)).toEqual(["done"]);
  });

  it("tells of an answer that came while its card is folded", () => {
    const at = (last_turn_at: number, how: Partial<Thread> = ANSWERED) => [question("q", "a", { ...how, last_turn_at })];
    const folded = foldOf(at(5, WORKING), false);
    expect(hasNews(at(5, WORKING), folded)).toBe(false);
    expect(hasNews(at(9), folded)).toBe(true);
    expect(hasNews(at(9), foldOf(at(9), false))).toBe(false);
    expect(hasNews(at(9), foldOf(at(5), true))).toBe(false);
    expect(hasNews(at(9), undefined)).toBe(false);
  });
});

describe("the mark that something is skipped", () => {
  it("is of the finding by itself, and of a question once it is closed", () => {
    expect(skipMark([], false)).toEqual({ skipped: false, blocked: undefined });
    expect(skipMark([], true).skipped).toBe(true);
    expect(skipMark([question("q", "a", ANSWERED, true)], false).skipped).toBe(false);
    expect(skipMark([question("q")]).skipped).toBe(false);
    expect(skipMark([question("q", undefined, ANSWERED, true)]).skipped).toBe(true);
  });

  it("cannot be set while the agent is at it, says why, and can always be taken back", () => {
    for (const how of [WORKING, WAITING, LIMITED]) {
      const talk = [question("before", "a"), question("q", "a", how)];
      expect(skipMark(talk, false).blocked).toMatch(/^The agent .+: .*(skip|stop) it/);
      expect(skipMark(talk, true).blocked).toBeUndefined();
    }
    for (const how of [ANSWERED, FAILED, { status: "idle", last_turn_status: "interrupted" } as const]) {
      expect(skipMark([question("q", "a", how)], false).blocked).toBeUndefined();
    }
  });
});

describe("a finding", () => {
  const shown = (review: ThreadPrereview, questions: Thread[], peeked: string | null = null) =>
    shownInDiff({ prereview: review }, talksOf(questions), peeked).map(({ id }) => id);

  it("is hidden with the others unless something was asked about it, or it was gone to", () => {
    const hidden = prereview([a, b], { hidden: true });
    expect(shown(hidden, [])).toEqual([]);
    expect(shown(hidden, [question("q", "b")])).toEqual(["b"]);
    expect(shown(hidden, [question("q", "b", ANSWERED, true)])).toEqual(["b"]);
    expect(shown(hidden, [], "a")).toEqual(["a"]);
  });

  it("that was skipped stays in its place, with what was asked about it", () => {
    const skipped = prereview([a, b], { dismissed: [a] });
    expect(shown(skipped, [])).toEqual(["a", "b"]);
    expect(notes(skipped, [question("q", "a", ANSWERED, true)])).toEqual(["a: q", "b"]);
  });

  it("that was skipped goes with the hidden ones, unless something goes on about it", () => {
    const skipped = prereview([a, b], { dismissed: [a], hidden: true });
    const done = [question("q", "a", ANSWERED, true)];
    expect(shown(skipped, done)).toEqual([]);
    expect(shown(skipped, done, "a")).toEqual(["a"]);
    for (const how of [WORKING, WAITING, LIMITED]) expect(shown(skipped, [question("q", "a", how)])).toEqual(["a"]);
  });

  it("without lines in the diff is left to the Pre-review screen, by the same rules", () => {
    const outside = finding("outside", { outside: true });
    const review = prereview([finding("nowhere", { place: null }), outside, a], { dismissed: [outside], hidden_severities: ["medium"] });
    expect(shown(prereview([finding("nowhere", { place: null }), outside, a]), [question("q", "nowhere")])).toEqual(["a"]);
    expect(isShown({ prereview: review }, outside, talksOf([]), null)).toBe(false);
    expect(isShown({ prereview: review }, outside, talksOf([question("q", "outside", WAITING)]), null)).toBe(true);
    expect(notes(review, [question("q1", "nowhere"), question("q2", "outside")])).toEqual([]);
  });
});

describe("a finding with a comment to the author", () => {
  const comment = (finding: Finding, fields: Partial<ReviewComment> = {}): ReviewComment => ({
    id: `c-${finding.id}`,
    subject: { kind: "finding", finding },
    wanted: true,
    state: { kind: "draft" },
    ...fields,
  });
  const sent = { state: { kind: "sent", at: 1, target: { kind: "change" }, posted: { id: "1", url: "https://x" } } } as const;
  const arranged = (review: ThreadPrereview, comments: ReviewComment[], questions: Thread[] = [], peeked: string | null = null) =>
    arrangeNotes({ review: { prereview: review, review_comments: comments }, questions, peeked, asking: false }).map((note) =>
      note.kind === "finding" && note.gone ? `earlier ${note.id}` : note.id,
    );

  it("stays while its level is hidden, until the comment is sent", () => {
    const hidden = prereview([a, b], { hidden: true });
    expect(arranged(hidden, [comment(b)])).toEqual(["b"]);
    expect(arranged(hidden, [comment(a, sent), comment(b, { wanted: false })])).toEqual([]);
  });

  it("outlives the pre-review that found it, with what was asked about it if anything was", () => {
    const [old, older] = [finding("old"), finding("older")];
    const review = prereview([a]);
    expect(arranged(review, [comment(a), comment(old), comment(older, sent)])).toEqual(["a", "earlier old", "earlier older"]);
    expect(arranged(review, [comment(old)], [question("q", "old")])).toEqual(["a", "q"]);
    expect(arranged(review, [comment(old, { wanted: false })])).toEqual(["a"]);
    expect(arranged(review, [comment(old, { wanted: false })], [], "old")).toEqual(["a", "earlier old"]);
    const skipped = prereview([a], { dismissed: [old] });
    expect(arranged(skipped, [comment(old)], [question("q", "old", ANSWERED, true)])).toEqual(["a", "q"]);
  });
});

describe("arrangeNotes", () => {
  it("keeps what was asked about a finding in its card, and the rest apart", () => {
    const questions = [question("q1"), question("q2", "b"), question("q3"), question("q4", "b")];
    expect(notes(prereview([a, b]), questions, { asking: true })).toEqual(["a", "b: q2+q4", "q1", "q3", "field"]);
    expect(notes(null, [question("q1")])).toEqual(["q1"]);
  });

  it("keeps the conversation about a finding that a later run does not have", () => {
    const questions = [question("q1", "old"), question("q2"), question("q3", "old", ANSWERED, true)];
    expect(notes(prereview([a]), questions)).toEqual(["a", "gone old: q1+q3", "q2"]);
    expect(notes(prereview([a], { hidden: true }), questions)).toEqual(["gone old: q1+q3", "q2"]);
  });

  it("does not bring back a skipped one once the finding is no more", () => {
    const review = prereview([a], { dismissed: [finding("old")] });
    expect(notes(review, [question("q", "old", ANSWERED, true)])).toEqual(["a"]);
    expect(notes(review, [question("q", "old", ANSWERED, true)], { peeked: "old" })).toEqual(["a", "gone old: q"]);
    expect(notes(review, [question("q", "old", WAITING)])).toEqual(["a", "gone old: q"]);
  });
});
