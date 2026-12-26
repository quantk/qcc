import { describe, expect, it } from "vitest";

import { type Note, composeMessage } from "./notes";
import { parseQuoted, replyQuoting } from "./sentMessage";

function note(quote: string, text: string): Note {
  return { id: quote, entryKey: "1", quote, fragment: true, text };
}

describe("parseQuoted", () => {
  it("reads back what cards send", () => {
    const message = composeMessage([note("alpha\n\nbeta", "Why?\n\nReally?"), note("gamma", "")], "Go on.");
    expect(parseQuoted(message)).toEqual({
      pairs: [
        { quote: "alpha\n\nbeta", answer: "Why?\n\nReally?" },
        { quote: "gamma", answer: "" },
      ],
      tail: "Go on.",
    });
  });

  it("reads cards sent without other text", () => {
    expect(parseQuoted(composeMessage([note("a", "one"), note("b", "two")], ""))).toEqual({
      pairs: [
        { quote: "a", answer: "one" },
        { quote: "b", answer: "two" },
      ],
      tail: "",
    });
  });

  it("keeps everything after the rule in the tail, quotes and rules too", () => {
    const tail = "See:\n\n> mine\n\n---\n\nend";
    expect(parseQuoted(composeMessage([note("a", "one")], tail))?.tail).toBe(tail);
  });

  it("does not split an answer at a quote inside its code", () => {
    const answer = "```\n\n> prompt\n\n---\n\n```";
    expect(parseQuoted(composeMessage([note("a", answer)], ""))?.pairs).toEqual([{ quote: "a", answer }]);
  });

  it("keeps a rule that is not set apart in the answer", () => {
    expect(parseQuoted("> a\n\nTitle\n---")?.pairs[0]!.answer).toBe("Title\n---");
  });

  it("reads a reply quoted by hand", () => {
    expect(parseQuoted("> a\n\nfine by me")).toEqual({ pairs: [{ quote: "a", answer: "fine by me" }], tail: "" });
  });

  it("leaves other messages as written", () => {
    expect(parseQuoted("hello")).toBeNull();
    expect(parseQuoted("look:\n\n> a\n\nb")).toBeNull();
    expect(parseQuoted("> a\ncontinued")).toBeNull();
    expect(parseQuoted("")).toBeNull();
  });
});

describe("replyQuoting", () => {
  const replies = [
    { key: "1", text: "I would **use a mutex** around the [cache](src/cache.rs)." },
    { key: "2", text: "It `retries` three times." },
    { key: "3", text: "It retries three times, again." },
  ];

  it("finds what was selected through the markdown around it", () => {
    expect(replyQuoting(replies, "use a mutex around the cache")).toBe("1");
  });

  it("takes the latest reply that says it", () => {
    expect(replyQuoting(replies, "retries three times")).toBe("3");
  });

  it("finds a quote cut short", () => {
    expect(replyQuoting(replies, "I would **use a mutex** …")).toBe("1");
  });

  it("finds nothing for what no reply says", () => {
    expect(replyQuoting(replies, "a channel")).toBeNull();
    expect(replyQuoting(replies, "…")).toBeNull();
  });
});
