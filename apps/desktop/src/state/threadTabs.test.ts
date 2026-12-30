import { describe, expect, it } from "vitest";

import type { KeptDiscussion, ReviewComment, Thread } from "../api/protocol.gen";
import { tabFor } from "./threadTabs";

type Given = Parameters<typeof tabFor>[0];

const QUIET = { host: false, agent: false };
const nothing: Given = { newsIn: QUIET, questions: [], drafts: [], sent: [] };
const asked = (at: number, fields: Partial<Thread> = {}) => [{ id: "q", created_at: at, status: "idle", last_turn_status: "completed", last_turn_at: at, question: {}, ...fields } as Thread];
const said = (at: number) => ({ discussion: { id: "d", notes: [{ id: "n", author: "mara", mine: false, text: "Hi", at, url: "" }] } }) as unknown as KeptDiscussion;
const draft = { id: "c", state: { kind: "draft" }, text: "Said." } as ReviewComment;

describe("the part a card opens with", () => {
  it("is where something is new, and of both what others wrote", () => {
    const both = { discussion: said(5), questions: asked(9) };
    expect(tabFor({ ...nothing, ...both, newsIn: { host: true, agent: false } })).toBe("host");
    expect(tabFor({ ...nothing, ...both, newsIn: { host: true, agent: true } })).toBe("host");
    expect(tabFor({ ...nothing, discussion: said(10), questions: asked(9), drafts: [draft], newsIn: { host: false, agent: true } })).toBe("agent");
  });

  it("is where the agent waits for an answer", () => {
    const waiting = asked(1, { status: "active", pending_interactions: [{} as never] });
    expect(tabFor({ ...nothing, discussion: said(5), questions: waiting, drafts: [draft] })).toBe("agent");
  });

  it("is where the user has begun to write to the author", () => {
    expect(tabFor({ ...nothing, questions: asked(9), drafts: [draft] })).toBe("host");
    expect(tabFor({ ...nothing, questions: asked(9) }, true)).toBe("host");
  });

  it("is the agent while nothing is on the code host", () => {
    expect(tabFor(nothing)).toBe("agent");
    expect(tabFor({ ...nothing, questions: asked(9) })).toBe("agent");
  });

  it("is where it was last spoken otherwise", () => {
    expect(tabFor({ ...nothing, discussion: said(5), questions: asked(9) })).toBe("agent");
    expect(tabFor({ ...nothing, discussion: said(10), questions: asked(9) })).toBe("host");
    expect(tabFor({ ...nothing, discussion: said(10) })).toBe("host");
  });
});
