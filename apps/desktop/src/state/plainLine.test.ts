import { describe, expect, it } from "vitest";

import type { Thread } from "../api/protocol.gen";
import { plainLine } from "./plainLine";
import { activityText, childStatus } from "./selectors";
import { lastAction } from "./subthreads";

describe("a line of Markdown as a preview", () => {
  it.each([
    ["Fixed `parse()` in **src/a.rs** and _all_ its *callers*.", "Fixed parse() in src/a.rs and all its callers."],
    ["## Summary", "Summary"],
    ["- [x] ~~Old~~ done", "Old done"],
    ["2. Then the tests", "Then the tests"],
    ["> Quoted, with a [link](https://example.com/a) and ![a chart](chart.png)", "Quoted, with a link and a chart"],
    ["| Check | Result |", "Check · Result"],
    ["```rust", ""],
    ["---", ""],
    ["Run `cargo test -- --exact a_b_c` on src/*.rs only", "Run cargo test -- --exact a_b_c on src/*.rs only"],
    ["Keep `**kwargs` and `<T>` as they are, and Vec<String> too", "Keep **kwargs and <T> as they are, and Vec<String> too"],
  ])("reads %j", (markdown, shown) => {
    expect(plainLine(markdown)).toBe(shown);
  });

  // The daemon cuts the line at 200 characters, wherever that falls.
  it.each([
    ["**Done: every test pas", "Done: every test pas"],
    ["The fix is in `crates/qcc-dae", "The fix is in crates/qcc-dae"],
    ["See [the report](https://example.com/a/very/lo", "See the report"],
    ["It is ~~no longer", "It is no longer"],
  ])("drops the marks of %j, cut short", (markdown, shown) => {
    expect(plainLine(markdown)).toBe(shown);
  });
});

describe("what a thread said, on a card, a row and a chip", () => {
  const thread = (detail: string, state: Partial<Thread> = {}) =>
    ({
      id: "thr_a",
      cwd: "/w",
      last_turn_status: "completed",
      activity: { kind: "agentMessage", detail, status: "completed" },
      ...state,
    }) as Thread;

  it("shows no Markdown once it is done", () => {
    const done = thread("Added `--json` to **qcc list**");
    expect(childStatus(done)).toBe("Added --json to qcc list");
    expect(lastAction(done)).toBe("Added --json to qcc list");
    expect(activityText(done)).toBe("Added --json to qcc list");
  });

  it("says Done when the reply starts with a code block", () => {
    expect(childStatus(thread("```sh"))).toBe("Done");
    expect(lastAction(thread("```sh"))).toBe("Done");
  });

  it("leaves a command as it is", () => {
    const running = thread("", { status: "active", activity: { kind: "command", detail: "rg '**bold**' `pwd`", status: "pending" } });
    expect(activityText(running)).toBe("Run rg '**bold**' `pwd`");
  });
});
