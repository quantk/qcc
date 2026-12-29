import { describe, expect, it } from "vitest";

import type { Finding, Project, Thread } from "../api/protocol.gen";
import { groupKeys, groupSummary } from "./groups";
import {
  REVIEWS_VIEW,
  hasNews,
  isOfReview,
  reviewLine,
  reviewStage,
  reviewsMark,
  rowTone,
  sidebarMode,
  threadsIn,
} from "./startedReviews";
import { findThreads, sidebarGroups } from "./threadList";

function thread(id: string, extra: Partial<Thread> = {}): Thread {
  return { id, provider: "echo", cwd: "/work", title: id, status: "idle", created_at: 1, updated_at: 1, last_seq: 1, ...extra } as Thread;
}

const ofRepository = (id: string, repository: string, url: string, viewed: string[] = []) =>
  ({ plugin: "forge", id, label: `!${id}`, title: id, head: "h1", viewed, repository, url }) as unknown as Thread["review"];
const review = (id: string, extra: Partial<Thread> = {}, viewed: string[] = []) =>
  thread(id, { review: ofRepository(id, "shop/api", `https://git.example.com/shop/api/-/merge_requests/${id}`, viewed), ...extra });

const question = (id: string, parent: string, extra: Partial<Thread> = {}, done = false) =>
  thread(id, { parent, hidden: true, question: { head: "h1", done }, ...extra } as Partial<Thread>);

const byId = (...threads: Thread[]) => Object.fromEntries(threads.map((each) => [each.id, each]));
const ids = (threads: readonly Thread[]) => threads.map((each) => each.id);

const waiting = { pending_interactions: [{}] } as Partial<Thread>;
const finished = { last_turn_status: "completed", last_turn_at: 5 } as Partial<Thread>;
const failed = { last_turn_status: "failed", last_turn_at: 5 } as Partial<Thread>;

const SCREENS = ["metrics", REVIEWS_VIEW, "settings"];

describe("what the sidebar lists", () => {
  const threads = byId(
    thread("work"),
    thread("work-child", { parent: "work" }),
    review("128"),
    question("asked", "128"),
    thread("helper", { parent: "asked" }),
    review("under", { parent: "work" }),
  );
  const mode = (selected: string | null, view: string | null, screens: readonly string[] = SCREENS) =>
    sidebarMode({ selected, view, threads }, screens);

  it("is the reviews on their screen and on any of them, the threads elsewhere", () => {
    expect(mode(null, REVIEWS_VIEW)).toBe("reviews");
    expect(mode("128", null)).toBe("reviews");
    expect(mode("128", "settings")).toBe("reviews");
    expect(mode("helper", null)).toBe("reviews");
    expect(mode("work", REVIEWS_VIEW)).toBe("threads");
    expect(mode(null, "settings")).toBe("threads");
    expect(mode("not-known-yet", REVIEWS_VIEW)).toBe("threads");
  });

  it("follows the screen the app starts on", () => {
    expect(mode(null, null)).toBe("threads");
    expect(mode(null, null, [REVIEWS_VIEW, "metrics"])).toBe("reviews");
  });

  it("is everything where the button of the Reviews screen is put away", () => {
    expect(mode(null, null, ["metrics"])).toBe("all");
    expect(mode("128", null, ["metrics"])).toBe("all");
    expect(ids(threadsIn("all", threads))).toEqual(["128", "work", "work-child", "helper", "under"]);
  });

  it("parts the threads in two, with what a review started on its side", () => {
    expect(ids(threadsIn("reviews", threads))).toEqual(["128", "helper", "under"]);
    expect(ids(threadsIn("threads", threads))).toEqual(["work", "work-child"]);
  });

  it("does not go round for ever in a cycle of parents", () => {
    const loop = byId(thread("a", { parent: "b" }), thread("b", { parent: "a" }));
    expect(isOfReview(loop.a!, loop)).toBe(false);
  });
});

describe("the groups of reviews", () => {
  const projects = [
    { id: "shop", name: "shop", folders: ["/work"], created_at: 1 },
    { id: "blog", name: "blog", folders: ["/blog"], created_at: 2 },
  ] as Project[];
  const threads = byId(
    thread("work", { project: "shop" }),
    review("128", { project: "shop" }),
    review("old", { project: "blog", archived: true }),
    thread("gone", { project: "shop", archived: true }),
  );
  const none = new Set<string>();
  const keys = (mode: "threads" | "reviews", archivedShown = { all: false, groups: none as ReadonlySet<string> }) =>
    sidebarGroups({ threads, projects, archivedShown }, mode, none).map((group) => [group.key, ids(group.threads), group.archived]);

  it("are by repository, whatever project a review is in", () => {
    expect(keys("reviews")).toEqual([["reviews/repository:git.example.com/shop/api", ["128"], 1]]);
    expect(keys("threads")).toEqual([
      ["project:blog", [], 0],
      ["project:shop", ["work"], 1],
    ]);
  });

  it("show archived reviews apart from archived threads", () => {
    const reviews = { all: false, allReviews: true, groups: none };
    expect(keys("reviews", reviews).flatMap(([, listed]) => listed)).toEqual(["128", "old"]);
    expect(keys("threads", reviews).flatMap(([, listed]) => listed)).toEqual(["work"]);
    expect(keys("reviews", { all: true, groups: none }).flatMap(([, listed]) => listed)).toEqual(["128"]);
  });

  it("are known to what forgets the folds of groups that are gone", () => {
    expect([...groupKeys(threads, projects)].sort()).toEqual([
      "project:blog",
      "project:shop",
      "reviews/repository:git.example.com/shop/api",
    ]);
  });

  it("tell repositories of one name on two servers apart", () => {
    const at = (id: string, repository: string, url: string) => thread(id, { review: ofRepository(id, repository, url) });
    const two = byId(
      at("1", "shop/api", "https://git.example.com/shop/api/-/merge_requests/1"),
      at("2", "Shop/API", "https://git.example.com/Shop/API/-/merge_requests/2"),
      at("3", "shop/api", "https://other.example/gitlab/shop/api/-/merge_requests/3"),
      at("4", "shop/web", "https://git.example.com/shop/web/-/merge_requests/4"),
      thread("helper", { parent: "3" }),
    );
    const groups = sidebarGroups({ threads: two, projects: [], archivedShown: { all: false, groups: none } }, "reviews", none);
    expect(groups.map((group) => group.kind === "repository" && [group.server, group.ambiguous, ids(group.threads)])).toEqual([
      ["git.example.com", true, ["1", "2"]],
      ["other.example/gitlab", true, ["3", "helper"]],
      ["git.example.com", false, ["4"]],
    ]);
  });

  it("stand among the threads by repository only when they are in no project", () => {
    const mixed = byId(review("128", { project: "shop" }), review("9"), thread("loose"));
    const groups = sidebarGroups({ threads: mixed, projects, archivedShown: { all: false, groups: none } }, "all", none);
    expect(groups.map((group) => [group.key, ids(group.threads)])).toEqual([
      ["project:blog", []],
      ["project:shop", ["128"]],
      ["repository:git.example.com/shop/api", ["9"]],
      ["folder:/work", ["loose"]],
    ]);
  });
});

describe("a search", () => {
  const threads = byId(thread("tokens in auth"), review("tokens"), thread("other"));
  const found = (mode: "threads" | "reviews" | "all", query: string) =>
    findThreads(threads, mode, query).map((section) => [section.reviews, ids(section.threads)]);

  it("finds threads and reviews from either list, its own first", () => {
    expect(found("threads", "tokens")).toEqual([[false, ["tokens in auth"]], [true, ["tokens"]]]);
    expect(found("reviews", "tokens")).toEqual([[true, ["tokens"]], [false, ["tokens in auth"]]]);
    expect(found("reviews", "other")).toEqual([[false, ["other"]]]);
    expect(found("all", "tokens")).toEqual([[false, ["tokens in auth", "tokens"]]]);
    expect(found("threads", "nothing")).toEqual([]);
  });
});

describe("how a review stands", () => {
  const tone = (threads: Record<string, Thread>, seen = {}) => rowTone(threads["128"]!, threads, seen).tone;

  it("is told by the most pressing of its own and its questions", () => {
    expect(tone(byId(review("128")))).toBe("muted");
    expect(tone(byId(review("128", { status: "active" })))).toBe("running");
    expect(tone(byId(review("128", { status: "active" }), question("q", "128", finished)))).toBe("ready");
    expect(tone(byId(review("128", finished), question("q", "128", failed)))).toBe("failed");
    expect(tone(byId(review("128", failed), question("q", "128", waiting)))).toBe("waiting");
  });

  it("has news until each answer is seen or done with", () => {
    const threads = byId(review("128", finished), question("q", "128", finished));
    expect(hasNews(threads["128"]!, threads, {})).toBe(true);
    expect(hasNews(threads["128"]!, threads, { "128": 5 })).toBe(true);
    expect(hasNews(threads["128"]!, threads, { "128": 5, q: 5 })).toBe(false);
    expect(tone(threads, { "128": 5, q: 5 })).toBe("muted");
    expect(tone(byId(review("128"), question("q", "128", finished, true)))).toBe("muted");
  });

  it("does not hear of another review's questions, and an archived one is quiet", () => {
    expect(tone(byId(review("128"), review("9"), question("q", "9", waiting)))).toBe("muted");
    expect(tone(byId(review("128", { archived: true }), question("q", "128", waiting)))).toBe("muted");
  });

  it("counts in the summary of a folded group", () => {
    const threads = byId(review("128"), review("9", finished), question("q", "128", waiting));
    expect(groupSummary([threads["128"]!, threads["9"]!], {}, threads)).toMatchObject({ threads: 2, waiting: 1, unread: 1 });
  });

  it("fails with its files, though the pre-review still waits for them", () => {
    const run = { started_at: 1, state: { kind: "waiting" } };
    const lost = review("128", { prereview: { run }, environment: { state: "failed" } } as unknown as Partial<Thread>);
    expect(tone(byId(lost))).toBe("failed");
    expect(reviewStage(lost, byId(lost), undefined)).toBeNull();
    const cloning = review("9", { environment: { state: "pending", cloning: true } } as unknown as Partial<Thread>);
    expect(rowTone(cloning, byId(cloning), {})).toEqual({ tone: "running", label: "Cloning the repository" });
  });

  it("says of a pre-review that could not start", () => {
    const refused = { prereview: { run: { started_at: 1, state: { kind: "refused", message: "no agent" } } } } as unknown as Partial<Thread>;
    expect(tone(byId(review("128", refused)))).toBe("failed");
  });
});

describe("the mark on the button", () => {
  it("is absent while no review needs the user, whatever the threads need", () => {
    expect(reviewsMark(byId(thread("work", waiting), review("128"), review("9", { status: "active" })), {})).toBeNull();
    expect(reviewsMark(byId(review("128", { ...waiting, archived: true })), {})).toBeNull();
  });

  it("shows the most pressing and names each", () => {
    const threads = byId(review("1", finished), review("2"), question("q", "2", waiting), review("3", failed), review("4", waiting));
    expect(reviewsMark(threads, {})).toEqual({
      tone: "waiting",
      label: "An agent waits for your answer: !2, !4. An agent failed: !3. Finished, not opened yet: !1",
    });
    expect(reviewsMark(byId(review("1", finished)), { "1": 5 })).toBeNull();
  });
});

describe("the stage in a row", () => {
  const findings = [{ id: "a", title: "a" }, { id: "b", title: "b" }] as Finding[];
  const reported = { run: { started_at: 1, state: { kind: "reported" } }, report: { findings } } as unknown as Thread["prereview"];
  const stage = (of: Thread, size?: { head: string; files: number }, ...rest: Thread[]) => reviewStage(of, byId(of, ...rest), size);

  it("is the question that waits, then the pre-review, then how much was read, then what was found", () => {
    const working = review("128", { status: "active", prereview: { run: { started_at: 1, state: { kind: "running" } } } as Thread["prereview"] });
    expect(stage(working, undefined, question("q", "128", waiting))).toEqual({ kind: "asks" });
    expect(stage(working)).toEqual({ kind: "looking" });
    expect(stage(review("128", { prereview: reported }, ["a.py"]), { head: "h1", files: 4 })).toEqual({ kind: "viewed", viewed: 1, files: 4 });
    expect(stage(review("128", { prereview: reported }))).toEqual({ kind: "left", count: 2 });
    expect(stage(review("128"))).toBeNull();
    expect(stage(thread("work"))).toBeNull();
  });

  it("does not count files of another commit", () => {
    expect(stage(review("128", {}, ["a.py"]), { head: "h0", files: 4 })).toEqual({ kind: "viewed", viewed: 1, files: null });
    expect(stage(review("128", {}, ["a", "b", "c"]), { head: "h1", files: 2 })).toEqual({ kind: "viewed", viewed: 2, files: 2 });
  });

  it("is told in full in the tooltip", () => {
    const of = review("128", { prereview: reported }, ["a.py"]);
    expect(reviewLine(of, byId(of, question("q", "128", waiting)), { head: "h1", files: 4 })).toBe(
      "Pre-review: Reported · 2 threads wait for your word · 1 of 4 files viewed · 1 question waits for your answer",
    );
    expect(reviewLine(review("9"), {}, undefined)).toBe("Not read yet");
  });
});
