import { describe, expect, it } from "vitest";

import { insertAt, insertIntoComposer, listenComposer, readDraft, saveDraft } from "./composerInput";

describe("insertAt", () => {
  it("puts text at the caret with spaces where words would run together", () => {
    expect(insertAt("", 0, 0, "hello")).toEqual({ text: "hello", caret: 5 });
    expect(insertAt("fix", 3, 3, "the tests")).toEqual({ text: "fix the tests", caret: 13 });
    expect(insertAt("please now", 6, 6, "rebase")).toEqual({ text: "please rebase now", caret: 13 });
    expect(insertAt("ok ", 3, 3, "go")).toEqual({ text: "ok go", caret: 5 });
  });

  it("leaves punctuation and line ends alone", () => {
    expect(insertAt("done.", 4, 4, "and pushed")).toEqual({ text: "done and pushed.", caret: 15 });
    expect(insertAt("first\n", 6, 6, "second")).toEqual({ text: "first\nsecond", caret: 12 });
    expect(insertAt("word", 4, 4, ", then more")).toEqual({ text: "word, then more", caret: 15 });
  });

  it("replaces the selection", () => {
    expect(insertAt("run the old tests", 8, 11, "new")).toEqual({ text: "run the new tests", caret: 11 });
  });

  it("keeps the caret inside the text", () => {
    expect(insertAt("abc", 10, 12, "d")).toEqual({ text: "abc d", caret: 5 });
  });
});

describe("the composer channel", () => {
  it("hands text to the drawn composer", () => {
    const texts: string[] = [];
    const stop = listenComposer("t1", (text) => texts.push(text));
    insertIntoComposer("t1", "spoken");
    insertIntoComposer("t1", "");
    expect(texts).toEqual(["spoken"]);
    stop();
  });

  it("keeps text in the draft while no composer is drawn", () => {
    saveDraft("t2", "draft");
    insertIntoComposer("t2", "spoken");
    expect(readDraft("t2")).toBe("draft spoken");
  });
});
