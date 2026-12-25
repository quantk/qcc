/** Long enough that a chunk is worth a parser of its own, short enough to parse at each streamed word. */
const CHUNK = 1500;

/** What is defined in one place and used in another (links, footnotes) needs the text parsed whole. */
const DEFINITION = /\[[^\]]+\]:/;

/** HTML that may go on past a blank line. */
const LONG_HTML = /<(?:!|\?|script|pre|style|textarea)/i;

/**
 * A line after a blank one that starts so cannot belong to a block above it, whatever comes
 * after it: not a list's item or more of one, not a quote, nor a definition.
 */
const STARTS_BLOCK = /^[\p{L}#`"'(«„“]/u;

const FENCE = /^( {0,3})(`{3,}(?=[^`]*$)|~{3,})/;

/**
 * Markdown cut where parsing the pieces apart gives what parsing it whole does. As text is
 * added only the last piece changes, so a streamed answer is not parsed from its start at every
 * word.
 */
export function markdownChunks(text: string): string[] {
  if (text.length < 2 * CHUNK || DEFINITION.test(text) || LONG_HTML.test(text)) return [text];
  const chunks: string[] = [];
  let from = 0;
  let fence: string | null = null;
  let blank = false;
  for (let at = 0; at < text.length; ) {
    const end = text.indexOf("\n", at);
    const next = end < 0 ? text.length : end + 1;
    const line = text.slice(at, end < 0 ? next : end).trimEnd();
    if (fence !== null) {
      const closing = line.trimStart();
      if (closing.length >= fence.length && closing === fence[0]!.repeat(closing.length) && line.length - closing.length <= 3) fence = null;
    } else {
      if (blank && at - from >= CHUNK && STARTS_BLOCK.test(line)) {
        chunks.push(text.slice(from, at));
        from = at;
      }
      const opening = FENCE.exec(line);
      // An indented one may be a list's, and end with it: from there on nothing is certain.
      if (opening?.[1]) break;
      if (opening) fence = opening[2]!;
    }
    blank = line === "";
    at = next;
  }
  chunks.push(text.slice(from));
  return chunks;
}
