import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { describe, expect, it } from "vitest";

import { markdownChunks } from "./markdownChunks";

const html = (text: string) => renderToStaticMarkup(createElement(ReactMarkdown, { remarkPlugins: [remarkGfm] }, text));
const inChunks = (text: string) => markdownChunks(text).map(html).filter((part) => part !== "").join("\n");

const LONG = "A paragraph with `code`, **bold** and a [link](https://example.com), длинный и на двух языках. ".repeat(5);
const PIECES = [
  LONG,
  `# ${LONG}`,
  "Setext\n===",
  `- one\n- two\n\n- three, loose\n\n  a paragraph of its own\n\n      code in the item`,
  "1. first\n\n   ```ts\n   const a = 1;\n\n   text\n   ```\n2. second",
  "- item\n\n  ```\n  never closed in the item\n\nBack at the margin",
  "```ts\nconst a = 1;\n\nLooks like text\n\n# and a heading\n```",
  "````md\n```\ninner\n```\n\nStill inside\n````",
  "~~~\n```\n\nText\n~~~",
  "``` not a fence ``` because of the ticks",
  "| A | B |\n| --- | --- |\n| 1 | 2 |\n\nAfter a table",
  "> a quote\n\n> another\nlazy line\n\n>   - with a list",
  "<div>\nhtml\n\ntext\n</div>",
  "    indented code\n\n    more of it",
  "***",
  "Text\r\n\r\nwith other line breaks\r\n",
  "* * *\n\n+ plus\n\n12) twelve",
];

/** The same numbers on every run. */
function numbers(seed: number) {
  let state = seed;
  return (below: number) => {
    state = (state * 1103515245 + 12345) % 2147483648;
    return Math.floor((state / 2147483648) * below);
  };
}

describe("markdown in chunks", () => {
  it("draws what the whole text does, however its blocks follow each other", () => {
    const pick = numbers(7);
    let cut = 0;
    for (let round = 0; round < 200; round++) {
      const text = Array.from({ length: 14 }, () => PIECES[pick(3) === 0 ? 0 : pick(PIECES.length)]).join(pick(5) === 0 ? "\n" : "\n\n");
      if (markdownChunks(text).length > 1) cut++;
      expect(inChunks(text)).toBe(html(text));
    }
    // Many of them have code in a list, after which the text is left whole.
    expect(cut).toBeGreaterThan(40);
  });

  it("keeps the chunks before the last as text arrives", () => {
    const text = [LONG, LONG, LONG, PIECES[6], LONG, LONG, PIECES[3], LONG, LONG, LONG].join("\n\n");
    let before = markdownChunks("");
    for (let length = 0; length <= text.length; length += 7) {
      const now = markdownChunks(text.slice(0, length));
      expect(now.join("")).toBe(text.slice(0, length));
      expect(now.slice(0, before.length - 1)).toEqual(before.slice(0, -1));
      before = now;
    }
    expect(before.length).toBeGreaterThan(2);
  });

  it("leaves whole what refers across the text", () => {
    const paragraphs = Array.from({ length: 12 }, () => LONG).join("\n\n");
    expect(markdownChunks(paragraphs).length).toBeGreaterThan(1);
    for (const end of ["[a]: https://example.com", "[^1]: a note", "<!-- a\n\ncomment -->"]) {
      expect(markdownChunks(`${paragraphs}\n\n${end}`)).toHaveLength(1);
    }
  });
});
