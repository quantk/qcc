import { describe, expect, it } from "vitest";

import type { Item, Thread, ThreadEvent } from "../api/protocol.gen";
import {
  exchangesOf,
  fileQuestions,
  questionState,
  questionsOf,
  workLine,
  writersOf,
} from "./reviewQuestions";
import { applyEvents, emptyTimeline } from "./timeline";

function thread(id: string, fields: Partial<Thread> = {}): Thread {
  return {
    id,
    provider: "echo",
    cwd: "/work",
    status: "idle",
    created_at: 1,
    updated_at: 1,
    last_seq: 1,
    parent: "review",
    hidden: true,
    question: { head: "abc" },
    last_turn_status: "completed",
    ...fields,
  } as Thread;
}

describe("questionsOf", () => {
  it("lists the questions of one review that are not deleted, oldest first", () => {
    const all = [
      thread("b", { created_at: 2 }),
      thread("a", { created_at: 1 }),
      thread("gone", { archived: true }),
      thread("child", { question: null }),
      thread("other", { parent: "another" }),
    ];
    const threads = Object.fromEntries(all.map((one) => [one.id, one]));
    expect(questionsOf(threads, "review").map((one) => one.id)).toEqual(["a", "b"]);
  });

  it("leaves out the agents that write comments, which are told of while they are at it", () => {
    const comment = (id: string, fields: object) => ({ id, wanted: true, state: { kind: "draft" }, writer: `w${id}`, ...fields });
    const comments = [
      comment("1", { writing: { since: 1 } }),
      comment("2", {}),
      comment("3", { writing: { since: 1 }, problem: { kind: "unwritten", message: "" } }),
      comment("4", { writing: { since: 1 } }),
    ];
    const review = thread("review", { parent: null, question: null, review_comments: comments as never });
    const writers = ["w1", "w2", "w3"].map((id) => thread(id, { question: { head: "abc", comment: id.slice(1) } }));
    const threads = Object.fromEntries([review, thread("a"), ...writers].map((one) => [one.id, one]));
    expect(questionsOf(threads, "review").map((one) => one.id)).toEqual(["a"]);
    expect(writersOf(threads, review).map((one) => one.id)).toEqual(["w1"]);
  });

  it("keeps those of an archived review, but for the deleted ones", () => {
    const all = [
      thread("review", { parent: null, question: null, archived: true }),
      thread("a", { archived: true }),
      thread("gone", { archived: true, question: { head: "abc", deleted: true } }),
    ];
    expect(questionsOf(Object.fromEntries(all.map((one) => [one.id, one])), "review").map((one) => one.id)).toEqual(["a"]);
  });
});

describe("questionState", () => {
  it("tells what a question is at", () => {
    const state = (fields: Partial<Thread>) => questionState(thread("q", fields));
    expect(state({ status: "active" })).toBe("working");
    expect(state({ last_turn_status: null })).toBe("working");
    expect(state({ status: "active", pending_interactions: [{} as never] })).toBe("waiting");
    expect(state({ last_turn_status: "failed", pending_resume: { at: 1, window: "5h" } as never })).toBe("limited");
    expect(state({ last_turn_status: "failed" })).toBe("failed");
    expect(state({ status: "failed", last_turn_status: null })).toBe("failed");
    expect(state({ last_turn_status: "interrupted" })).toBe("stopped");
    expect(state({})).toBe("answered");
    expect(state({ question: { head: "abc", done: true } })).toBe("done");
    expect(state({ question: { head: "abc", done: true }, status: "active" })).toBe("working");
    expect(state({ question: { head: "abc", done: true }, last_turn_status: "failed" })).toBe("done");
  });

  it("marks a file by the question that needs the user most", () => {
    const about = (path: string) => ({ head: "abc", place: { path, lines: [] } });
    const files = fileQuestions([
      thread("1", { question: about("a.rs") }),
      thread("2", { question: about("a.rs"), last_turn_status: "failed" }),
      thread("3", { question: { ...about("b.rs"), done: true } }),
      thread("4"),
    ]);
    expect([...files].map(([path, { count, state, first }]) => [path, count, state, first.id])).toEqual([
      ["a.rs", 2, "failed", "2"],
      ["b.rs", 1, "done", "3"],
    ]);
  });
});

let seq = 0;
const event = (fields: object): ThreadEvent => ({ thread_id: "q", seq: ++seq, ts: seq, ...fields }) as ThreadEvent;
const asked = (text: string) => event({ type: "input/submitted", text });
const done = (id: string, item: object) =>
  event({ type: "item/completed", item: { id, status: "completed", ...item } as Item });
const said = (id: string, text: string) => done(id, { type: "agentMessage", text });
const started = () => event({ type: "turn/started", turn_id: "t" });
const ended = (status = "completed", error?: string) => event({ type: "turn/completed", turn_id: "t", status, error });

const exchanges = (...events: ThreadEvent[]) =>
  exchangesOf(applyEvents(emptyTimeline, events.map((one, at) => ({ ...one, seq: at + 1 }))));

describe("exchangesOf", () => {
  it("takes what was said last for the answer and the rest for the way to it", () => {
    const [first] = exchanges(
      asked("why?"),
      started(),
      said("1", "Let me look."),
      done("2", { type: "fileRead", path: "/work/a.rs" }),
      said("3", "Because."),
      said("4", "That is all."),
      ended(),
    );
    expect(first).toMatchObject({ asked: "why?", answer: "Because.\n\nThat is all." });
    expect(first!.steps.map(({ item }) => item.id)).toEqual(["1", "2"]);
  });

  it("holds back what was said before a step while the agent works", () => {
    const events = [asked("why?"), started(), said("1", "Let me look."), done("2", { type: "search", query: "x" })];
    expect(exchanges(...events)[0]!.answer).toBe("");
    expect(exchanges(...events, ended("interrupted"))[0]!.answer).toBe("Let me look.");
  });

  it("keeps an error with the question it is about, and a queued one last", () => {
    const [first, second, queued] = exchanges(
      asked("why?"),
      started(),
      ended("failed", "no quota"),
      asked("again?"),
      event({ type: "input/queued", queue_id: "q1", text: "and then?" }),
      started(),
      said("1", "Yes."),
    );
    expect(first).toMatchObject({ error: "no quota", answer: "" });
    expect(second).toMatchObject({ asked: "again?", answer: "Yes." });
    expect(second!.error).toBeUndefined();
    expect(queued).toMatchObject({ asked: "and then?", queueId: "q1" });
  });

  it("lists only the requests that wait for the user", () => {
    const request = { type: "approval", title: "Run?", options: [] };
    const wait = [asked("x"), started(), event({ type: "interaction/requested", interaction_id: "i", request })];
    expect(exchanges(...wait)[0]!.requests.map(({ id }) => id)).toEqual(["i"]);
    const over = event({ type: "interaction/resolved", interaction_id: "i", resolution: { type: "cancelled" } });
    expect(exchanges(...wait, over)[0]!.requests).toEqual([]);
  });
});

describe("the way to an answer", () => {
  const steps = (...items: object[]) =>
    exchanges(asked("x"), started(), ...items.map((item, at) => done(String(at), item)))[0]!.steps;
  const read = (path: string) => ({ type: "fileRead", path: `/work/${path}` });

  it("names the files being read, and what else the agent does", () => {
    expect(workLine(steps(), "/work")).toBe("");
    expect(workLine(steps({ type: "command", command: "ls" }, read("a.rs"), read("a.rs"), read("b.rs")), "/work")).toBe(
      "Reading a.rs, b.rs",
    );
    expect(workLine(steps(...["a", "b", "c", "d"].map(read)), "/work")).toBe("Reading b, c, d and 1 more");
    expect(workLine(steps(read("a.rs"), { type: "command", command: "git log" }), "/work")).toBe("Running git log");
  });
});
