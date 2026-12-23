// What the markdown view knows about a fenced code block before drawing it.

/** Past these a block is shown plain: highlighting it would stall the window. */
const HIGHLIGHT_LINES = 3000;
const HIGHLIGHT_CHARS = 100_000;
/** A minified line is tokenized whole, and again on every delta while it is the last one. */
const HIGHLIGHT_LINE_CHARS = 2000;

/** The language a fence names, as written; null without one. */
export function fenceLanguage(className: unknown): string | null {
  const names = Array.isArray(className) ? className.map(String) : String(className ?? "").split(" ");
  const found = names.find((name) => name.startsWith("language-"));
  return found?.slice("language-".length) || null;
}

/** The parser ends a block's text with a line break that is not part of the source. */
export function fenceSource(text: string): string {
  return text.replace(/\n$/, "");
}

export function smallEnoughToHighlight(source: string): boolean {
  if (source.length > HIGHLIGHT_CHARS) return false;
  let lines = 0;
  for (let from = 0; from <= source.length; ) {
    let end = source.indexOf("\n", from);
    if (end === -1) end = source.length;
    if (end - from > HIGHLIGHT_LINE_CHARS || ++lines > HIGHLIGHT_LINES) return false;
    from = end + 1;
  }
  return true;
}
