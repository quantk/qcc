import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import type { KeptDiscussions, Thread } from "../api/protocol.gen";
import { reviewThreads } from "./reviewThreads";

type Fixture = { review: Thread; questions: Thread[]; kept: KeptDiscussions; threads: { names: string[]; status: string }[] };
const fixture = JSON.parse(readFileSync(new URL("../../../../crates/qcc-daemon/fixtures/review-threads.json", import.meta.url), "utf8")) as Fixture;

describe("the threads of a review", () => {
  it("are put together as the daemon does it for its agents", () => {
    const { review, questions, kept, threads } = fixture;
    const here = reviewThreads({ review, questions, kept }).map(({ names, status }) => ({ names: [...names], status }));
    const byName = (a: { names: string[] }, b: { names: string[] }) => (a.names[0]! < b.names[0]! ? -1 : 1);
    expect(here.toSorted(byName)).toEqual(threads.toSorted(byName));
  });
});
