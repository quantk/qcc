// A message sent with cards is plain markdown (`composeMessage`): quotes with the answers
// under them, then a rule and what was typed. This reads it back for the timeline, and finds
// the reply a quote was taken from.

export type QuotedPair = { quote: string; answer: string };

export type QuotedMessage = { pairs: readonly QuotedPair[]; tail: string };

const QUOTE = /^>/;
const FENCE = /^\s*(```|~~~)/;

/**
 * Null for a message that is not quote-and-answer from its first line: it is drawn as
 * written. Every line of the text ends up in a quote, an answer or the tail.
 */
export function parseQuoted(text: string): QuotedMessage | null {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  const blank = (index: number) => (lines[index] ?? "").trim() === "";
  let index = 0;
  while (index < lines.length && blank(index)) index++;
  const pairs: QuotedPair[] = [];
  let tail = "";
  while (index < lines.length && QUOTE.test(lines[index]!)) {
    const quote: string[] = [];
    while (index < lines.length && QUOTE.test(lines[index]!)) quote.push(lines[index++]!.replace(/^> ?/, ""));
    // Text right under a quote continues it, in markdown: not our shape.
    if (!blank(index)) return null;
    const answer: string[] = [];
    let fenced = false;
    while (index < lines.length) {
      const line = lines[index]!;
      const apart = !fenced && (index === 0 || blank(index - 1));
      if (apart && QUOTE.test(line)) break;
      if (apart && line.trimEnd() === "---" && blank(index + 1)) {
        tail = trimBlank(lines.slice(index + 1));
        index = lines.length;
        break;
      }
      if (FENCE.test(line)) fenced = !fenced;
      answer.push(line);
      index++;
    }
    pairs.push({ quote: quote.join("\n"), answer: trimBlank(answer) });
  }
  return pairs.length === 0 ? null : { pairs, tail };
}

function trimBlank(lines: readonly string[]): string {
  return lines.join("\n").replace(/^(?:[ \t]*\n)+/, "").trimEnd();
}

/** The quote without the mark of where `excerpt` cut it. */
export function quotedPassage(quote: string): string {
  return quote.replace(/ …$/, "");
}

// A quote is what a selection read, or markdown source; the reply is markdown source.
// Without link targets, marks and whitespace the two agree.
function letters(text: string): string {
  return text.replace(/\]\([^)\n]*\)/g, "]").replace(/[\s*_`#>[\]()|~\\-]+/g, "");
}

/** The key of the last of `replies` (oldest first) that says what is quoted. */
export function replyQuoting(replies: readonly { key: string; text: string }[], quote: string): string | null {
  const wanted = letters(quotedPassage(quote));
  if (wanted === "") return null;
  for (let index = replies.length - 1; index >= 0; index--) {
    if (letters(replies[index]!.text).includes(wanted)) return replies[index]!.key;
  }
  return null;
}
