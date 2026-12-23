import { describe, expect, it } from "vitest";

import { fenceLanguage, fenceSource, smallEnoughToHighlight } from "./codeBlocks";

describe("fenceLanguage", () => {
  it("reads the language of a fence", () => {
    expect(fenceLanguage(["language-rust"])).toBe("rust");
    expect(fenceLanguage("language-c++")).toBe("c++");
  });

  it("is null without one", () => {
    expect(fenceLanguage(undefined)).toBeNull();
    expect(fenceLanguage([])).toBeNull();
    expect(fenceLanguage(["language-"])).toBeNull();
  });
});

describe("fenceSource", () => {
  it("drops only the parser's line break", () => {
    expect(fenceSource("a\nb\n")).toBe("a\nb");
    expect(fenceSource("a\n\n")).toBe("a\n");
    expect(fenceSource("\ta  \n")).toBe("\ta  ");
  });
});

describe("smallEnoughToHighlight", () => {
  it("takes an ordinary block", () => {
    expect(smallEnoughToHighlight("")).toBe(true);
    expect(smallEnoughToHighlight("let a = 1;\n".repeat(2000))).toBe(true);
  });

  it("refuses too many lines, too much text and a very long line", () => {
    expect(smallEnoughToHighlight("x\n".repeat(3001))).toBe(false);
    expect(smallEnoughToHighlight(`${"x".repeat(1000)}\n`.repeat(101))).toBe(false);
    expect(smallEnoughToHighlight(`a\n${"x".repeat(2001)}`)).toBe(false);
  });
});
