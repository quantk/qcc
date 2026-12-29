import { describe, expect, it } from "vitest";

import type { ChangedFile, CodePlace, KeptDiscussion, ReviewComment, Thread } from "../api/protocol.gen";
import { type ChangesState, EMPTY } from "./changes";
import type { Standing } from "./questionPlaces";
import { reviewNow } from "./renames";
import { commentMark, commentsBlocked, destinationOf, isDecided, isOnMind, needsUser, writingState } from "./reviewComments";

const place: CodePlace = { path: "src/a.rs", lines: [{ old: 3, new: 4, text: "x" }, { new: 5, text: "y" }] };

const comment = (fields: Partial<ReviewComment> = {}): ReviewComment => ({
  id: "c1",
  subject: { kind: "finding", finding: { id: "f", title: "f", severity: "low", place } as never },
  wanted: true,
  text: "Said.",
  state: { kind: "draft" },
  ...fields,
});
const posted = { at: 1, target: { kind: "change" } as const };
const SENT = { state: { kind: "sent", ...posted, posted: { id: "1", url: "https://x" } } } as const;
const UNSURE = { state: { kind: "unsure", ...posted, message: "" } } as const;

describe("where a comment goes", () => {
  const files: ChangedFile[] = [
    { path: "src/a.rs", kind: "modified", additions: 1, deletions: 1 },
    { path: "src/new.rs", old_path: "src/old.rs", kind: "modified", additions: 0, deletions: 0 },
  ];
  const state: ChangesState = { ...EMPTY, changes: { files } as ChangesState["changes"] };
  const to = (standing: Standing, fields: Partial<Parameters<typeof destinationOf>[0]> = {}) =>
    destinationOf({ label: "!3", state, place, outside: false, standing, fresh: true, comment: comment(), ...fields });

  it("is the lines it is about, by the numbers they have now", () => {
    const lines = [{ old: 13, text: "x" }, { old: 14, new: 15, text: "y" }, { new: 16, text: "z" }];
    expect(to({ at: "lines", range: { from: 0, to: 2 }, lines })).toEqual({
      target: { kind: "lines", path: "src/a.rs", first: { old: 13 }, last: { new: 16 } },
    });
    expect(to({ at: "head", why: "cut" }).target).toEqual({ kind: "lines", path: "src/a.rs", first: { old: 3, new: 4 }, last: { new: 5 } });
  });

  it("is the file, by both its paths, when it has no such lines, and says so", () => {
    const moved = to({ at: "head", why: "moved" }, { place: { ...place, path: "src/old.rs" } });
    expect(moved.target).toEqual({ kind: "file", path: "src/new.rs", old_path: "src/old.rs" });
    expect(moved.note).toBe("Goes to the file as a whole: the change only moves it");
    expect(to({ at: "head", why: "outdated" }).target).toEqual({ kind: "file", path: "src/a.rs" });
    expect(to({ at: "head", why: "cut" }, { fresh: false }).target).toMatchObject({ kind: "file" });
    expect(to({ at: "lead", outdated: true }).target).toMatchObject({ kind: "file" });
  });

  it("is the change where there is no such file, and tells when the text does not name it", () => {
    const lead: Standing = { at: "lead", outdated: false };
    expect(to(lead, { place: null })).toEqual({ target: { kind: "change" }, note: "Goes to !3 as a whole" });
    const gone = to(lead, { place: { ...place, path: "src/gone.rs" } });
    expect(gone).toEqual({
      target: { kind: "change" },
      note: "Goes to !3 as a whole: the file is no longer in the change, and the text does not name src/gone.rs",
    });
    const named = comment({ text: "In a.rs it breaks." });
    expect(to(lead, { outside: true, comment: named }).note).toBe("Goes to !3 as a whole: the change leaves this file alone");
    const refused = comment({ problem: { kind: "misplaced", message: "" } });
    expect(to({ at: "lines", range: { from: 0, to: 0 }, lines: place.lines }, { comment: refused }).target).toEqual({ kind: "change" });
  });

  it("is the discussion an answer is for, wherever that stands", () => {
    const answer = comment({ subject: { kind: "discussion", discussion: "d1" } });
    for (const standing of [{ at: "unread" }, { at: "lead", outdated: true }] as const) {
      expect(to(standing, { comment: answer })).toEqual({ target: { kind: "discussion", discussion: "d1" } });
    }
  });

  it("is the same for a comment the user began, which names no other place", () => {
    const own = comment({ subject: { kind: "own", head: "abc", place } });
    const lines = [{ old: 13, text: "x" }];
    expect(to({ at: "lines", range: { from: 0, to: 0 }, lines }, { comment: own }).target).toEqual({ kind: "lines", path: "src/a.rs", first: { old: 13 }, last: { old: 13 } });
    expect(to({ at: "head", why: "outdated" }, { comment: own }).target).toEqual({ kind: "file", path: "src/a.rs" });
    expect(to({ at: "lead", outdated: false }, { comment: comment({ subject: { kind: "own", head: "abc" } }), place: null }).target).toEqual({ kind: "change" });
  });

  it("is not known while the lines are looked for", () => {
    for (const standing of [{ at: "unread" }, { at: "folded" }] as const) expect(to(standing).target).toBeNull();
    expect(to({ at: "unread" }, { state: EMPTY }).target).toBeNull();
  });

  it("follows a file the change moves", () => {
    const review = { review_comments: [comment({ subject: { kind: "question", thread: "q", place: { ...place, path: "src/old.rs" } } }), comment()] } as Thread;
    const now = reviewNow(files, review).review_comments!;
    expect(now[0]!.subject).toMatchObject({ place: { path: "src/new.rs", old_path: "src/old.rs" } });
    expect(now[1]).toBe(review.review_comments![1]);
    expect(reviewNow([files[0]!], review)).toBe(review);
  });
});

describe("a comment", () => {
  it("decides on what it is about while it is wanted, and for good once it left", () => {
    expect([undefined, comment({ wanted: false }), comment(), comment(UNSURE), comment({ ...SENT, wanted: false })].map(isDecided)).toEqual([
      false,
      false,
      true,
      true,
      true,
    ]);
    expect([comment(), comment(UNSURE), comment(SENT)].map(isOnMind)).toEqual([true, true, false]);
  });

  it("is written while its agent is at it, and can be tried again when nothing came of it", () => {
    const writer = (fields: Partial<Thread>) => ({ id: "w", status: "idle", last_turn_status: "completed", question: {}, ...fields }) as Thread;
    const writing = comment({ writing: { since: 1 } });
    expect(writingState(comment(), writer({ status: "active" }))).toBeNull();
    expect(writingState(writing, undefined)).toBe("working");
    expect(writingState(writing, writer({}))).toBe("working");
    expect(writingState(writing, writer({ status: "active", pending_interactions: [{} as never] }))).toBe("waiting");
    expect(writingState(writing, writer({ last_turn_status: "failed", pending_resume: { at: 1 } as never }))).toBe("limited");
    expect(writingState(writing, writer({ last_turn_status: "failed" }))).toBe("failed");
    expect(writingState({ ...writing, problem: { kind: "unwritten", message: "" } }, undefined)).toBe("failed");
  });

  it("keeps its card unfolded while there is something to see to", () => {
    expect([comment(), comment(SENT), undefined, comment({ wanted: false, writing: { since: 1 } })].some(needsUser)).toBe(false);
    for (const fields of [{ writing: { since: 1 } }, UNSURE, { problem: { kind: "behind", message: "" } as const }]) expect(needsUser(comment(fields))).toBe(true);
  });
});

describe("the mark of a comment", () => {
  const NOTHING = { drafts: [], sent: [] };
  const mark = (thread: Partial<Parameters<typeof commentMark>[0]>, known?: ReviewComment, talk: Parameters<typeof commentMark>[3] = null) =>
    commentMark({ ...NOTHING, ...thread }, "GitLab", known, talk);

  it("waits for the answer it is written by, unless there is a text", () => {
    expect(mark({})).toEqual({ label: "Comment to the author", chosen: false });
    expect(mark({}, undefined, "answered").blocked).toBeUndefined();
    for (const talk of ["working", "waiting", "limited"] as const) {
      expect(mark({}, undefined, talk).blocked).toMatch(/^The agent/);
      expect(mark({}, comment({ wanted: false }), talk).blocked).toBeUndefined();
      expect(mark({ drafts: [comment({ text: "" })] }, undefined, talk)).toMatchObject({ chosen: true });
    }
  });

  it("cannot be taken back once it left", () => {
    expect(mark({ drafts: [comment(UNSURE)] })).toMatchObject({ chosen: true, blocked: expect.any(String) });
    expect(mark({ sent: [comment(SENT)] })).toMatchObject({ chosen: false, blocked: expect.any(String) });
  });

  it("cannot be begun where nobody takes it, but what was begun can be put aside", () => {
    const never = "!3 is merged";
    const blocked = (thread: Partial<Parameters<typeof commentMark>[0]>) => commentMark({ ...NOTHING, ...thread }, "GitLab", undefined, null, never).blocked;
    expect(blocked({})).toBe(never);
    expect(blocked({ drafts: [comment()] })).toBeUndefined();
  });

  it("begins one answer after another where there is a discussion, if the code host takes them", () => {
    const discussion = (may_reply: boolean) => ({ discussion: { id: "d", notes: [], may_reply, may_resolve: true } }) as KeptDiscussion;
    expect(mark({ discussion: discussion(true), sent: [comment(SENT)] }, undefined, "working")).toEqual({ label: "Reply in GitLab", chosen: false });
    expect(mark({ discussion: discussion(false) }).blocked).toMatch(/^GitLab/);
  });
});

describe("the author of a change", () => {
  const blocked = (fields: Partial<Parameters<typeof commentsBlocked>[0]> = {}) =>
    commentsBlocked({ label: "!3", service: "GitLab", source: true, state: "open", kept: {}, ...fields });

  it("can be written to while the change is open and the code host takes it", () => {
    expect([blocked(), blocked({ state: undefined })]).toEqual([undefined, undefined]);
    expect(blocked({ source: false })).toMatch(/^The plugin for GitLab/);
    expect(blocked({ state: "merged" })).toMatch(/^!3 is merged/);
    expect(blocked({ kept: { comments_blocked: "The token only reads" } })).toBe("The token only reads");
  });
});
