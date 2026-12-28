// What a reply is made of for the Vim mode's cursor: its paragraphs, headings, list items, quotes,
// code, tables and figures. One rule reads both the reply as it is drawn and its Markdown, so the
// blocks of a reply that is not in the page are counted as they will be there.

import ReactMarkdown, { type Options } from "react-markdown";
import remarkGfm from "remark-gfm";

import { markdownChunks } from "./markdownChunks";

export type Tree<N> = {
  /** Null for text. */
  tag: (node: N) => string | null;
  children: (node: N) => readonly N[];
  /** Of a text node. */
  text: (node: N) => string;
};

/** `solid` is taken whole, `text` also by sentences. The nodes stand side by side. */
export type Block<N> = { kind: "text" | "solid"; nodes: readonly N[] };

const LISTS = new Set(["ul", "ol"]);
const TEXTS = new Set(["p", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote"]);
/** Drawn, code is a `div` and a diagram a `figure`; in the Markdown both are a `pre`. */
const SOLIDS = new Set(["pre", "table", "div", "figure"]);
/** The footnotes, under a heading for screen readers only. */
const SECTION = "section";

export function blocksIn<N>(nodes: readonly N[], tree: Tree<N>): Block<N>[] {
  const blocks: Block<N>[] = [];
  const walk = (nodes: readonly N[]) => {
    // Words not in a paragraph of their own, as those of a list item.
    let line: N[] = [];
    const flush = () => {
      if (line.some((node) => tree.tag(node) !== null || tree.text(node).trim() !== "")) blocks.push({ kind: "text", nodes: line });
      line = [];
    };
    for (const node of nodes) {
      const tag = tree.tag(node);
      const kind = tag === null ? null : TEXTS.has(tag) ? "text" : SOLIDS.has(tag) ? "solid" : null;
      if (tag === null || (kind === null && tag !== "hr" && tag !== SECTION && !LISTS.has(tag))) {
        line.push(node);
        continue;
      }
      flush();
      if (kind) blocks.push({ kind, nodes: [node] });
      else if (LISTS.has(tag)) for (const item of tree.children(node)) if (tree.tag(item) === "li") walk(tree.children(item));
      if (tag === SECTION) walk(tree.children(node).filter((child) => LISTS.has(tree.tag(child) ?? "")));
    }
    flush();
  };
  walk(nodes);
  return blocks;
}

export type Piece<N> = { node: N; start: number; code: boolean };
/** Line breaks within a paragraph read as spaces; one in `text` stands between paragraphs of a quote. */
export type Words<N> = { text: string; pieces: readonly Piece<N>[] };

const HOLDERS = new Set(["blockquote", "ul", "ol", "li"]);

export function wordsOf<N>(nodes: readonly N[], tree: Tree<N>): Words<N> {
  let text = "";
  const pieces: Piece<N>[] = [];
  const walk = (node: N, holder: boolean, code: boolean) => {
    const tag = tree.tag(node);
    if (tag === null) {
      const own = tree.text(node);
      if (own === "") return;
      pieces.push({ node, start: text.length, code });
      text += holder && own.trim() === "" ? "\n".repeat(own.length) : own.replace(/[\r\n]/g, " ");
      return;
    }
    for (const child of tree.children(node)) walk(child, HOLDERS.has(tag), code || tag === "code" || tag === "pre");
  };
  for (const node of nodes) walk(node, false, false);
  return { text, pieces };
}

export function codeIn<N>({ text, pieces }: Words<N>): { start: number; end: number }[] {
  return pieces.flatMap(({ start, code }, index) => (code ? [{ start, end: pieces[index + 1]?.start ?? text.length }] : []));
}

type Point = { offset?: number; column?: number };
export type HastNode = {
  type: string;
  tagName?: string;
  value?: string;
  children?: HastNode[];
  position?: { start: Point; end: Point };
  properties?: Record<string, unknown>;
};

export const HAST: Tree<HastNode> = {
  tag: (node) => (node.type === "element" ? (node.tagName ?? "") : null),
  children: (node) => node.children ?? [],
  text: (node) => node.value ?? "",
};

export type SourceBlock = Block<HastNode> & {
  /** What copying it gives: code without its fence, the rest in Markdown as it was written. */
  source: string;
};

function sourceOf(chunk: string, { nodes }: Block<HastNode>): string {
  const [first] = nodes;
  if (first?.tagName === "pre") return wordsRaw(first).replace(/\n$/, "");
  const placed = nodes.flatMap(({ position }) => (position ? [position] : []));
  const start = placed[0]?.start;
  const end = placed.at(-1)?.end.offset;
  if (start?.offset === undefined || end === undefined) return nodes.map(wordsRaw).join("").trim();
  const indent = (start.column ?? 1) - 1;
  const text = chunk.slice(start.offset, end).trim();
  // What stands in a list is indented as deep as the list.
  return indent > 0 ? text.replace(new RegExp(`\\n {1,${indent}}`, "g"), "\n") : text;
}

const wordsRaw = (node: HastNode): string => node.value ?? (node.children ?? []).map(wordsRaw).join("");

/** The tree of a text, by the parser that draws replies. */
export function parseMarkdown(chunk: string): HastNode[] {
  let root: HastNode | null = null;
  const keep = () => (tree: unknown) => {
    root = tree as HastNode;
  };
  // A function without hooks, so it can be asked for its tree outside a component.
  ReactMarkdown({ children: chunk, remarkPlugins: [remarkGfm], rehypePlugins: [keep] as Options["rehypePlugins"] });
  return (root as HastNode | null)?.children ?? [];
}

const KEPT = 100;
const cache = new Map<string, readonly SourceBlock[]>();

/** Parses the Markdown once for a text. */
export function sourceBlocks(text: string): readonly SourceBlock[] {
  const known = cache.get(text);
  if (known) return known;
  // Places in the tree are counted from the start of its chunk.
  const chunkOf = new Map<HastNode, string>();
  const nodes = markdownChunks(text).flatMap((chunk) => {
    const spread = (node: HastNode) => {
      chunkOf.set(node, chunk);
      node.children?.forEach(spread);
    };
    const children = parseMarkdown(chunk);
    children.forEach(spread);
    return children;
  });
  const blocks = blocksIn(nodes, HAST).map((block) => ({ ...block, source: sourceOf(chunkOf.get(block.nodes[0]!) ?? "", block) }));
  cache.set(text, blocks);
  if (cache.size > KEPT) cache.delete(cache.keys().next().value!);
  return blocks;
}
