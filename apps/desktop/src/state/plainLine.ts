// The one line of an agent's Markdown that previews show (cards, rows, the activity of a thread),
// as words: no marks, links as their text, code as it was written.

import { type HastNode, parseMarkdown } from "./replyBlocks";

const rawWords = (node: HastNode): string => node.value ?? (node.children ?? []).map(rawWords).join("");

/** Marks the parser left standing: the daemon cuts the line, so some are never closed. */
const unclosed = (text: string): string =>
  text
    .replace(/`/g, "")
    .replace(/(^|\s)(\*\*|__|~~)(?=\S)/g, "$1")
    .replace(/(?<=\S)(\*\*|__|~~)(?=[\s.,:;!?)]|$)/g, "");

function words(node: HastNode): string {
  if (node.type === "text") return unclosed(node.value ?? "");
  // HTML is shown as it was written in the timeline too: most often it is a type like `Vec<T>`.
  if (node.type === "raw") return node.value?.startsWith("<!--") ? "" : (node.value ?? "");
  if (node.tagName === "code") return rawWords(node);
  if (node.tagName === "img") return String(node.properties?.alt ?? "");
  return (node.children ?? []).map(words).join("");
}

function read(markdown: string): string {
  const text = parseMarkdown(markdown).map(words).join("");
  // A link cut short is not one to the parser.
  return text.replace(/\[([^\]]*)\]\([^)]*$/, "$1").replace(/\s+/g, " ").trim();
}

/** The row of a table has no table around it here, so the parser takes it for words. */
function readLine(line: string): string {
  if (!line.startsWith("|")) return read(line);
  return line
    .split(/(?<!\\)\|/)
    .map((cell) => read(cell.trim()))
    .filter(Boolean)
    .join(" · ");
}

const KEPT = 500;
const cache = new Map<string, string>();

export function plainLine(markdown: string): string {
  const known = cache.get(markdown);
  if (known !== undefined) return known;
  const line = readLine(markdown.trim());
  cache.set(markdown, line);
  if (cache.size > KEPT) cache.delete(cache.keys().next().value!);
  return line;
}
