import { describe, expect, it } from "vitest";

import type { ReviewDetail, ReviewRepository, ReviewListResult, ReviewStanding, ReviewSummary, Thread } from "../api/protocol.gen";
import {
  ReviewsReader,
  approvalsLine,
  badgeLabel,
  entriesOf,
  factsOf,
  groupsOf,
  isLink,
  linesOf,
  matches,
  myMove,
  needsSetup,
  notesOf,
  reviewTree,
  placeMayChange,
  stampOf,
  startBlocker,
  startPlace,
  threadOf,
  troublesOf,
  viewedCount,
} from "./reviews";

const HOUR = 3_600_000;
const NOW = 1_000 * HOUR;

function review(id: string, standing: ReviewStanding, more: Partial<ReviewSummary> = {}): ReviewSummary {
  return {
    id,
    server: "https://git.example",
    label: `!${id}`,
    title: `Change ${id}`,
    url: `https://git.example/shop/api/-/${id}`,
    repository: "shop/api",
    author: "alice",
    standing,
    updated_at: NOW - HOUR,
    ...more,
  };
}

const info = { name: "Forge", mark: "FG", noun: "merge request" };

function listed(reviews: ReviewSummary[], servers: ReviewListResult["sources"][number]["servers"] = []): ReviewListResult {
  return { sources: [{ plugin: "forge", info, servers, reviews }] };
}

const labels = (tab: "forMe" | "mine" | "all", reviews: ReviewSummary[]) =>
  groupsOf(tab, entriesOf(listed(reviews))).map((group) => [group.title, group.entries.map((entry) => entry.review.label)]);

describe("the groups", () => {
  const all = [
    review("1", "waitingForAuthor"),
    review("2", "mine"),
    review("3", "waitingForMe", { asked_at: NOW - 5 * HOUR }),
    review("4", "changedSinceReview"),
    review("5", "waitingForMe", { asked_at: NOW - 2 * HOUR }),
    review("6", "other", { repository: "shop/web" }),
  ];

  it("follow whose move it is, the latest first, without empty ones", () => {
    expect(labels("forMe", all)).toEqual([
      ["Waiting for your review", ["!5", "!3"]],
      ["Changed since you reviewed", ["!4"]],
      ["You reviewed, waiting for the author", ["!1"]],
    ]);
    expect(labels("mine", all)).toEqual([["Opened by you", ["!2"]]]);
    expect(labels("forMe", [review("2", "mine")])).toEqual([]);
  });

  it("go by repository where everything is listed", () => {
    expect(labels("all", all).map(([title]) => title)).toEqual(["shop/api", "shop/web"]);
  });

  it("count only the user's move in the sidebar", () => {
    const move = myMove(entriesOf(listed(all)));
    expect(move).toEqual({ waiting: 2, changed: 1 });
    expect(badgeLabel(move)).toBe("2 waiting for your review, 1 changed since you reviewed");
  });
});

describe("a row", () => {
  const facts = (more: ReviewSummary) => factsOf(entriesOf(listed([more]))[0]!, NOW).join(" · ");

  it("says why it is where it is", () => {
    expect(facts(review("1", "waitingForMe", { asked_at: NOW - 2 * HOUR }))).toBe("asked 2h ago");
    expect(facts(review("1", "waitingForMe"))).toBe("updated 1h ago");
    expect(facts(review("1", "changedSinceReview", { answers: { answered: 2, total: 3 }, new_commits: 2 }))).toBe(
      "2 of 3 threads answered · 2 new commits",
    );
    expect(facts(review("1", "changedSinceReview"))).toBe("updated 1h ago");
    expect(facts(review("1", "waitingForAuthor", { verdict: "changesRequested" }))).toBe("you asked for changes");
  });

  it("says how many approve, whether the user does, and why that is not enough", () => {
    const line = (given: number, required: number | null, enough: boolean, by_me = false) => approvalsLine({ given, required, enough, by_me });
    expect(line(0, null, false)).toBe("0 approvals");
    expect(line(1, null, true, true)).toBe("1 approval · you approved");
    expect(line(1, 2, false)).toBe("1 of 2 approvals");
    expect(line(2, 2, false)).toBe("2 of 2 approvals · a rule waits for somebody else's");
  });

  it("is found by the words it shows, and a link is not a filter", () => {
    const [entry] = entriesOf(listed([review("128", "other", { title: "Retry failed webhooks" })]));
    expect(matches(entry!, "webhooks alice")).toBe(true);
    expect(matches(entry!, "!128")).toBe(true);
    expect(matches(entry!, "webhooks bob")).toBe(false);
    expect(isLink(" https://git.example/shop/api/-/merge_requests/128 ")).toBe(true);
    expect(isLink("retry https://git.example")).toBe(false);
  });
});

describe("troubles", () => {
  it("of one server stand beside the others' reviews", () => {
    const result = listed(
      [review("1", "mine")],
      [
        { url: "https://a", name: "a", problem: { kind: "setup", message: "No token for a." } },
        { url: "https://b", name: "b", note: "Only the latest." },
      ],
    );
    expect(troublesOf(result)).toEqual([{ plugin: "forge", server: "a", kind: "setup", message: "No token for a." }]);
    expect(notesOf(result)).toEqual(["b: Only the latest."]);
    expect(needsSetup(result)).toBe(false);
    expect(entriesOf(result)).toHaveLength(1);
  });

  it("are a matter of setting up only when nothing else was asked", () => {
    const setup = { url: "https://a", name: "a", problem: { kind: "setup" as const, message: "No token." } };
    expect(needsSetup(listed([], [setup]))).toBe(true);
    expect(needsSetup(listed([]))).toBe(false);
  });

  it("of the plugin itself are told too", () => {
    const result = { sources: [{ plugin: "forge", info, error: "it crashed", servers: [], reviews: [] }] };
    expect(troublesOf(result)).toEqual([{ plugin: "forge", kind: "trouble", message: "Forge: it crashed" }]);
  });
});

describe("starting", () => {
  const detail = { state: "open", summary: review("1", "waitingForMe") } as ReviewDetail;

  it("says up front what is in the way", () => {
    const repository = { kind: "toClone" as const, dir: "/data/reviews" };
    expect(startBlocker({ review: detail, repository }, true)).toBeNull();
    expect(startBlocker({ review: detail, repository: { kind: "missing", reason: "Nothing can clone it." } }, true)).toBe("Nothing can clone it.");
    expect(startBlocker({ review: { ...detail, state: "merged" }, repository }, true)).toContain("merged already");
    expect(startBlocker({ review: detail, repository }, false)).toContain("no agent");
  });

  it("says what it makes and where", () => {
    const place = (repository: ReviewRepository) => startPlace({ review: detail, repository });
    expect(place({ kind: "project", dir: "/src/api" })).toEqual({ text: expect.stringContaining("your project's"), path: "/src/api" });
    expect(place({ kind: "toClone", dir: "/data/reviews" })).toEqual({ text: expect.stringContaining("First clones shop/api"), path: "/data/reviews" });
    expect(place({ kind: "cloned", dir: "/data/reviews/api-1/api.git" })?.text, "also while it is being cloned").toBe("Uses qcc's clone of shop/api, in");
    expect(place({ kind: "missing", reason: "" })).toBeNull();
  });

  it("looks again where the repository is unless a project has it", () => {
    const changes = (kind: "project" | "cloned" | "toClone", useProjects = true) =>
      placeMayChange({ review: detail, repository: { kind, dir: "/x" } }, useProjects);
    expect([changes("project"), changes("cloned"), changes("toClone"), changes("project", false)]).toEqual([false, true, true, true]);
  });

  it("finds the thread opened before, unless it is archived", () => {
    const thread = (id: string, more: object) => ({ id, created_at: 1, review: { plugin: "forge", id: "1" }, ...more }) as Thread;
    const threads = { a: thread("a", { archived: true }), b: thread("b", {}), c: thread("c", { review: null }) };
    expect(threadOf(threads, { plugin: "forge", id: "1" })?.id).toBe("b");
    expect(threadOf(threads, { plugin: "other", id: "1" })).toBeUndefined();
  });
});

describe("the tree of files", () => {
  const file = (path: string, additions: number | null = 1) => ({ path, kind: "modified" as const, additions, deletions: 0 });

  it("joins folders that hold only a folder and keeps the order of the diff", () => {
    const tree = reviewTree([
      file("README.md"),
      file("src/webhooks/db/a.sql"),
      file("src/webhooks/retry.ts", 40),
      file("test/x.ts"),
    ]);
    expect(tree.map((node) => node.name)).toEqual(["README.md", "src/webhooks", "test"]);
    const folder = tree[1];
    if (folder?.type !== "folder") throw new Error("not a folder");
    expect(folder.path).toBe("src/webhooks");
    expect(folder.children.map((node) => node.name)).toEqual(["db", "retry.ts"]);
    expect(linesOf(folder.files)).toEqual({ additions: 41, deletions: 0 });
  });

  it("counts as viewed only files that are still in the change", () => {
    expect(viewedCount([file("a"), file("b")], new Set(["a", "gone"]))).toBe(1);
  });
});

describe("the reader", () => {
  it("asks once at a time, keeps the last answer when asking fails, and knows its age", async () => {
    let now = 0;
    let asked = 0;
    let fail = false;
    const reader = new ReviewsReader({
      now: () => now,
      list: async () => {
        asked += 1;
        if (fail) throw new Error("not connected");
        return listed([review("1", "mine")]);
      },
      get: async () => Promise.reject(new Error("unused")),
    });
    await Promise.all([reader.refresh("involvingMe"), reader.refresh("involvingMe")]);
    expect(asked).toBe(1);
    now = 10;
    await reader.refresh("involvingMe", { maxAge: 60 });
    expect(asked).toBe(1);
    fail = true;
    now = 100;
    await reader.refresh("involvingMe", { maxAge: 60 });
    const list = reader.getState().lists.involvingMe;
    expect(list).toMatchObject({ error: "not connected", loading: false, at: 0 });
    expect(entriesOf(list.result)).toHaveLength(1);
    expect(reader.getState().lists.inProjects.result).toBeNull();
  });

  it("reads one again only once it has changed or when told to", async () => {
    let asked = 0;
    const reader = new ReviewsReader({
      list: async () => listed([]),
      get: async () => {
        asked += 1;
        return { review: { summary: review("1", "mine") } as ReviewDetail, repository: { kind: "project", dir: "/src/api" } };
      },
    });
    const ref = { plugin: "forge", id: "1" };
    await reader.open(ref, "5");
    await reader.open(ref, "5");
    await reader.open(ref, null);
    expect(asked).toBe(1);
    await reader.open(ref, "6");
    expect(asked).toBe(2);
    await reader.open(ref, "6", true);
    expect(asked).toBe(3);
  });

  it("takes an approval for a change though the time of the update stays", () => {
    const stamp = (more: Partial<ReviewSummary>) => stampOf(review("1", "waitingForMe", more));
    const none = { given: 0, required: 1, enough: false, by_me: false };
    const stamps = [{}, { approvals: none }, { approvals: { given: 1, required: 1, enough: true, by_me: true } }].map(stamp);
    expect(new Set(stamps).size).toBe(3);
    expect(stamp({ approvals: { ...none } })).toBe(stamps[1]);
  });
});
