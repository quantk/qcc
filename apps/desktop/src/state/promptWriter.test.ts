import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Item, Thread, ThreadEvent } from "../api/protocol.gen";
import { helperSteps } from "./promptHelper";
import { PromptWriter, type WriterBase, type WriterCalls } from "./promptWriter";
import { type Timeline, applyEvents, emptyTimeline } from "./timeline";

const agent = { provider: "echo", model: "echo-1", effort: null };
const base: WriterBase = {
  steps: helperSteps([], "en"),
  answers: { find: { selected: ["bugs"], text: "" } },
  current: "Look at it.",
  standard: true,
};

/** The thread of the writer as the daemon would tell of it. */
class Fake {
  threads = 0;
  timeline: Timeline = emptyTimeline;
  thread = {} as Thread;
  seq = 0;
  sent: string[] = [];
  ended: string[] = [];
  calls: WriterCalls = {
    start: vi.fn(async (_agent, text: string) => {
      this.threads += 1;
      this.timeline = emptyTimeline;
      this.seq = 0;
      this.thread = { id: `t${this.threads}`, status: "active", last_turn_status: null, last_turn_at: null, last_seq: 0, hidden: true } as Thread;
      this.ask(text);
      return this.thread;
    }),
    send: vi.fn(async (_thread, text: string) => this.ask(text)),
    end: (thread) => void this.ended.push(thread),
  };

  put(fields: object) {
    this.seq += 1;
    this.timeline = applyEvents(this.timeline, [{ thread_id: this.thread.id, seq: this.seq, ts: this.seq, ...fields } as ThreadEvent]);
    this.thread = { ...this.thread, last_seq: this.seq };
  }

  ask(text: string) {
    this.sent.push(text);
    this.put({ type: "input/submitted", text });
    this.put({ type: "turn/started", turn_id: `turn${this.seq}` });
    this.thread = { ...this.thread, status: "active" };
  }

  say(text: string, status = "completed", error?: string) {
    if (text) this.put({ type: "item/completed", item: { id: `i${this.seq}`, status: "completed", type: "agentMessage", text } as Item });
    this.put({ type: "turn/completed", turn_id: "turn", status, error });
    this.thread = { ...this.thread, status: "idle", last_turn_status: status, last_turn_at: this.seq } as Thread;
  }
}

let fake: Fake;
let writer: PromptWriter;
const look = () => writer.observe(fake.thread, fake.timeline);
const answers = (text: string, status?: string, error?: string) => {
  fake.say(text, status, error);
  look();
  return writer.getState();
};

beforeEach(() => {
  fake = new Fake();
  writer = new PromptWriter(fake.calls);
});

describe("PromptWriter", () => {
  it("starts nothing by itself, and gives the prompt it was written", async () => {
    expect(fake.sent).toEqual([]);
    await writer.write(agent, base);
    look();
    expect(writer.getState()).toMatchObject({ phase: { kind: "working" }, thread: "t1", text: null });
    expect(answers("<prompt>Look for bugs.</prompt>")).toMatchObject({ phase: { kind: "idle" }, text: "Look for bugs." });
  });

  it("goes on in the same conversation after a question", async () => {
    await writer.write(agent, base);
    expect(answers("<question>Which?\n- A\n- B</question>").phase).toMatchObject({ kind: "question", question: { question: "Which?" } });
    await writer.answer({ question: "Which?", answer: "A" });
    expect(fake.calls.start).toHaveBeenCalledTimes(1);
    expect(fake.sent[1]).toContain("> A");
    look();
    expect(writer.getState().phase.kind).toBe("working");
    expect(answers("<prompt>A it is.</prompt>").text).toBe("A it is.");
  });

  it("does not take the turn before for the answer", async () => {
    await writer.write(agent, base);
    answers("<question>Which?</question>");
    const { thread, timeline } = fake;
    await writer.answer({ question: "Which?", answer: "A" });
    writer.observe(thread, timeline);
    expect(writer.getState().phase.kind).toBe("working");
  });

  it("takes no third question", async () => {
    await writer.write(agent, base);
    for (const answer of ["A", "B"]) {
      expect(answers("<question>Which?</question>").phase.kind).toBe("question");
      await writer.answer({ question: "Which?", answer });
    }
    expect(answers("<question>Which?</question>").phase).toMatchObject({ kind: "failed", said: "<question>Which?</question>" });
  });

  it("redoes the text as the user edited it, and keeps it if that fails", async () => {
    await writer.write(agent, base);
    answers("<prompt>First.</prompt>");
    writer.edit("Edited.");
    await writer.redo(agent, base, "shorter");
    expect(fake.sent[1]).toContain("> Edited.");
    expect(answers("Sure!")).toMatchObject({ phase: { kind: "failed", said: "Sure!" }, text: "Edited." });
    await writer.retry(agent);
    expect(fake.ended).toEqual(["t1"]);
    expect(fake.sent[2]).toContain("> shorter");
    expect(answers("<prompt>Ed.</prompt>")).toMatchObject({ phase: { kind: "idle" }, text: "Ed." });
  });

  it("begins anew where the conversation is gone or the agent is another", async () => {
    await writer.write(agent, base);
    answers("<prompt>First.</prompt>");
    vi.mocked(fake.calls.send).mockRejectedValueOnce(new Error("gone"));
    await writer.redo(agent, base, "shorter");
    expect(writer.getState().thread).toBe("t2");
    expect(fake.sent.at(-1)).toContain("The answers of the user");
    answers("<prompt>Second.</prompt>");
    await writer.redo({ ...agent, model: "echo-2" }, base, "longer");
    expect(writer.getState().thread).toBe("t3");
    expect(fake.ended).toEqual(["t1", "t2"]);
  });

  it("says why there is no prompt, and tries again with the same answers", async () => {
    vi.mocked(fake.calls.start).mockRejectedValueOnce(new Error("no such program"));
    await writer.write(agent, base);
    expect(writer.getState().phase).toEqual({ kind: "failed", why: "no such program", said: undefined });
    await writer.retry(agent);
    expect(fake.sent[0]).toContain("bugs and lost data");
    expect(answers("", "failed", "boom").phase).toMatchObject({ kind: "failed", why: "boom" });
    await writer.retry(agent);
    expect(answers("").phase).toMatchObject({ kind: "failed", why: "The agent said nothing." });
    await writer.retry(agent);
    expect(answers("half", "interrupted").phase.kind).toBe("failed");
    await writer.retry(agent);
    fake.thread = { ...fake.thread, archived: true };
    look();
    expect(writer.getState().phase.kind).toBe("failed");
  });

  it("ends its thread when stopped, also one that was only being started", async () => {
    await writer.write(agent, base);
    writer.stop();
    expect(fake.ended).toEqual(["t1"]);
    expect(writer.getState()).toMatchObject({ phase: { kind: "idle" }, thread: null });
    const starting = writer.write(agent, base);
    writer.stop();
    await starting;
    expect(fake.ended).toEqual(["t1", "t2"]);
    expect(answers("<prompt>Late.</prompt>").text).toBeNull();
  });
});
