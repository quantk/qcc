// Where the sentences of a text are, for `)` and `(` of the Vim mode. `Intl.Segmenter` knows the
// rules of Unicode, which end a sentence at every period before a capital letter; what it cuts by
// that alone is put together again.

export type Span = { start: number; end: number };

/** Stands for code: a capital letter nobody writes, so that a sentence may begin with code. */
const CODE = "\u0370";

const BEFORE = String.raw`(?:^|[\s(\[«„“"'\u2014-])`;
/** What goes on after its period whatever comes. */
const GOES_ON = new RegExp(
  `${BEFORE}(?:[Тт]\\.\\s?[екнч]|[Сс]м|[Сс]р|[Нн]апр|[Уу]л|[Пп]роф|[Аа]кад|[Ee]\\.\\s?g|[Ii]\\.\\s?e|[Cc]f|vs|viz|Mr|Mrs|Ms|Dr|Prof|St|approx)\\.$`,
  "u",
);
/** What goes on when a number follows. */
const NUMBERED = new RegExp(`${BEFORE}(?:[Рр]ис|[Тт]абл|[Сс]тр|[Гг]л|[Рр]азд|[Пп]{1,2}|[Ff]igs?|[Ee]q|[Ss]ec|[Cc]h|[Nn]os?|[Vv]ol|pp?)\\.$`, "u");
/** Initials, and "г. Москва", though not "в 2026 г. Потом". */
const INITIAL = new RegExp(`(?:^|[\\s(«„“".])(?!${CODE})(?:\\p{Lu}|(?<!\\d\\s?)г)\\.$`, "u");

/** Whether the period at the end belongs to a word cut short, so that the sentence goes on. */
export function endsShortened(text: string): boolean {
  return GOES_ON.test(text) || INITIAL.test(text);
}

const NUMBER_ONLY = /^\s*\d+[.)]$/;
/** "(почему?) потому": closed, and nothing new begins. */
const CLOSED = /[?!…][)»”"']+$/;

let segmenter: Intl.Segmenter | null = null;

function goesOn(sentence: string, next: string): boolean {
  if (sentence.endsWith("\n")) return false;
  const text = sentence.trimEnd();
  // `a.rs`, an address with a "?": no sentence ends without a space, but where none are written.
  if (text === sentence && !/[。！？]$/u.test(text)) return true;
  if (!/[\p{L}\p{N}]/u.test(next)) return true;
  return (
    NUMBER_ONLY.test(text) ||
    GOES_ON.test(text) ||
    INITIAL.test(text) ||
    (NUMBERED.test(text) && /^\p{N}/u.test(next)) ||
    (CLOSED.test(text) && /^\p{Ll}/u.test(next))
  );
}

/** `code` is not looked into. A line break always ends a sentence. */
export function sentencesOf(text: string, code: readonly Span[] = []): Span[] {
  let plain = text;
  for (const { start, end } of code) plain = plain.slice(0, start) + CODE.repeat(end - start) + plain.slice(end);
  segmenter ??= new Intl.Segmenter("en", { granularity: "sentence" });
  const cuts = [...segmenter.segment(plain)].map(({ index, segment }) => ({ start: index, end: index + segment.length }));
  const joined: Span[] = [];
  for (const cut of cuts) {
    const last = joined.at(-1);
    if (last && goesOn(plain.slice(last.start, last.end), plain.slice(cut.start, cut.end))) last.end = cut.end;
    else joined.push({ ...cut });
  }
  return joined.flatMap(({ start, end }) => {
    const words = plain.slice(start, end);
    if (!/[\p{L}\p{N}]/u.test(words)) return [];
    return [{ start: start + words.length - words.trimStart().length, end: end - (words.length - words.trimEnd().length) }];
  });
}
