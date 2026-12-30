import { describe, expect, it } from "vitest";

import type { ThreadEvent } from "../api/protocol.gen";
import { applyOutput, dropFinished, lastLine, outputsFrom, settledLines, shownOutput, withThread, withoutEscapes } from "./liveOutput";

const printed = (text: string, skipped = 0, at?: number) => ({ text, skipped, at });

describe("the outputs of running commands", () => {
  it("start from the tail the daemon kept and grow by what arrives", () => {
    let outputs = outputsFrom([{ item_id: "itm_1", text: "a\n", skipped_lines: 3, at: 1000 }]);
    outputs = applyOutput(outputs, { item_id: "itm_1", text: "b\n" });
    outputs = applyOutput(outputs, { item_id: "itm_2", text: "x" });
    expect(outputs).toEqual({ itm_1: printed("a\nb\n", 3), itm_2: printed("x") });
  });

  it("know when each last printed", () => {
    let outputs = outputsFrom([
      { item_id: "itm_1", text: "a\n", at: 1000 },
      { item_id: "itm_2", text: "x", at: 1000 },
    ]);
    outputs = applyOutput(outputs, { item_id: "itm_1", text: "b\n" }, 2000);
    expect(outputs).toEqual({ itm_1: printed("a\nb\n", 0, 2000), itm_2: printed("x", 0, 1000) });
  });

  it("are replaced whole when the daemon let their start go", () => {
    const outputs = applyOutput({ itm_1: printed("a\nb\n") }, { item_id: "itm_1", text: "b\n", skipped_lines: 1 });
    expect(outputs).toEqual({ itm_1: printed("b\n", 1) });
    expect(applyOutput(outputs, { item_id: "itm_1", text: "c", skipped_lines: 0 })).toEqual({ itm_1: printed("c") });
  });

  it("go once the item carries its output itself", () => {
    const outputs = { itm_1: printed("a"), itm_2: printed("b") };
    const done = { type: "item/completed", item: { id: "itm_1" } } as unknown as ThreadEvent;
    expect(dropFinished(outputs, [done])).toEqual({ itm_2: printed("b") });
    expect(dropFinished(outputs, [])).toBe(outputs);
  });

  it("keep no empty threads", () => {
    const all = withThread({}, "thr_1", { itm_1: printed("a") });
    expect(withThread(all, "thr_1", {})).toEqual({});
    expect(withThread(all, "thr_2", null)).toBe(all);
  });
});

describe("the last line", () => {
  it("is the latest one with anything on it, without colors", () => {
    expect(lastLine("one\n\x1b[32mtwo\x1b[0m\n\n  \n")).toBe("two");
    expect(lastLine("\n\n")).toBeNull();
    expect(lastLine(`first\n${"\n".repeat(5000)}`)).toBe("first");
    // From where it begins, also when that is far back.
    expect(lastLine(`first\nlast ${"x".repeat(9000)}\n`)).toBe(`last ${"x".repeat(395)}`);
  });

  it("is where a progress bar stands now", () => {
    expect(lastLine("start\n 10%\r 50%\r 90%")).toBe("90%");
    expect(lastLine(" 10%\r100%\r")).toBe("100%");
  });
});

describe("what is shown of an output", () => {
  it("is all of a short one", () => {
    expect(shownOutput(printed("a\nb\n"))).toEqual({ text: "a\nb", lines: 2, before: 0 });
    expect(shownOutput(printed(""))).toEqual({ text: "", lines: 0, before: 0 });
  });

  it("is the end of a long one, counting what is before", () => {
    const limits = { lines: 2, chars: 100 };
    expect(shownOutput(printed("a\nb\nc\nd\n", 10), limits)).toEqual({ text: "c\nd", lines: 14, before: 12 });
    expect(shownOutput(printed("aaaa\nbb\ncc"), { lines: 9, chars: 5 })).toEqual({ text: "bb\ncc", lines: 3, before: 1 });
    expect(shownOutput(printed("abcdef"), { lines: 9, chars: 3 })).toEqual({ text: "def", lines: 1, before: 0 });
  });

  it("keeps blank lines", () => {
    expect(shownOutput(printed("\n\na\n\nb\n"))).toEqual({ text: "\n\na\n\nb", lines: 5, before: 0 });
  });

  it("takes line ends of any kind", () => {
    expect(settledLines("a\r\nb\rc\r\n")).toBe("a\nc\n");
  });

  it("loses links and titles of a terminal too", () => {
    expect(withoutEscapes("\x1b]8;;https://x.y\x07link\x1b]8;;\x07 \x1b[1;31mred\x1b[0m")).toBe("link red");
  });
});
