import { describe, expect, it } from "vitest";

import { cleanupText, cloneDays, daysOffered, fateText, usedText, usesProjects, withClones } from "./reviewClones";

const HOUR = 3_600_000;
const NOW = new Date(2026, 11, 29, 12).getTime();

describe("the settings of clones", () => {
  it("are absent while they say what holds anyway", () => {
    const changed = withClones({}, { use_projects: false, delete_worktrees: "never", delete_clones_after: 0 });
    expect(changed.reviews).toEqual({ use_projects: false, delete_worktrees: "never", delete_clones_after: 0 });
    expect([usesProjects(changed), cloneDays(changed)]).toEqual([false, 0]);
    const back = withClones(changed, { use_projects: true, delete_worktrees: "ended", delete_clones_after: 30 });
    expect(back.reviews).toEqual({ use_projects: null, delete_worktrees: null, delete_clones_after: null });
    expect([usesProjects(back), cloneDays(back)]).toEqual([true, 30]);
  });

  it("offer the days set elsewhere too, and never", () => {
    expect(daysOffered(30).map(({ value }) => value)).toEqual(["7", "14", "30", "90", "180", "0"]);
    expect(daysOffered(1)[0]).toEqual({ value: "1", label: "Unused for 1 day" });
    expect(daysOffered(0).at(-1)).toEqual({ value: "0", label: "Never" });
  });
});

describe("a clone", () => {
  it("was used by the days of the calendar", () => {
    expect([1, 13, 36, 24 * 34].map((hours) => usedText(NOW - hours * HOUR, NOW))).toEqual([
      "used today",
      "used yesterday",
      "used yesterday",
      "used 34 days ago",
    ]);
  });

  it("stands out once it goes with the next cleanup", () => {
    expect(fateText({ kind: "due", at: NOW - 1 }, NOW)).toEqual({ text: "will be deleted", going: true });
    expect(fateText({ kind: "due", at: NOW + 5 * HOUR }, NOW)).toEqual({ text: "deleted in 5 hours", going: false });
    expect(fateText({ kind: "due", at: NOW + 72 * HOUR }, NOW).text).toBe("deleted in 3 days");
    expect(fateText({ kind: "kept", reason: "it is yours" }, NOW).text).toBe("kept");
  });
});

describe("a cleanup", () => {
  it("tells what went, what stayed and who was silent", () => {
    const review = { thread_id: "t", label: "!1", repository: "shop/api" };
    const { summary, notes } = cleanupText({
      archived: [review],
      deleted: ["shop/web", "shop/mobile"],
      freed: 3 * 1024 * 1024,
      kept: ["!2 (shop/api): uncommitted changes"],
      unanswered: ["GitLab: no answer"],
    });
    expect(summary).toBe("Deleted 1 worktree and 2 clones, 3.0 MB freed.");
    expect(notes).toEqual(["Kept: !2 (shop/api): uncommitted changes", "No answer, so its reviews stay: GitLab: no answer"]);
    expect(cleanupText({ archived: [], deleted: [], freed: 0, kept: [], unanswered: [] }).summary).toBe("Nothing to delete.");
  });
});
