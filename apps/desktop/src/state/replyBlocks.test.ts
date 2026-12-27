// @vitest-environment jsdom
import { createElement } from "react";
import { flushSync } from "react-dom";
import { type Root, createRoot } from "react-dom/client";
import { afterEach, expect, it } from "vitest";

import { DOM } from "../modules/timeline/replyDom";
import { Markdown } from "../ui/kit";
import { HAST, blocksIn, codeIn, sourceBlocks, wordsOf } from "./replyBlocks";

window.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} }) as unknown as MediaQueryList;

const REPLY = `# Возвраты

Первый абзац с **жирным** и \`a.rs\`
на двух строках.

- пункт один
- пункт два
  - вложенный
    продолжение
  - ещё один
- [x] сделано

1. Свободный пункт.

   Второй абзац пункта.

   \`\`\`sh
   ls -la
   \`\`\`
2. Конец.

> Цитата. Она одна.
>
> - и список в ней

\`\`\`rust
fn main() {
    ok();
}
\`\`\`

\`\`\`mermaid
graph TD; A-->B
\`\`\`

| a | b |
| - | - |
| 1 | 2 |

---

<b>html</b> как текст

Последний.
`;

const texts = (text: string) => sourceBlocks(text).map((block) => wordsOf(block.nodes, HAST).text.trim().replace(/\n+/g, "\n"));

const roots: Root[] = [];
afterEach(() => roots.splice(0).forEach((root) => root.unmount()));

function drawn(text: string) {
  const page = document.createElement("div");
  const root = createRoot(page);
  roots.push(root);
  flushSync(() => root.render(createElement(Markdown, { text })));
  return blocksIn([...page.querySelector(".markdown")!.childNodes], DOM);
}

it("takes a reply apart, a list item without what is nested in it", () => {
  expect(texts(REPLY)).toEqual([
    "Возвраты",
    "Первый абзац с жирным и a.rs на двух строках.",
    "пункт один",
    "пункт два",
    "вложенный продолжение",
    "ещё один",
    "сделано",
    "Свободный пункт.",
    "Второй абзац пункта.",
    "ls -la",
    "Конец.",
    "Цитата. Она одна.\nи список в ней",
    "fn main() {     ok(); }",
    "graph TD; A-->B",
    expect.stringContaining("1"),
    "<b>html</b> как текст",
    "Последний.",
  ]);
});

it("finds the same blocks in what is drawn", () => {
  const long = `${REPLY}\n${"Абзац, чтобы ответ стал длинным и читался по частям. ".repeat(40)}\n\n`.repeat(3);
  for (const text of [REPLY, long]) {
    const source = sourceBlocks(text);
    const page = drawn(text);
    expect(page.map((block) => block.kind)).toEqual(source.map((block) => block.kind));
    page.forEach((block, index) => {
      if (block.kind === "text") expect(wordsOf(block.nodes, DOM).text.trim()).toBe(wordsOf(source[index]!.nodes, HAST).text.trim());
    });
  }
});

it("copies code without its fence and the rest as it was written", () => {
  const source = sourceBlocks(REPLY).map((block) => block.source);
  expect(source[1]).toBe("Первый абзац с **жирным** и `a.rs`\nна двух строках.");
  expect(source.slice(3, 5)).toEqual(["пункт два", "вложенный\nпродолжение"]);
  expect(source[9]).toBe("ls -la");
  expect(source[11]).toBe("> Цитата. Она одна.\n>\n> - и список в ней");
  expect(source.slice(12, 15)).toEqual(["fn main() {\n    ok();\n}", "graph TD; A-->B", "| a | b |\n| - | - |\n| 1 | 2 |"]);
});

it("knows where the code of a paragraph is", () => {
  const words = wordsOf(sourceBlocks("Run `a.b c` now")[0]!.nodes, HAST);
  expect(codeIn(words).map(({ start, end }) => words.text.slice(start, end))).toEqual(["a.b c"]);
});

it("keeps the blocks before one that is still being written", () => {
  const whole = texts(REPLY);
  for (let end = 20; end < REPLY.length; end += 7) {
    const now = texts(REPLY.slice(0, end));
    expect(now.slice(0, -1)).toEqual(whole.slice(0, Math.max(0, now.length - 1)));
  }
});
