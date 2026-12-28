// Notes and replies wait per thread as cards in the composer and go out ahead of the next
// message the user sends.

import { HANDED_BACK } from "../../electron/shared.mjs";
import { quoteMarkdown } from "./quote";

/** Base64. */
export type NotePicture = { mime: string; data: string };

/** The number of the page's tab, by which the agent goes there. */
type InTab = { tab?: string };

/** An element of a page in the browser. All but `source` is what the page says of itself. */
export type PageElement = {
  kind: "element";
  url: string;
  /** `button.new-invoice`. */
  label: string;
  selector: string;
  text: string;
  /** `text` is the placeholder of an empty or filled field; what the field holds is not told. */
  field?: boolean;
  width: number;
  height: number;
  styles: Readonly<Record<string, string>>;
  /** Its file in the thread's directory, only when that is known for sure. */
  source?: string;
  picture?: NotePicture;
} & InTab;

/** Errors of a page's console and requests that failed. */
export type PageErrors = InTab & { kind: "errors"; url: string; errors: readonly { text: string; where: string; count: number }[] };

export type PageQuote = PageElement | PageErrors;

export type Note = {
  id: string;
  /** Empty for a note on nothing in the timeline. */
  entryKey: string;
  quote: string;
  fragment: boolean;
  /** Visible characters before the fragment; tells apart passages that occur more than once. */
  at?: number;
  text: string;
  /** What it is on when that is a page in the browser; `quote` is then its short name. */
  page?: PageQuote;
};

export const QUOTE_LINES = 4;
export const QUOTE_CHARS = 280;

export function excerpt(text: string, lines = QUOTE_LINES, chars = QUOTE_CHARS): string {
  const all = text
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((line) => line.trimEnd())
    .filter((line, index, list) => line !== "" || (index > 0 && list[index - 1] !== ""));
  while (all.length > 0 && all[0] === "") all.shift();
  while (all.length > 0 && all[all.length - 1] === "") all.pop();
  const kept: string[] = [];
  let used = 0;
  let cut = false;
  for (const line of all) {
    if (kept.length === lines) {
      cut = true;
      break;
    }
    const room = chars - used;
    if (line.length > room) {
      const head = line.slice(0, room);
      const space = head.lastIndexOf(" ");
      // A word cut in half reads worse than a shorter line, unless the line has no break near.
      const short = (space > room / 2 ? head.slice(0, space) : head).trimEnd();
      if (short !== "") kept.push(short);
      cut = true;
      break;
    }
    kept.push(line);
    used += line.length + 1;
  }
  while (kept.length > 0 && kept[kept.length - 1] === "") kept.pop();
  if (cut && kept.length > 0) kept[kept.length - 1] = `${kept[kept.length - 1]} …`;
  return kept.join("\n");
}

/** On one line and without what would end a code span: a page may not write markdown for us. */
export function plain(text: string, chars: number): string {
  const line = text.replace(/[\s\p{Cc}\p{Cf}]+/gu, " ").replaceAll("`", "'").trim();
  return line.length > chars ? `${line.slice(0, chars)}…` : line;
}

const ERRORS_SENT = 20;

function pictureName(card: number): string {
  return `element-${card}.png`;
}

/** What the agent is told of a page: all of it quoted, as the page wrote most of it. */
function pageLines(page: PageQuote, card: number): string[] {
  const on = plain(page.url, 500);
  const tab = page.tab === undefined ? [] : [`Browser tab: ${plain(page.tab, 10)}`];
  if (page.kind === "errors") {
    const more = page.errors.length - ERRORS_SENT;
    return [
      `Errors of the page ${on}`,
      ...tab,
      ...page.errors
        .slice(-ERRORS_SENT)
        .map(({ text, where, count }) =>
          [`- \`${plain(text, 500)}\``, where && `at ${plain(where, 300)}`, count > 1 && `(${count} times)`].filter(Boolean).join(" "),
        ),
      ...(more > 0 ? [`- and ${more} earlier`] : []),
    ];
  }
  const styles = Object.entries(page.styles).map(([key, value]) => `${plain(key, 40)}: ${plain(value, 120)}`);
  return [
    `Element \`${plain(page.label, 80)}\` of the page ${on}`,
    ...tab,
    `Selector: \`${plain(page.selector, 300)}\``,
    ...(page.text ? [`${page.field ? "Placeholder" : "Text"}: \`${plain(page.text, 200)}\``] : []),
    `Size: ${page.width} × ${page.height} px`,
    ...(styles.length > 0 ? [`Styles: \`${styles.join("; ")}\``] : []),
    ...(page.source ? [`Source file: ${plain(page.source, 300)}`] : []),
    ...(page.picture ? [`Picture: attached as ${pictureName(card)}`] : []),
  ];
}

const PAGE_LINE = /^(?:Element `([^`]*)`|(Errors)) of the page (\S+)$/;

/** The short name of a page's quote in a message sent earlier; null for a quote of a reply. */
export function pageQuoteName(quote: string): string | null {
  const first = quote.split("\n", 1)[0]!;
  if (first === HANDED_BACK) return HANDED_BACK;
  const [, label, errors, url] = PAGE_LINE.exec(first) ?? [];
  return url === undefined ? null : `${label ?? errors} · ${url.replace(/^https?:\/\//, "")}`;
}

/** `card`: its number among those sent together, which names its picture. */
export function noteMarkdown(note: Pick<Note, "quote" | "text" | "page">, card = 1): string {
  const quote = quoteMarkdown(note.page ? pageLines(note.page, card).join("\n") : excerpt(note.quote));
  const text = note.text.trim();
  return [quote, text].filter((part) => part !== "").join("\n\n");
}

/** The pictures that go with the message, under the names it calls them. */
export function notePictures(notes: readonly Note[]): (NotePicture & { name: string })[] {
  return notes.flatMap(({ page }, index) =>
    page?.kind === "element" && page.picture ? [{ ...page.picture, name: pictureName(index + 1) }] : [],
  );
}

export function composeMessage(notes: readonly Note[], text: string): string {
  const typed = text.trim();
  if (notes.length === 0) return typed;
  const parts = notes.map((note, index) => noteMarkdown(note, index + 1)).filter((part) => part !== "");
  if (typed !== "") parts.push("---", typed);
  return parts.join("\n\n");
}

export function addNote(notes: readonly Note[], note: Note): readonly Note[] {
  if (note.text.trim() === "") return notes;
  return [...notes, { ...note, text: note.text.trim() }];
}

/** A reply starts with no text: it is written in the composer. */
export function addReply(notes: readonly Note[], reply: Omit<Note, "text">): readonly Note[] {
  return [...notes, { ...reply, text: "" }];
}

export function addPageNote(notes: readonly Note[], note: Note & { page: PageQuote }): readonly Note[] {
  return [...notes, { ...note, text: note.text.trim() }];
}

/** As typed: trimming here would eat the space before the next word. */
export function typeNote(notes: readonly Note[], id: string, text: string): readonly Note[] {
  return notes.map((note) => (note.id === id ? { ...note, text } : note));
}

/** Emptying a note removes it; one that never had text (a reply, a page's element) stays. */
export function editNote(notes: readonly Note[], id: string, text: string): readonly Note[] {
  const trimmed = text.trim();
  const found = notes.find((note) => note.id === id);
  if (!found || (trimmed === "" && found.text === "")) return notes;
  if (trimmed === "") return removeNote(notes, id);
  return notes.map((note) => (note.id === id ? { ...note, text: trimmed } : note));
}

export function removeNote(notes: readonly Note[], id: string): readonly Note[] {
  return notes.some((note) => note.id === id) ? notes.filter((note) => note.id !== id) : notes;
}

export type CardOrder = "reply" | "added" | "custom";

/** The order of the reply says nothing of cards on a page: it takes two on the timeline to be one. */
export function hasReplyOrder(notes: readonly Note[]): boolean {
  return notes.filter((note) => !note.page).length > 1;
}

/** Where each timeline entry is, by its key. */
export type EntryPositions = ReadonlyMap<string, number>;

/**
 * The cards in the order they are shown, numbered and sent. `notes` are in the order added;
 * `manual` is the order the user dragged them into, and cards added since go after it.
 */
export function arrangeNotes(
  notes: readonly Note[],
  order: CardOrder,
  manual: readonly string[],
  positions: EntryPositions,
): readonly Note[] {
  if (order === "added") return notes;
  const last = Number.MAX_SAFE_INTEGER;
  const rank =
    order === "custom"
      ? (note: Note) => {
          const at = manual.indexOf(note.id);
          return [at === -1 ? last : at, 0];
        }
      : // A note on the whole reply marks its first line, so it goes before the passages.
        (note: Note) => [positions.get(note.entryKey) ?? last, note.fragment ? (note.at ?? last) : -1];
  return [...notes].sort((a, b) => {
    const [entryA, atA] = rank(a) as [number, number];
    const [entryB, atB] = rank(b) as [number, number];
    return entryA - entryB || atA - atB;
  });
}

/** `ids` with `id` moved to index `to`; the same list when that changes nothing. */
export function moveNote(ids: readonly string[], id: string, to: number): readonly string[] {
  const from = ids.indexOf(id);
  const target = Math.max(0, Math.min(to, ids.length - 1));
  if (from === -1 || from === target) return ids;
  const next = ids.filter((each) => each !== id);
  next.splice(target, 0, id);
  return next;
}

/** The index a card dragged to `y` takes, given the middles of the other cards, top first. */
export function dropIndex(middles: readonly number[], y: number): number {
  return middles.filter((middle) => middle < y).length;
}

export function notesOn(notes: readonly Note[], entryKey: string): readonly Note[] {
  return notes.filter((note) => note.entryKey === entryKey);
}

export type NoteMark = {
  id: string;
  state: "pending" | "draft" | "sent";
  quote: string;
  fragment: boolean;
  at?: number;
  note: Note | null;
  /** The number of its card; a note being written or already sent has none. */
  number: number | null;
};

export const DRAFT_MARK = "draft";

export const SENT_KEPT = 200;

// A new note on the whole entry is written under it, not in the text, so it has no mark
// until it is saved.
export function marksOn(
  entryKey: string,
  notes: readonly Note[],
  sent: readonly Note[],
  draft: { entryKey: string; noteId: string | null; quote: string; fragment: boolean; at?: number } | null,
): NoteMark[] {
  const marks: NoteMark[] = notesOn(notes, entryKey).map((note) => mark(note, "pending", notes.indexOf(note) + 1));
  if (draft && draft.entryKey === entryKey && draft.noteId === null && draft.fragment) {
    marks.push({ id: DRAFT_MARK, state: "draft", quote: draft.quote, fragment: true, at: draft.at, note: null, number: null });
  }
  for (const note of notesOn(sent, entryKey)) marks.push(mark(note, "sent", null));
  return marks;
}

function mark(note: Note, state: NoteMark["state"], number: number | null): NoteMark {
  return { id: note.id, state, quote: note.quote, fragment: note.fragment, at: note.at, note, number };
}

export function keepSent(sent: readonly Note[], notes: readonly Note[]): readonly Note[] {
  if (notes.length === 0) return sent;
  // One on a page has nothing in the timeline to be shown at, and may hold a picture.
  const all = [...sent, ...notes.filter((note) => !note.page)];
  return all.length > SENT_KEPT ? all.slice(all.length - SENT_KEPT) : all;
}
