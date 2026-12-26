// Notes and replies wait per thread as cards in the composer and go out ahead of the next
// message the user sends.

import { quoteMarkdown } from "./quote";

export type Note = {
  id: string;
  entryKey: string;
  quote: string;
  fragment: boolean;
  /** Visible characters before the fragment; tells apart passages that occur more than once. */
  at?: number;
  text: string;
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

export function noteMarkdown(note: Pick<Note, "quote" | "text">): string {
  const quote = quoteMarkdown(excerpt(note.quote));
  const text = note.text.trim();
  return [quote, text].filter((part) => part !== "").join("\n\n");
}

export function composeMessage(notes: readonly Note[], text: string): string {
  const typed = text.trim();
  if (notes.length === 0) return typed;
  const parts = notes.map(noteMarkdown).filter((part) => part !== "");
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

/** As typed: trimming here would eat the space before the next word. */
export function typeNote(notes: readonly Note[], id: string, text: string): readonly Note[] {
  return notes.map((note) => (note.id === id ? { ...note, text } : note));
}

/** Emptying a note removes it; a reply that never had text stays. */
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
  const all = [...sent, ...notes];
  return all.length > SENT_KEPT ? all.slice(all.length - SENT_KEPT) : all;
}
