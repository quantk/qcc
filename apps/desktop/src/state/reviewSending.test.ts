import { describe, expect, it } from "vitest";

import type { ReviewComment, ReviewSubmission, Thread } from "../api/protocol.gen";
import { isPast, outgoing, sendLabel, sendingNews, targetLabel, unsaidLine } from "./reviewSending";
import { reviewThreads } from "./reviewThreads";

const comment = (id: string, fields: Partial<ReviewComment> = {}): ReviewComment => ({
  id,
  subject: { kind: "finding", finding: { id, title: id, severity: "low" } as never },
  wanted: true,
  text: "Said.",
  state: { kind: "draft" },
  ...fields,
});
const out = { at: 1, target: { kind: "change" } as const };
const SENT = { state: { kind: "sent", ...out, posted: { id: "1", url: "https://x" } } } as const;
const UNSURE = { state: { kind: "unsure", ...out, message: "" } } as const;

describe("the comments that go", () => {
  it("are the wanted drafts with a text that no agent is at", () => {
    const writing = { since: 1 };
    const comments = [
      comment("a"),
      comment("aside", { wanted: false }),
      comment("sent", SENT),
      comment("writing", { writing, text: "Before" }),
      comment("empty", { text: "", writing, problem: { kind: "unwritten", message: "" } }),
      comment("kept", { writing, problem: { kind: "unwritten", message: "" } }),
      comment("refused", { problem: { kind: "unsent", message: "" } }),
    ];
    const { ready, unwritten } = outgoing({ review_comments: comments }, {});
    expect(ready.map(({ id }) => id)).toEqual(["a", "kept", "refused"]);
    expect(unwritten.map(({ id }) => id)).toEqual(["writing", "empty"]);
  });

  it("are counted by the button, with the approval", () => {
    expect(sendLabel(1, false)).toBe("Send 1 comment");
    expect(sendLabel(3, true)).toBe("Send 3 comments and approve");
  });

  it("name their lines as they are now, and as they were if they are gone", () => {
    const lines = (first: object, last: object) => ({ kind: "lines", path: "a.ts", first, last }) as const;
    expect(targetLabel(lines({ new: 4 }, { new: 4 }), "!3")).toBe("a.ts:4");
    expect(targetLabel(lines({ old: 3 }, { old: 9, new: 7 }), "!3")).toBe("a.ts:3-7");
    expect(targetLabel({ kind: "change" }, "!3")).toBe("!3 as a whole");
    expect(targetLabel({ kind: "discussion", discussion: "d" }, "!3", "tomas")).toBe("Reply to tomas");
  });
});

describe("the threads without a word", () => {
  const findings = ["a", "b", "c", "d"].map((id) => ({ id, title: id, severity: "low" }));
  const said = (dismissed: string[], prereview = true) => {
    const review = {
      prereview: prereview ? { report: { findings }, dismissed: dismissed.map((id) => ({ id })) } : null,
      review_comments: prereview ? [comment("a")] : [],
    } as unknown as Thread;
    return unsaidLine(review, reviewThreads({ review, questions: [], kept: {} }));
  };

  it("wait for one unless they are skipped", () => {
    expect(said([])).toBe("3 threads wait for your word");
    expect(said(["b", "c"])).toBe("1 thread waits for your word, 2 findings skipped");
    expect(said(["b", "c", "d"])).toBe("3 findings skipped");
    expect(said([], false)).toBeNull();
  });
});

describe("what came of sending", () => {
  const news = (state: ReviewSubmission["state"], comments: ReviewComment[], approve = false, approved = false) =>
    sendingNews(
      { review_submission: { at: 1, comments: comments.map(({ id }) => id), approve, state }, review_comments: comments } as Thread,
      { label: "!3", service: "GitLab" },
      approved,
    ).map(({ text, update }) => (update ? `${text} [update]` : text));

  it("is no news when all of it was done", () => {
    expect(news({ kind: "sending" }, [comment("a")])).toEqual([]);
    expect(news({ kind: "done", approval: { kind: "done" } }, [comment("a", SENT)], true)).toEqual([]);
  });

  it("tells what is left and that nothing was approved", () => {
    expect(news({ kind: "done" }, [comment("a", SENT), comment("b"), comment("c")], true)).toEqual([
      "1 of 3 comments was sent. The other 2 are still drafts.",
      "!3 is not approved: that waits until every comment has arrived.",
    ]);
    expect(news({ kind: "done", begun_left: 1 }, [comment("a"), comment("b")])).toEqual([
      "No comment was sent: they are all still drafts.",
      "1 draft from the GitLab site stayed there.",
    ]);
    expect(news({ kind: "done" }, [comment("a", UNSURE)])).toEqual([
      "A comment may not have arrived. qcc looks for it in !3 and does not send it twice.",
    ]);
  });

  it("is past once all of it arrived and there is more to send", () => {
    const past = (tried: ReviewComment[], ready: ReviewComment[], state: ReviewSubmission["state"] = { kind: "done" }) =>
      isPast({ review_submission: { at: 1, comments: tried.map(({ id }) => id), state }, review_comments: [...tried, ...ready] } as Thread, ready);
    expect(past([comment("a", SENT)], [comment("b")])).toBe(true);
    expect(past([comment("a", SENT)], [])).toBe(false);
    expect(past([comment("a", UNSURE)], [comment("b")])).toBe(false);
    expect(past([comment("a", SENT)], [comment("b")], { kind: "sending" })).toBe(false);
  });

  it("tells the comments from the approval", () => {
    const sent = [comment("a", SENT)];
    expect(news({ kind: "done", approval: { kind: "behind" } }, sent, true)).toEqual([
      "The comment was sent, but !3 is not approved: it has newer commits than the one you looked at. [update]",
    ]);
    expect(news({ kind: "done", approval: { kind: "refused", message: "no" } }, sent, true)).toEqual(["The comment was sent, but !3 is not approved: no"]);
    expect(news({ kind: "done", approval: { kind: "refused", message: "no" } }, sent, true, true)).toEqual([]);
  });

  it("is why nothing was sent", () => {
    const problem = { kind: "behind", message: "Newer commits." } as const;
    expect(news({ kind: "stopped", problem }, [comment("a")], true)).toEqual(["Newer commits. [update]"]);
  });
});
