import { describe, expect, it } from "vitest";

import type { ReviewApprovals, ReviewSummary } from "../api/protocol.gen";
import { type FilterId, type ReviewFilters, filterGroups, filtered, pickedFilters, readFilters, toggleFilter } from "./reviewFilters";
import { type ReviewEntry, matches } from "./reviews";

const info = { name: "Forge", mark: "FG", noun: "merge request" };

function entry(id: string, more: Partial<ReviewSummary> = {}): ReviewEntry {
  return {
    plugin: "forge",
    source: info,
    review: {
      id,
      server: "https://git.example",
      label: id,
      title: `Change ${id}`,
      url: "",
      repository: "shop/api",
      author: "alice",
      standing: "waitingForMe",
      updated_at: 1,
      ...more,
    },
  };
}

const by = (given: number, enough: boolean, by_me: boolean | null, required: number | null = null): ReviewApprovals => ({ given, enough, by_me, required });

const LIST = [
  entry("a", { approvals: by(2, true, true, 2), checks: "passed" }),
  entry("b", { approvals: by(1, false, false, 2), checks: "failed", author: "bob" }),
  entry("c", { approvals: by(0, false, false), checks: "running", draft: true, repository: "shop/web" }),
  entry("d", { author: "carol", repository: "shop/web" }),
  entry("e", { approvals: by(0, false, false), checks: "passed", standing: "mine", author: "me" }),
];

const shown = (filters: ReviewFilters, list = LIST) => filtered(list, filters).map(({ review }) => review.id).join("");
const groups = (filters: ReviewFilters = {}, all = LIST, found = all) => filterGroups(all, found, filters);
const offered = (id: FilterId, filters: ReviewFilters = {}, all = LIST, found = all) =>
  groups(filters, all, found)
    .find((group) => group.id === id)
    ?.choices.map(({ label, count, picked }) => `${picked ? "*" : ""}${label} ${count}`);

describe("a filter", () => {
  it("by approvals leaves out a review the server says nothing of, whichever is picked", () => {
    expect(shown({ approvals: ["approved"] })).toBe("a");
    expect(shown({ approvals: ["waiting"] })).toBe("bce");
    expect(shown({ approvals: ["approved", "waiting"] })).toBe("abce");
  });

  it("by the user's own approval passes over the user's own reviews", () => {
    expect(shown({ myApproval: ["given"] })).toBe("a");
    expect(shown({ myApproval: ["missing"] })).toBe("bc");
    const untold = entry("x", { approvals: by(1, true, null) });
    expect(shown({ myApproval: ["missing"] }, [untold])).toBe("");
  });

  it("by checks, repository, author and drafts", () => {
    expect(shown({ checks: ["failed", "running"] })).toBe("bc");
    expect(shown({ checks: ["none"] })).toBe("d");
    expect(shown({ repository: ["shop/web"] })).toBe("cd");
    expect(shown({ author: ["bob", "carol"] })).toBe("bd");
    expect(shown({ drafts: ["hidden"] })).toBe("abde");
    expect(shown({ drafts: ["only"] })).toBe("c");
    expect(shown({})).toBe("abcde");
  });

  it("adds up inside itself and narrows the others", () => {
    expect(shown({ checks: ["passed", "failed"], approvals: ["waiting"] })).toBe("be");
    expect(shown({ checks: ["passed", "failed"], approvals: ["waiting"], author: ["bob"] })).toBe("b");
    expect(shown({ checks: ["passed"], author: ["bob"] })).toBe("");
  });
});

describe("the menu", () => {
  it("offers what is in the list, with how many each choice shows next to the other filters", () => {
    expect(offered("checks")).toEqual(["Passed 2", "Failed 1", "Running 1", "None 1"]);
    expect(offered("author")).toEqual(["alice 2", "bob 1", "carol 1", "me 1"]);
    expect(offered("author", { checks: ["passed"] })).toEqual(["alice 1", "bob 0", "carol 0", "me 1"]);
    expect(offered("checks", { checks: ["passed"] }), "its own choice does not count").toEqual(["*Passed 2", "Failed 1", "Running 1", "None 1"]);
    expect(offered("drafts")).toEqual(["Hide drafts 4", "Only drafts 1"]);
  });

  it("counts among what the search leaves", () => {
    const found = LIST.filter((one) => matches(one, "shop/web"));
    expect(offered("author", {}, LIST, found)).toEqual(["alice 1", "bob 0", "carol 1", "me 0"]);
  });

  it("leaves out a filter that tells nothing apart", () => {
    const same = [entry("a"), entry("b")];
    expect(groups({}, same)).toEqual([]);
    expect(groups({}, [])).toEqual([]);
    const told = [entry("a", { approvals: by(1, true, false) }), entry("b")];
    expect(offered("approvals", {}, told), "one is known, the other is not").toEqual(["Approved 1"]);
  });

  it("keeps what is picked though the list has it no more", () => {
    expect(offered("author", { author: ["gone"] })).toEqual(["alice 2", "bob 1", "carol 1", "*gone 0", "me 1"]);
    expect(offered("repository", { repository: ["old/place"] }, [])).toEqual(["*old/place 0"]);
    expect(offered("checks", { checks: ["stopped"] }, [])).toEqual(["*Stopped 0"]);
  });
});

describe("picking", () => {
  it("puts on and takes off one at a time, and drafts are one or the other", () => {
    let filters: ReviewFilters = {};
    filters = toggleFilter(filters, "author", "alice");
    filters = toggleFilter(filters, "author", "bob");
    filters = toggleFilter(filters, "drafts", "hidden");
    filters = toggleFilter(filters, "drafts", "only");
    expect(filters).toEqual({ author: ["alice", "bob"], drafts: ["only"] });
    expect(pickedFilters(filters).map(({ title, text }) => [title, text])).toEqual([
      [null, "Only drafts"],
      ["Author", "alice"],
      ["Author", "bob"],
    ]);
    filters = toggleFilter(filters, "author", "alice");
    filters = toggleFilter(filters, "drafts", "only");
    filters = toggleFilter(filters, "author", "bob");
    expect(filters).toEqual({});
  });

  it("is remembered by tab, without what this version does not know", () => {
    const saved = { forMe: { author: ["alice"], drafts: ["hidden"] }, mine: {}, all: { checks: ["failed", "none"] } };
    expect(readFilters(JSON.parse(JSON.stringify(saved)))).toEqual(saved);
    const nothing = { forMe: {}, mine: {}, all: {} };
    expect(readFilters(null)).toEqual(nothing);
    expect(readFilters("?")).toEqual(nothing);
    expect(
      readFilters({ forMe: { checks: ["exploded", "failed", 3], label: ["bug"], drafts: ["only", "hidden"], author: "alice" }, mine: null }),
    ).toEqual({ ...nothing, forMe: { checks: ["failed"], drafts: ["only"] } });
  });
});
