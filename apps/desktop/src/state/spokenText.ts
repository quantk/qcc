// How what is said goes into a text that is there already. A recognizer writes every recording
// as if it stood alone: with a capital letter and a period. Live text and the final text are
// both placed here, so that nothing moves when the recording is done.

import { endsShortened } from "./sentences";

/** Text the recognizer has while the user speaks; `draft` may still change. */
export type LiveSpeech = { committed: string; draft: string };

export type LiveWord = { text: string; draft: boolean };

/** The spoken words are `text[from, to)`; the caret belongs right after them. */
export type PlacedSpeech = { text: string; from: number; to: number };

/** Ends a sentence, whatever closes after it. */
const SENTENCE_END = /[.!?…][)\]»”"'*_`]*$/u;
/** `1. `, `- [x] `: no words yet, though there are letters or digits. */
const LIST_MARKER = /^\s*(?:[-*+>#]+\s+)*(?:\d+[.)]|\[x\])$/iu;
const QUOTED_SPEECH = /:\s*[«„“"]$/u;

/** Whether what follows `before` begins something: a line, a sentence, a quotation. */
function beginsAnew(before: string): boolean {
  const line = before.slice(before.lastIndexOf("\n") + 1).trimEnd();
  if (!/[\p{L}\p{N}]/u.test(line) || LIST_MARKER.test(line) || QUOTED_SPEECH.test(line)) return true;
  return SENTENCE_END.test(line) && !endsShortened(line);
}

const FIRST_WORD = /^[^\p{L}\p{N}]*(\p{Lu}[\p{L}\p{N}\p{M}'’-]*)/u;
const ALWAYS_CAPITAL =
  /^(?:Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday|January|February|April|June|July|August|September|October|November|December)$/;

/**
 * Whether a word may have its capital only for being the first: not an abbreviation (API), a
 * name in mixed case (GitHub, GPT-4), an English "I" or a day, nor a Latin word among Cyrillic
 * ones (Docker). Other names cannot be told from words and lose it.
 */
function capitalOnlyAsFirst(word: string, surroundings: string): boolean {
  if (/[\p{Lu}\p{N}]/u.test(word.slice(1)) || ALWAYS_CAPITAL.test(word)) return false;
  if (!/^\p{Script=Latin}/u.test(word)) return true;
  const [stem = word] = word.split(/['’-]/);
  if (stem.length === 1 && stem !== "A") return false;
  return !/\p{Script=Cyrillic}/u.test(surroundings);
}

function asContinued(spoken: string, before: string, after: string): string {
  if (beginsAnew(before)) return spoken;
  const word = FIRST_WORD.exec(spoken)?.[1];
  if (word === undefined || !capitalOnlyAsFirst(word, before + spoken + after)) return spoken;
  const at = spoken.indexOf(word);
  const first = word.slice(0, 1);
  return spoken.slice(0, at) + first.toLowerCase() + spoken.slice(at + first.length);
}

/** Has a period of its own wherever it stands. */
const KEEPS_PERIOD = /(?:^|[\s(])(?:[Тт]\.\s?[дп]|др|пр|руб|коп|тыс|etc|[ap]\.m)\.$/u;
/** The sentence goes on in the same line. A capital letter begins the next one. */
const GOES_ON_AFTER = /^[^\S\n]*(?:["'«„“`(@/]*[\p{Ll}\p{N}]|[.,;:!?…)(\]}»”"'`—–-])/u;

function withoutPeriod(spoken: string, after: string): string {
  if (!/[^.]\.$/u.test(spoken) || !GOES_ON_AFTER.test(after)) return spoken;
  const itsOwn = endsShortened(spoken) || KEEPS_PERIOD.test(spoken);
  // One period is enough for both.
  return itsOwn && !/^\s*\./u.test(after) ? spoken : spoken.slice(0, -1);
}

/** Whether a straight quote or a backtick opened in the line of `before` is still open there. */
function isOpen(quote: string, before: string): boolean {
  const line = before.slice(before.lastIndexOf("\n") + 1);
  return line.split(quote).length % 2 === 0;
}

function spaceBefore(before: string, spoken: string): boolean {
  if (before === "" || /[\s([{«„“/]$/u.test(before) || /^[\s.,;:!?…)\]}»”]/u.test(spoken)) return false;
  // `что-` waits for its other half; a dash between words has a space before it.
  if (/[\p{L}\p{N}]-$/u.test(before) || /(?:^|\s)'$/u.test(before)) return false;
  const last = before.slice(-1);
  return !((last === '"' || last === "`") && isOpen(last, before));
}

function spaceAfter(before: string, spoken: string, after: string): boolean {
  if (after === "" || /^[\s.,;:!?…)\]}»”/]/u.test(after) || /[\s([{«„“/]$/u.test(spoken)) return false;
  if (/^-[\p{L}\p{N}]/u.test(after) || /^'(?![\p{L}\p{N}])/u.test(after)) return false;
  const next = after.slice(0, 1);
  return !((next === '"' || next === "`") && isOpen(next, before));
}

/** `spoken` in place of `text[start, end)`, as a part of what stands around it. */
export function placeSpeech(text: string, start: number, end: number, spoken: string): PlacedSpeech {
  const before = text.slice(0, Math.max(0, Math.min(start, text.length)));
  const after = text.slice(Math.max(before.length, Math.min(end, text.length)));
  const words = withoutPeriod(asContinued(spoken, before, after), after);
  const lead = spaceBefore(before, words) ? " " : "";
  const trail = spaceAfter(before, words, after) ? " " : "";
  const from = before.length + lead.length;
  return { text: before + lead + words + trail + after, from, to: from + words.length };
}

/** The words said so far where they will go, between the pieces of the text around them. */
export function placeLive(
  text: string,
  start: number,
  end: number,
  { committed, draft }: LiveSpeech,
): { before: string; words: LiveWord[]; after: string } {
  const split = (part: string) => part.split(/\s+/).filter(Boolean);
  const [certain, all] = [split(committed).length, [...split(committed), ...split(draft)]];
  if (all.length === 0) return { before: text, words: [], after: "" };
  const placed = placeSpeech(text, start, end, all.join(" "));
  const words = placed.text.slice(placed.from, placed.to).split(" ");
  return {
    before: placed.text.slice(0, placed.from),
    words: words.map((word, index) => ({ text: word, draft: index >= certain })),
    after: placed.text.slice(placed.to),
  };
}
