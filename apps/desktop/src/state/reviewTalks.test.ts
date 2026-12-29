import { describe, expect, it } from "vitest";

import type { Thread } from "../api/protocol.gen";
import { isLive, talkState, toClose } from "./reviewTalks";

const ANSWERED = { status: "idle", last_turn_status: "completed" } as const;
const WORKING = { status: "active" } as const;
const WAITING: Partial<Thread> = { status: "active", pending_interactions: [{} as never] };
const FAILED = { status: "idle", last_turn_status: "failed" } as const;
const LIMITED = { ...FAILED, pending_resume: { at: 1, window: "5h" } } as const;

const question = (id: string, how: Partial<Thread> = ANSWERED, done = false): Thread => ({ id, ...how, question: { head: "abc", done } }) as Thread;

describe("a conversation about a thread", () => {
  it("stands as the question that needs the user most", () => {
    expect(talkState([])).toBeNull();
    const [done, answered, working] = [question("1", ANSWERED, true), question("2"), question("3", WORKING)];
    expect(talkState([done])).toBe("done");
    expect(talkState([done, answered])).toBe("answered");
    expect(talkState([working, answered])).toBe("working");
    expect(talkState([working, question("4", WAITING), question("5", FAILED)])).toBe("waiting");
  });

  it("goes on while the agent is at it, or will be", () => {
    expect([WORKING, WAITING, LIMITED, ANSWERED, FAILED].map((how) => isLive(talkState([question("q", how)])))).toEqual([true, true, true, false, false]);
  });

  it("is closed where the agent is through, and opened again whole", () => {
    const all = [
      question("answered"),
      question("failed", FAILED),
      question("done", ANSWERED, true),
      question("working", WORKING),
      question("waiting", WAITING),
      question("limited", LIMITED),
    ];
    expect(toClose(all, true).map(({ id }) => id)).toEqual(["answered", "failed"]);
    expect(toClose(all, false).map(({ id }) => id)).toEqual(["done"]);
  });
});
