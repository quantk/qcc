// The blocks and sentences of a reply that is in the page, for the Vim mode's cursor. The rules are
// `state/replyBlocks.ts` and `state/sentences.ts`.

import { visibleLength } from "../../state/noteAnchor";
import { type Block, type Tree, type Words, blocksIn, codeIn, wordsOf } from "../../state/replyBlocks";
import { type Span, sentencesOf } from "../../state/sentences";

export const DOM: Tree<Node> = {
  tag: (node) => (node instanceof Element ? node.localName : node.nodeType === Node.TEXT_NODE ? null : ""),
  children: (node) => [...node.childNodes],
  text: (node) => (node as Text).data,
};

const TEXT = "[data-note-text]";

/** Null for a row that is no reply, or one drawn by somebody else's renderer. */
export function drawnBlocks(row: Element): Block<Node>[] | null {
  const markdown = row.querySelector(`${TEXT} > .markdown`);
  const blocks = markdown && blocksIn([...markdown.childNodes], DOM);
  return blocks && blocks.length > 0 ? blocks : null;
}

export function rangeOf({ nodes }: Block<Node>): Range {
  const range = document.createRange();
  range.setStartBefore(nodes[0]!);
  range.setEndAfter(nodes.at(-1)!);
  return range;
}

export function rectOf(block: Block<Node>): DOMRect {
  const [only, ...rest] = block.nodes;
  return rest.length === 0 && only instanceof Element ? only.getBoundingClientRect() : rangeOf(block).getBoundingClientRect();
}

export type Sentences = { words: Words<Node>; spans: readonly Span[] };

export function sentencesIn(block: Block<Node>): Sentences {
  const words = wordsOf(block.nodes, DOM);
  return { words, spans: block.kind === "text" ? sentencesOf(words.text, codeIn(words)) : [] };
}

export function rangeIn({ pieces }: Words<Node>, { start, end }: Span): Range {
  const range = document.createRange();
  const first = pieces.findLast((piece) => piece.start <= start)!;
  const last = pieces.findLast((piece) => piece.start < end)!;
  range.setStart(first.node, start - first.start);
  range.setEnd(last.node, end - last.start);
  return range;
}

export const squeezed = (text: string): string => text.replace(/\s+/g, " ").trim();

/**
 * As a selection reads it, lines and cells apart, but always the characters the nodes have: a
 * note finds its place by them.
 */
export function readBlock(block: Block<Node>): string {
  const own = rangeOf(block).toString().trim();
  const [only, ...rest] = block.nodes;
  const shown = rest.length === 0 && only instanceof HTMLElement ? only.innerText.trim() : squeezed(own);
  return shown.replace(/\s+/g, "") === own.replace(/\s+/g, "") ? shown : own;
}

/** Visible characters of the reply before it, which tell apart passages that read the same. */
export function charactersBefore(range: Range): number | undefined {
  const text = range.startContainer.parentElement?.closest(TEXT) ?? (range.startContainer as Element).closest?.(TEXT);
  if (!text) return undefined;
  const before = document.createRange();
  before.setStart(text, 0);
  before.setEnd(range.startContainer, range.startOffset);
  return visibleLength(before.toString());
}
