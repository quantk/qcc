import { describe, expect, it } from "vitest";

import { quoteMarkdown } from "./quote";

describe("quoteMarkdown", () => {
  it("puts every line behind a quote mark", () => {
    expect(quoteMarkdown("one\ntwo")).toBe("> one\n> two");
  });

  it("keeps blank lines inside the quote as bare marks", () => {
    expect(quoteMarkdown("one\n\ntwo")).toBe("> one\n>\n> two");
  });

  it("drops blank lines at the edges and trailing spaces", () => {
    expect(quoteMarkdown("\n\n  one  \ntwo\t\n\n")).toBe(">   one\n> two");
  });

  it("reads Windows and old Mac line ends", () => {
    expect(quoteMarkdown("one\r\ntwo\rthree")).toBe("> one\n> two\n> three");
  });

  it("quotes nothing for whitespace", () => {
    expect(quoteMarkdown(" \n\t\n")).toBe("");
  });
});
