import { describe, expect, it } from "vitest";

import type { ChangedFile, CodePlace, KeptDiscussion, ReviewComment, Thread } from "../api/protocol.gen";
import { type ChangesState, EMPTY } from "./changes";
import type { Standing } from "./questionPlaces";
import { reviewNow } from "./renames";
import { commentMark, commentsBlocked, destinationOf, hasLinkTo, isBlank, isDecided, isOnMind, linkLabel, linkNote, needsUser, sentText, wentTo, writeBlocked, writingState } from "./reviewComments";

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
      whole: { what: "!3 as a whole", why: "the file is no longer in the change" },
    });
    const named = comment({ text: "In a.rs it breaks." });
    expect(to(lead, { outside: true, comment: named }).note).toBe("Goes to !3 as a whole: !3 does not change this file");
    const refused = comment({ problem: { kind: "misplaced", message: "" } });
    expect(to({ at: "lines", range: { from: 0, to: 0 }, lines: place.lines }, { comment: refused }).target).toEqual({ kind: "change" });
  });

  it("knows the lines it is apart from, to be linked to, by the numbers of their commit", () => {
    const lead: Standing = { at: "lead", outdated: false };
    const out = to(lead, { outside: true, commit: "abc" });
    expect(out.lines).toEqual({ path: "src/a.rs", commit: "abc", first: 4, last: 5 });
    expect(linkNote(out)).toBe("goes at the end: !3 does not change this file, so the comment is on !3 as a whole");
    expect(to(lead, { outside: true, commit: "abc", comment: comment({ unlinked: true }) }).unlinked).toBe(true);
    expect(to({ at: "head", why: "outdated" }, { commit: "abc" }).lines).toEqual(out.lines);
    // Nothing to lead to: under its lines, about none, about lines that are gone, of an unknown commit.
    expect(to({ at: "lines", range: { from: 0, to: 0 }, lines: place.lines }, { commit: "abc" }).lines).toBeUndefined();
    const removed = { ...place, lines: [{ old: 3, text: "x" }] };
    const own = comment({ subject: { kind: "own", head: "abc", place: removed } });
    expect(to(lead, { outside: true, commit: "abc", place: removed, comment: own }).lines).toBeUndefined();
    expect(to(lead, { outside: true }).lines).toBeUndefined();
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

describe("the link to the lines", () => {
  const lines = { path: "src/http/server.ts", commit: "abc", first: 28, last: 38 };
  const url = "https://git.example/a/b/-/blob/abc/src/http/server.ts?plain=1#L28-38";

  it("is named by the lines", () => {
    expect([linkLabel(lines), linkLabel({ ...lines, last: 28 })]).toEqual(["src/http/server.ts:28–38", "src/http/server.ts:28"]);
  });

  it("is not added to a text that has one to that place", () => {
    const has = (text: string) => hasLinkTo(text, lines, url);
    expect(has(`See [there](${url}).`)).toBe(true);
    expect(has("See https://git.example/a/b/-/blob/main/src/http/server.ts#L30")).toBe(true);
    expect(has("See https://git.example/a/b/-/blob/main/src/http/server.ts#L30-L31, please")).toBe(true);
    expect(has("See https://git.example/a/b/-/blob/main/src/http/server.ts#L3")).toBe(false);
    expect(has("See https://git.example/a/b/-/blob/main/src/http/server.ts")).toBe(false);
    expect(has("See https://git.example/a/b/-/blob/main/src/http/client.ts#L30")).toBe(false);
    expect(has("See https://elsewhere.example/src/http/server.ts#L30")).toBe(false);
    expect(has("In src/http/server.ts:28")).toBe(false);
  });

  it("stands at the end of what was sent, which says where it went", () => {
    expect(sentText(comment({ link: "[a](b)" }))).toBe("Said.\n\n[a](b)");
    expect(sentText(comment())).toBe("Said.");
    expect(wentTo(comment(), "!3")).toBeNull();
    expect(wentTo(comment(SENT), "!3")).toBe("On !3 as a whole: it could not stand under its lines");
    const outside = comment({ ...SENT, subject: { kind: "finding", finding: { place, outside: true } as never } });
    expect(wentTo(outside, "!3")).toBe("On !3 as a whole: !3 does not change a.rs");
    const own = comment({ ...SENT, subject: { kind: "own", head: "abc" } });
    expect(wentTo(own, "!3")).toBe("On !3 as a whole");
    const onFile = comment({ state: { ...SENT.state, target: { kind: "file", path: "src/a.rs" } } });
    expect(wentTo(onFile, "!3")).toMatch(/^On a.rs as a whole/);
  });
});

describe("the mark of a comment", () => {
  const NOTHING = { drafts: [], sent: [] };
  const mark = (thread: Partial<Parameters<typeof commentMark>[0]>, never?: string) => commentMark({ ...NOTHING, ...thread }, "GitLab", never);

  it("leads to the field whatever the agent does", () => {
    expect(mark({})).toEqual({ label: "Comment to the author", chosen: false });
    expect(mark({ drafts: [comment({ text: "" })] })).toMatchObject({ chosen: true });
  });

  it("begins no other one while one is on its way or there", () => {
    expect(mark({ drafts: [comment(UNSURE)] })).toMatchObject({ chosen: true, blocked: expect.any(String) });
    expect(mark({ sent: [comment(SENT)] })).toMatchObject({ chosen: false, blocked: expect.any(String) });
  });

  it("cannot be begun where nobody takes it, but what was begun can be got at", () => {
    const never = "!3 is merged";
    expect(mark({}, never).blocked).toBe(never);
    expect(mark({ drafts: [comment()] }, never).blocked).toBeUndefined();
  });

  it("begins one answer after another where there is a discussion, if the code host takes them", () => {
    const discussion = (may_reply: boolean) => ({ discussion: { id: "d", notes: [], may_reply, may_resolve: true } }) as KeptDiscussion;
    expect(mark({ discussion: discussion(true), sent: [comment(SENT)] })).toEqual({ label: "Reply in GitLab", chosen: false });
    expect(mark({ discussion: discussion(false) }).blocked).toMatch(/^GitLab/);
  });

  it("the agent writes one from nothing only once it has said what it goes by", () => {
    expect([null, "answered", "failed"].map((talk) => writeBlocked(talk as never))).toEqual([undefined, undefined, undefined]);
    for (const talk of ["working", "waiting", "limited"] as const) expect(writeBlocked(talk)).toMatch(/^The agent/);
  });

  it("is of no use without a text or an agent at it", () => {
    expect([comment({ text: "" }), comment({ text: undefined })].every(isBlank)).toBe(true);
    expect([comment(), comment({ text: "", writing: { since: 1 } }), comment({ text: "", ...UNSURE })].some(isBlank)).toBe(false);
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
