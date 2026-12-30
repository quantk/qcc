import { describe, expect, it } from "vitest";

import type {
  DiscussionNote,
  Finding,
  KeptDiscussion,
  KeptDiscussions,
  ReviewComment,
  CommentSubject,
  ReviewDiscussion,
  Thread,
  ThreadPrereview,
} from "../api/protocol.gen";
import sample from "./cutDown.golden.json";
import { EVERYTHING } from "./findingFilter";
import {
  type ReviewThread,
  answersTo,
  closingOf,
  fileMarks,
  firstLine,
  isIn,
  isLeft,
  isShown,
  lastSaid,
  levelsOf,
  messagesHere,
  messagesThere,
  opensByItself,
  reviewThreads,
  skippedFindings,
} from "./reviewThreads";

function finding(id: string, fields: Partial<Finding> = {}): Finding {
  const place = { path: "a.rs", lines: [{ new: 1, text: "x" }] };
  return { id, title: `finding ${id}`, severity: "medium", kind: "bug", seen: true, place, ...fields };
}

const prereview = (findings: Finding[], fields: Partial<ThreadPrereview> = {}): ThreadPrereview => ({
  runs: 1,
  report: { head: "abc", at: 1, findings },
  ...fields,
});

const ANSWERED = { status: "idle", last_turn_status: "completed", last_turn_at: 10 } as const;
const WORKING = { status: "active" } as const;
const WAITING: Partial<Thread> = { status: "active", pending_interactions: [{} as never] };

type Asked = NonNullable<Thread["question"]>;
const question = (id: string, about: Partial<Asked> = {}, how: Partial<Thread> = ANSWERED): Thread =>
  ({ id, title: `question ${id}`, ...how, question: { head: "abc", ...about } }) as Thread;
const onFinding = (id: string) => ({ finding: { id, title: `finding ${id}` } });

const note = (id: string, author: string, at: number): DiscussionNote => ({ id, author, mine: author === "me", text: `${author} says ${id}`, at, url: "https://x" });
const discussion = (id: string, notes: DiscussionNote[], fields: Partial<ReviewDiscussion> = {}): KeptDiscussion => ({
  discussion: { id, notes, resolution: { resolved: false }, may_resolve: true, may_reply: true, ...fields },
});
const RESOLVED = { resolution: { resolved: true } };
const PLAIN = { resolution: null, may_resolve: false };

const comment = (id: string, subject: CommentSubject, fields: Partial<ReviewComment> = {}): ReviewComment => ({
  id,
  subject,
  wanted: true,
  text: "Said.",
  state: { kind: "draft" },
  ...fields,
});
const aboutFinding = (id: string): CommentSubject => ({ kind: "finding", finding: finding(id) });
const aboutQuestion = (id: string): CommentSubject => ({ kind: "question", thread: id });
const byUser = (path?: string): CommentSubject => ({ kind: "own", head: "abc", ...(path ? { place: { path, lines: [{ new: 7, text: "y" }] } } : {}) });
const aboutDiscussion = (id: string): CommentSubject => ({ kind: "discussion", discussion: id });
const sentAs = (id: string, into?: string): Partial<ReviewComment> => ({
  state: { kind: "sent", at: 1, target: { kind: "change" }, posted: { id, url: "https://x", discussion: into } },
});
const UNSURE: Partial<ReviewComment> = { state: { kind: "unsure", at: 1, target: { kind: "change" }, message: "" } };

type Given = {
  prereview?: ThreadPrereview;
  comments?: ReviewComment[];
  questions?: Thread[];
  discussions?: KeptDiscussion[];
  kept?: KeptDiscussions;
  peeked?: string;
  head?: string;
};
function threads({ prereview, comments, questions = [], discussions = [], kept, peeked, head = "abc" }: Given): ReviewThread[] {
  const review = { prereview, review_comments: comments, review: { head } as Thread["review"] };
  return reviewThreads({ review, questions, kept: { discussions, ...kept }, peeked });
}
const ids = (given: Given) => threads(given).map(({ id }) => id);
const only = (given: Given): ReviewThread => {
  const all = threads(given);
  expect(all).toHaveLength(1);
  return all[0]!;
};

describe("a thread", () => {
  it("is a finding, a question or a discussion, each by itself", () => {
    const all = threads({
      prereview: prereview([finding("1-1")]),
      questions: [question("q1")],
      discussions: [discussion("d1", [note("n1", "priya", 5)])],
    });
    expect(all.map(({ id, where, status, title }) => [id, where, status, title])).toEqual([
      ["1-1", "here", "open", "finding 1-1"],
      ["q1", "here", "open", "question q1"],
      ["discussion:d1", "host", "open", "priya says n1"],
    ]);
    expect(all.map(({ about }) => about)).toEqual([{ finding: "1-1" }, { question: "q1" }, { discussion: "d1" }]);
    expect(all.map(({ author }) => author)).toEqual([undefined, undefined, "priya"]);
  });

  it("has all that was asked about a finding", () => {
    const questions = [question("q1"), question("q2", onFinding("1-1")), question("q3", onFinding("1-1"))];
    const all = threads({ prereview: prereview([finding("1-1")]), questions });
    expect(all.map(({ id, questions }) => [id, questions.map(({ id }) => id)])).toEqual([
      ["1-1", ["q2", "q3"]],
      ["q1", ["q1"]],
    ]);
  });

  it("keeps its card when the comment sent from it becomes a discussion", () => {
    const started = discussion("d1", [note("n1", "me", 5), note("n2", "tomas", 9)]);
    const report = prereview([finding("1-1", { severity: "high" })]);
    const before = only({ prereview: report, comments: [comment("c", aboutFinding("1-1"), sentAs("n1"))] });
    expect([before.id, before.where, messagesThere(before)]).toEqual(["1-1", "host", 1]);
    const after = only({ prereview: report, comments: [comment("c", aboutFinding("1-1"), sentAs("n1", "d1"))], discussions: [started] });
    expect([after.id, after.where, messagesThere(after), after.finding?.severity]).toEqual(["1-1", "host", 2, "high"]);
    expect(after.about).toEqual({ discussion: "d1" });
    expect(after.author).toBeUndefined();

    const asked = only({ questions: [question("q1")], comments: [comment("c", aboutQuestion("q1"), sentAs("n1", "d1"))], discussions: [started] });
    expect([asked.id, asked.questions.length, answersTo(asked)]).toEqual(["q1", 1, "tomas"]);
  });

  it("is one with the discussion the agent says a finding is about, unless the user began that from elsewhere", () => {
    const theirs = discussion("d1", [note("n1", "priya", 5)]);
    const report = prereview([finding("1-1", { discussion: "d1" }), finding("1-2", { discussion: "d1" }), finding("1-3", { discussion: "gone" })]);
    expect(threads({ prereview: report, discussions: [theirs] }).map(({ id, discussion }) => [id, discussion?.discussion.id])).toEqual([
      ["1-1", "d1"],
      ["1-2", undefined],
      ["1-3", undefined],
    ]);
    const sent = [comment("c", aboutQuestion("q1"), sentAs("n1", "d1"))];
    const mine = threads({ prereview: report, discussions: [theirs], questions: [question("q1")], comments: sent });
    expect(mine.find(({ discussion }) => discussion)?.id).toBe("q1");
  });

  it("goes by the name of a person only while its title is their words", () => {
    const theirs = discussion("d1", [note("n1", "priya", 5)]);
    const alone = only({ discussions: [theirs] });
    expect([alone.title, alone.author, alone.begun]).toEqual(["priya says n1", "priya", { by: "person", name: "priya" }]);
    const joined = only({ prereview: prereview([finding("1-1", { discussion: "d1" })]), discussions: [theirs] });
    expect([joined.title, joined.author, joined.begun]).toEqual(["finding 1-1", undefined, { by: "agent" }]);
  });

  it("is known by who began it", () => {
    const by = (given: Given) => only(given).begun;
    const own = [comment("c", byUser("a.rs"))];
    expect(by({ questions: [question("q")] })).toEqual({ by: "question" });
    expect(by({ comments: own })).toEqual({ by: "you" });
    expect(by({ comments: own, kept: { me: "sam" } })).toEqual({ by: "you", name: "sam" });
    expect(by({ discussions: [discussion("d1", [note("n1", "me", 5), note("n2", "priya", 6)])] })).toEqual({ by: "you", name: "me" });
  });

  it("takes in what is asked and answered about a discussion, whoever has it", () => {
    const theirs = discussion("d1", [note("n1", "priya", 5)]);
    const questions = [question("q1", { discussion: "d1" })];
    const comments = [comment("c1", aboutDiscussion("d1")), comment("c2", aboutDiscussion("d1"), sentAs("n9", "d1"))];
    const alone = only({ discussions: [theirs], questions, comments });
    expect([alone.author, alone.title]).toEqual(["priya", "priya says n1"]);
    expect([alone.id, alone.questions.length, alone.drafts.map(({ id }) => id), alone.sent.map(({ id }) => id)]).toEqual(["discussion:d1", 1, ["c1"], ["c2"]]);
    expect(messagesThere(alone)).toBe(2);
    const joined = only({ prereview: prereview([finding("1-1", { discussion: "d1" })]), discussions: [theirs], questions, comments });
    expect([joined.id, joined.questions.length, joined.drafts.length]).toEqual(["1-1", 1, 1]);
  });

  it("counts a sent answer once when the discussion has it", () => {
    const answered = discussion("d1", [note("n1", "priya", 5), note("n2", "me", 9)]);
    const thread = only({ discussions: [answered], comments: [comment("c", aboutDiscussion("d1"), sentAs("n2", "d1"))] });
    expect([messagesThere(thread), thread.sent]).toEqual([2, []]);
  });

  it("is as if there were no draft while nothing is typed in it, as an earlier qcc kept one", () => {
    const blank = comment("c1", aboutDiscussion("d1"), { text: undefined });
    expect(only({ discussions: [discussion("d1", [note("n1", "priya", 5)])], comments: [blank] }).drafts).toEqual([]);
    expect(only({ prereview: prereview([finding("1-1")]), comments: [comment("c2", aboutFinding("1-1"), { text: "" })] })).toMatchObject({ drafts: [], where: "here" });
  });

  it("outlives its discussion only with what the user has not sent", () => {
    expect(ids({ comments: [comment("c", aboutDiscussion("d1"), sentAs("n2", "d1"))] })).toEqual([]);
    const left = only({ comments: [comment("c", aboutDiscussion("d1"))] });
    expect([left.title, left.where, left.drafts.length]).toEqual(["Said.", "draft", 1]);
    expect(ids({ questions: [question("q1", { discussion: "d1" })] })).toEqual(["q1"]);
  });

  it("says where it goes on", () => {
    const where = (fields: Partial<ReviewComment>) => only({ prereview: prereview([finding("1-1")]), comments: [comment("c", aboutFinding("1-1"), fields)] }).where;
    expect([where({}), where({ wanted: false }), where(UNSURE), where(sentAs("n"))]).toEqual(["draft", "here", "host", "host"]);
    const all = threads({
      prereview: prereview([finding("1-1"), finding("1-2")]),
      comments: [comment("c", aboutFinding("1-1"))],
      discussions: [discussion("d1", [note("n1", "priya", 5)])],
    });
    const within = (filter: "all" | "host" | "here") => all.filter((thread) => isIn(filter, thread)).map(({ id }) => id);
    expect([within("all").length, within("host"), within("here")]).toEqual([3, ["discussion:d1"], ["1-1", "1-2"]]);
  });
});

describe("a comment the user began", () => {
  const text = "**Is** this one transaction?\n\nIf `log` fails, it is not.";
  const own = (fields: Partial<ReviewComment> = {}) => comment("c3", byUser("b.rs"), { text, ...fields });
  const asked = (done = false) => question("q", { about_comment: "c3", done });

  it("is a thread of its own, called by its first line", () => {
    const thread = only({ comments: [own()] });
    expect(thread).toMatchObject({ id: "comment:c3", about: { comment: "c3" }, title: "Is this one transaction?", where: "draft", status: "open" });
    expect([thread.place?.path, thread.finding, thread.foreign, closingOf(thread), isLeft(thread)]).toEqual(["b.rs", undefined, false, null, false]);
    const whole = only({ comments: [comment("c4", byUser(), { text: "", writing: { since: 1 } })] });
    expect([whole.title, whole.place, opensByItself(whole)]).toEqual(["Your comment", null, true]);
  });

  it("has what was asked about it, and leaves that behind when it is put aside", () => {
    const thread = only({ comments: [own()], questions: [asked()] });
    expect([thread.id, thread.title, thread.questions.length, closingOf(thread)?.how]).toEqual(["comment:c3", "Is this one transaction?", 1, "skip"]);
    const aside = only({ comments: [own({ wanted: false })], questions: [asked()] });
    expect(aside).toMatchObject({ id: "comment:c3", title: "Is this one transaction?", where: "here", drafts: [], place: { path: "b.rs" } });
    expect(only({ comments: [own({ wanted: false })], questions: [asked(true)] }).status).toBe("closed");
    expect(ids({ comments: [own({ wanted: false })] })).toEqual([]);
    expect(ids({ questions: [asked()] })).toEqual(["q"]);
  });

  it("keeps its card and the conversation when it becomes a discussion", () => {
    const given = { comments: [own(sentAs("n1", "d1"))], questions: [asked(), question("q2", { discussion: "d1", about_comment: "c3" })] };
    const before = only({ ...given, questions: [asked()] });
    expect([before.id, before.where, messagesThere(before), before.about]).toEqual(["comment:c3", "host", 1, { comment: "c3" }]);
    const after = only({ ...given, discussions: [discussion("d1", [{ ...note("n1", "me", 5), text }, note("n2", "tomas", 9)])] });
    expect([after.id, after.where, messagesThere(after), after.questions.length]).toEqual(["comment:c3", "host", 2, 2]);
    expect(after).toMatchObject({ about: { discussion: "d1" }, title: "Is this one transaction?", foreign: false });
    expect([after.author, closingOf(after)?.how, isLeft(after)]).toEqual([undefined, "resolve", true]);
  });

  it("goes once the code host does not have it any more, unless something was asked", () => {
    const sent = own(sentAs("n1", "d1"));
    const read = (fields: KeptDiscussions, questions: Thread[] = []) => ids({ comments: [sent], questions, kept: { read_at: 100_000, ...fields } });
    expect(read({})).toEqual([]);
    expect(read({}, [asked()])).toEqual(["comment:c3"]);
    expect(read({ read_at: 30_000 })).toEqual(["comment:c3"]);
    expect(read({ cut: true })).toEqual(["comment:c3"]);
  });
});

describe("a finding that a later pre-review does not have", () => {
  const later = prereview([finding("2-1")]);

  it("stays while something is said about it", () => {
    const comments = [comment("c1", aboutFinding("1-1")), comment("c2", aboutFinding("1-2"), sentAs("n"))];
    const all = threads({ prereview: later, comments, questions: [question("q", onFinding("1-3"))] });
    expect(all.map(({ id, gone, title }) => [id, gone, title])).toEqual([
      ["2-1", false, "finding 2-1"],
      ["1-3", true, "finding 1-3"],
      ["1-1", true, "finding 1-1"],
      ["1-2", true, "finding 1-2"],
    ]);
  });

  it("does not come back once the user was through with it, but for being gone to", () => {
    const skipped = prereview([finding("2-1")], { dismissed: [finding("1-1")] });
    const done = [question("q", { ...onFinding("1-1"), done: true })];
    expect(ids({ prereview: skipped, questions: done })).toEqual(["2-1"]);
    expect(ids({ prereview: skipped, questions: done, peeked: "1-1" })).toEqual(["2-1", "1-1"]);
    expect(ids({ prereview: skipped, questions: [question("q", onFinding("1-1"), WAITING)] })).toEqual(["2-1", "1-1"]);
    const aside = [comment("c", aboutFinding("1-1"), { wanted: false })];
    expect(ids({ prereview: later, comments: aside })).toEqual(["2-1"]);
    expect(ids({ prereview: later, comments: aside, peeked: "1-1" })).toEqual(["2-1", "1-1"]);
  });
});

describe("a closed thread", () => {
  const statusOf = (given: Given) => only(given).status;

  it("is closed by the code host where it can be resolved there, and by the user where it cannot", () => {
    const skipped = prereview([finding("1-1", { discussion: "d1" })], { dismissed: [finding("1-1")] });
    const notes = [note("n1", "priya", 5)];
    expect(statusOf({ prereview: skipped })).toBe("closed");
    expect(statusOf({ prereview: skipped, discussions: [discussion("d1", notes)] })).toBe("open");
    expect(statusOf({ prereview: prereview([finding("1-1", { discussion: "d1" })]), discussions: [discussion("d1", notes, RESOLVED)] })).toBe("closed");
    expect(statusOf({ prereview: skipped, discussions: [discussion("d1", notes, PLAIN)] })).toBe("closed");
    expect(statusOf({ questions: [question("q", { done: true })] })).toBe("closed");
    expect(statusOf({ discussions: [discussion("d1", notes, PLAIN)] })).toBe("note");
    const about = { discussion: "d1", done: true };
    expect(statusOf({ discussions: [discussion("d1", notes, PLAIN)], questions: [question("q", about)] })).toBe("note");
  });

  it("offers what the code host lets the user do, and nothing of the private kind beside it", () => {
    const close = (given: Given) => closingOf(only(given));
    const notes = [note("n1", "priya", 5)];
    expect(close({ discussions: [discussion("d1", notes)] })).toEqual({ how: "resolve", closed: false });
    expect(close({ discussions: [discussion("d1", notes, RESOLVED)] })).toEqual({ how: "resolve", closed: true });
    expect(close({ discussions: [discussion("d1", notes, { may_resolve: false })] })).toBeNull();
    expect(close({ discussions: [discussion("d1", notes, PLAIN)], questions: [question("q", { discussion: "d1" })] })).toBeNull();
    const report = prereview([finding("1-1")]);
    expect(close({ prereview: report })).toEqual({ how: "skip", closed: false });
    expect(close({ prereview: report, comments: [comment("c", aboutFinding("1-1"), sentAs("n1"))] })).toBeNull();
    expect(close({ questions: [question("q", {}, WORKING)] })?.blocked).toMatch(/^The agent is still answering/);
    expect(close({ questions: [question("q", { done: true })] })).toEqual({ how: "skip", closed: true });
  });

  it("tells of its lines changed since, until the user looked at the commit that did it", () => {
    const given: Given = { questions: [question("q", { done: true })], head: "new" };
    const closed = { "question:q": { at: 20, head: "abc", stood: true, changed: true } };
    const changed = only({ ...given, kept: { closed } });
    expect([changed.since, changed.unlooked, changed.unmarked]).toEqual([["changed"], true, { host: true, agent: true }]);
    const looked = only({ ...given, kept: { closed, seen: { "question:q": { at: 30, head: "new" } } } });
    expect([looked.since, looked.unlooked, looked.unmarked]).toEqual([["changed"], false, { host: false, agent: false }]);
    expect(only({ ...given, kept: { closed, seen: { "question:q": { at: 21, head: "abc" } } } }).unlooked).toBe(true);
  });

  it("tells of an answer of somebody else after it was closed", () => {
    const closed = { "discussion:d1": { at: 20, head: "abc", stood: true, changed: false } };
    const since = (notes: DiscussionNote[], until = 20) =>
      only({ discussions: [discussion("d1", notes, RESOLVED)], kept: { closed, seen: { "discussion:d1": { until, at: 21, head: "abc" } } } });
    expect(since([note("n1", "priya", 5)])).toMatchObject({ since: [], unlooked: false });
    expect(since([note("n1", "priya", 5), note("n2", "tomas", 30)])).toMatchObject({ since: ["replied"], unlooked: true, news: true });
    expect(since([note("n1", "priya", 5), note("n2", "tomas", 30)], 30)).toMatchObject({ since: ["replied"], unlooked: false, news: false });
    expect(since([note("n1", "priya", 5), note("n2", "tomas", 30), note("n3", "me", 31)])).toMatchObject({ since: [] });
    expect(since([note("n1", "priya", 5), note("n2", "me", 30)])).toMatchObject({ since: [] });
  });
});

describe("news", () => {
  it("is what others wrote, and what the agent answered, after the user looked", () => {
    const theirs = [discussion("d1", [note("n1", "priya", 5)])];
    const seen = (until: number) => ({ seen: { "discussion:d1": { until } } });
    expect(only({ discussions: theirs, kept: seen(5) }).news).toBe(false);
    expect(only({ discussions: theirs, kept: seen(4) }).news).toBe(true);
    expect(only({ discussions: [discussion("d1", [note("n1", "me", 5)])] }).news).toBe(false);
    const answered = (at: number, how: Partial<Thread> = ANSWERED) =>
      only({ questions: [question("q", {}, { ...how, last_turn_at: 10 })], kept: { seen: { "question:q": { at } } } }).news;
    expect([answered(0), answered(9), answered(11), answered(9, WORKING)]).toEqual([false, true, false, false]);
  });

  it("goes out only with the part it is in", () => {
    const given: Given = { discussions: [discussion("d1", [note("n1", "priya", 5), note("n2", "tomas", 20)])], questions: [question("q", { discussion: "d1" })] };
    const after = (seen: { until?: number; agent_at?: number }) => {
      const { news, newsIn, unmarked } = only({ ...given, kept: { seen: { "discussion:d1": { at: 30, head: "abc", ...seen } } } });
      return { news, newsIn, unmarked };
    };
    const both = { host: true, agent: true };
    expect(after({ until: 5, agent_at: 5 })).toEqual({ news: true, newsIn: both, unmarked: both });
    const host = { host: true, agent: false };
    expect(after({ until: 5, agent_at: 30 })).toEqual({ news: true, newsIn: host, unmarked: host });
    const agent = { host: false, agent: true };
    expect(after({ until: 20, agent_at: 5 })).toEqual({ news: true, newsIn: agent, unmarked: agent });
    const none = { host: false, agent: false };
    expect(after({ until: 20, agent_at: 30 })).toEqual({ news: false, newsIn: none, unmarked: none });
    // An earlier qcc kept no time for the agent apart.
    expect(after({ until: 20 }).news).toBe(false);
  });

  it("is a finding only a later pre-review has", () => {
    const seen = { "finding:2-2": { at: 5 } };
    const all = threads({ prereview: prereview([finding("1-1"), finding("2-1"), finding("2-2")]), kept: { seen } });
    expect(all.filter(({ news }) => news).map(({ id }) => id)).toEqual(["2-1"]);
  });
});

describe("what waits for the user's word", () => {
  it("is a finding they said nothing on, and an answer to them", () => {
    const report = prereview([finding("1-1"), finding("1-2"), finding("1-3")], { dismissed: [finding("1-2")] });
    const given: Given = {
      prereview: report,
      comments: [comment("c", aboutFinding("1-3"))],
      questions: [question("q")],
      discussions: [
        discussion("theirs", [note("n1", "priya", 5)]),
        discussion("mine", [note("n2", "priya", 5), note("n3", "me", 6)]),
        discussion("plain", [note("n4", "ivan", 5)], PLAIN),
        discussion("resolved", [note("n5", "ivan", 5)], RESOLVED),
      ],
    };
    expect(threads(given).filter(isLeft).map(({ id }) => id)).toEqual(["1-1", "discussion:theirs"]);
    expect(skippedFindings(threads(given), { prereview: report }).map(({ id }) => id)).toEqual(["1-2"]);
  });

  it("unfolds a card by itself only when nothing goes on without them", () => {
    const opens = (questions: Thread[], comments: ReviewComment[] = []) => opensByItself(only({ questions, comments }));
    expect([opens([question("q")]), opens([question("q", {}, WORKING)]), opens([question("q", {}, WAITING)])]).toEqual([false, false, true]);
    expect(opens([question("q")], [comment("c", aboutQuestion("q"), { writing: { since: 1 } })])).toBe(true);
    expect(opens([question("q")], [comment("c", aboutQuestion("q"))])).toBe(false);
  });
});

describe("how serious a thread is", () => {
  const said = (severities: Record<string, [severity: "high" | "medium" | "low" | null, at: number]>): KeptDiscussions => ({
    severities: Object.fromEntries(Object.entries(severities).map(([name, [severity, at]]) => [name, { severity, at }])),
  });
  const of = (given: Given) => {
    const { severity, rated } = only(given);
    return [severity, rated];
  };

  it("is as the user says, or else as the agent does", () => {
    const report = prereview([finding("1-1")]);
    expect(of({ prereview: report })).toEqual(["medium", false]);
    expect(of({ prereview: report, kept: said({ "finding:1-1": ["low", 1] }) })).toEqual(["low", true]);
    expect(of({ prereview: report, kept: said({ "finding:1-1": [null, 1] }) })).toEqual([undefined, true]);
    expect(of({ questions: [question("q")] })).toEqual([undefined, false]);
    expect(of({ questions: [question("q")], kept: said({ "question:q": ["high", 1] }) })).toEqual(["high", true]);
    expect(of({ comments: [comment("c", byUser())], kept: said({ "comment:c": ["low", 1] }) })).toEqual(["low", true]);
  });

  it("stays with it under whatever name it was said, the last word first", () => {
    const talk = discussion("d1", [note("n1", "me", 5)]);
    const sent = [comment("c", byUser(), sentAs("n1", "d1"))];
    expect(of({ comments: sent, discussions: [talk], kept: said({ "comment:c": ["high", 1] }) })).toEqual(["high", true]);
    expect(of({ discussions: [talk], kept: said({ "discussion:d1": ["high", 1] }) })).toEqual(["high", true]);
    const joined = { prereview: prereview([finding("1-1", { discussion: "d1" })]), discussions: [talk] };
    expect(of({ ...joined, kept: said({ "discussion:d1": ["low", 2] }) })).toEqual(["low", true]);
    expect(of({ ...joined, kept: said({ "discussion:d1": ["low", 2], "finding:1-1": ["high", 3] }) })).toEqual(["high", true]);
  });

  it("holds a finding the agent has no more", () => {
    const rated = (severity: "low" | null): KeptDiscussions => ({ severities: { "finding:0-1": { severity, at: 1, finding: finding("0-1") } } });
    const { gone, title, severity, agents, status } = only({ prereview: prereview([]), kept: rated("low") });
    expect([gone, title, severity, agents, status]).toEqual([true, finding("0-1").title, "low", "medium", "open"]);
    expect(of({ prereview: prereview([]), kept: rated(null) })).toEqual([undefined, true]);
  });

  it("is counted of all in the code, and of those that are not only by the word of the user", () => {
    const given: Given = { prereview: prereview([finding("1-1")]), questions: [question("q"), question("old", onFinding("0-1"))], comments: [comment("c", aboutFinding("0-2"))] };
    expect(levelsOf(threads(given))).toEqual([{ severity: "medium", count: 1 }]);
    expect(levelsOf(threads({ ...given, kept: said({ "question:q": ["high", 1], "finding:0-2": ["medium", 1] }) }))).toEqual([
      { severity: "high", count: 1 },
      { severity: "medium", count: 2 },
    ]);
  });

  it("hides what the user gave it, unless something in it waits for them", () => {
    const off = { hidden: false, off: ["low" as const] };
    const shown = (given: Given, name: string) => isShown(only({ ...given, kept: { ...said({ [name]: ["low", 1] }), ...given.kept } }), off, null);
    const answered = question("q");
    expect(shown({ questions: [answered] }, "question:q")).toBe(false);
    expect(isShown(only({ questions: [answered], kept: said({ "question:q": ["low", 1] }) }), EVERYTHING, null)).toBe(true);
    expect(isShown(only({ questions: [answered], kept: said({ "question:q": ["low", 1] }) }), off, "q")).toBe(true);
    for (const how of [WORKING, WAITING, { ...ANSWERED, last_turn_status: "failed" as const }]) expect(shown({ questions: [question("q", {}, how)] }, "question:q")).toBe(true);
    expect(shown({ comments: [comment("c", byUser())] }, "comment:c")).toBe(true);
    const seen = (until: number) => ({ seen: { "discussion:d1": { until, at: 1 } } });
    const talk = (...notes: DiscussionNote[]) => [discussion("d1", notes)];
    const mine = talk(note("n1", "priya", 5), note("n2", "me", 6));
    expect(shown({ discussions: mine, kept: seen(5) }, "discussion:d1")).toBe(false);
    expect(shown({ discussions: talk(note("n1", "me", 5), note("n2", "priya", 6)), kept: seen(5) }, "discussion:d1")).toBe(true);
    expect(shown({ prereview: prereview([finding("1-1")]), questions: [question("q", onFinding("1-1"))] }, "finding:1-1")).toBe(false);
  });
});

describe("who spoke last", () => {
  it("is of those everybody reads, with what is not listed yet", () => {
    const talk = [discussion("d1", [note("n1", "me", 5), note("n2", "tomas", 9)])];
    expect(lastSaid(only({ questions: [question("q")] }))).toBeNull();
    expect(lastSaid(only({ comments: [comment("c", byUser())] }))).toBeNull();
    expect(lastSaid(only({ discussions: talk }))).toEqual({ name: "tomas", at: 9 });
    const answer = comment("c", aboutDiscussion("d1"), { state: { kind: "sent", at: 12, target: { kind: "change" }, posted: { id: "n3", url: "https://x", discussion: "d1" } } });
    expect(lastSaid(only({ discussions: talk, comments: [answer] }))).toEqual({ name: null, at: 12 });
  });
});

describe("the threads that are shown", () => {
  const off = { hidden: false, off: ["medium" as const] };

  it("are all but findings of a severity that is off, of which nothing is said", () => {
    const given: Given = {
      prereview: prereview([finding("1-1"), finding("1-2"), finding("1-3"), finding("1-4", { severity: "high" })]),
      questions: [question("q", onFinding("1-2")), question("other")],
      comments: [comment("c", aboutFinding("1-3"))],
    };
    const shown = (peeked: string | null) => threads(given).filter((thread) => isShown(thread, off, peeked)).map(({ id }) => id);
    expect(shown(null)).toEqual(["1-2", "1-3", "1-4", "other"]);
    expect(shown("1-1")).toEqual(["1-1", "1-2", "1-3", "1-4", "other"]);
    expect(threads(given).every((thread) => isShown(thread, EVERYTHING, null))).toBe(true);
  });

  it("have no skipped finding of such a severity, unless the agent is at it", () => {
    const report = prereview([finding("1-1")], { dismissed: [finding("1-1")] });
    const shown = (how: Partial<Thread>) => isShown(only({ prereview: report, questions: [question("q", onFinding("1-1"), how)] }), off, null);
    expect([shown(ANSWERED), shown(WORKING)]).toEqual([false, true]);
  });
});

describe("the mark of a file", () => {
  it("has its worst finding nobody decided on, and leads to what is new", () => {
    const all = threads({
      prereview: prereview([finding("1-1", { severity: "low" }), finding("1-2", { severity: "high" }), finding("1-3", { severity: "high" })], {
        dismissed: [finding("1-3")],
      }),
      discussions: [discussion("d1", [note("n1", "priya", 5)]), discussion("d2", [note("n2", "priya", 5)], PLAIN)],
    });
    const on = (thread: ReviewThread) => ({ thread, path: thread.id.startsWith("discussion") ? "b.rs" : "a.rs" });
    const marks = fileMarks([...all.map(on), { thread: all[0]!, path: null }]);
    expect([...marks].map(([path, { count, worst, first, news }]) => [path, count, worst, first.id, news])).toEqual([
      ["a.rs", 2, "high", "1-2", false],
      ["b.rs", 2, undefined, "discussion:d1", true],
    ]);
  });
});

describe("the mark of a file with what the user holds serious", () => {
  it("counts it as long as it is open", () => {
    const high = { severity: "high", at: 1 } as const;
    const kept: KeptDiscussions = { severities: { "question:q": high, "discussion:d1": high } };
    const worst = (given: Given) => fileMarks([{ thread: only({ ...given, kept }), path: "a.rs" }]).get("a.rs")?.worst;
    expect(worst({ questions: [question("q")] })).toBe("high");
    expect(worst({ questions: [question("q", { done: true })] })).toBeUndefined();
    expect(worst({ discussions: [discussion("d1", [note("n1", "me", 5)])] })).toBe("high");
    expect(worst({ discussions: [discussion("d1", [note("n1", "me", 5)], RESOLVED)] })).toBeUndefined();
  });
});

describe("the words of a thread", () => {
  it("are counted by turns", () => {
    const usage = (turns_completed: number, turns_failed = 0) => ({ usage: { turns_completed, turns_failed } }) as Partial<Thread>;
    expect(messagesHere([question("q", {}, { ...ANSWERED, ...usage(2, 1) })])).toBe(5);
    expect(messagesHere([question("q", {}, { ...WORKING, ...usage(1) }), question("new", {}, WORKING)])).toBe(4);
  });

  // The sample is written by the daemon's own cutting down, in `core/listing.rs`.
  it("are as many in the cut down copy an archived question is listed by", () => {
    const { whole, cutDown } = sample as unknown as Record<"whole" | "cutDown", Thread>;
    expect(messagesHere([cutDown])).toBe(5);
    expect(messagesHere([whole])).toBe(5);
  });

  it("begin with the first line that says something", () => {
    expect(firstLine("\n> ### `limit` is [per page](https://x), **not** per run\nmore")).toBe("limit is per page, not per run");
    expect(firstLine("```ts\nlet a;\n```")).toBe("let a;");
    expect(firstLine("👍")).toBe("👍");
  });
});
