// The notes and replies waiting for each thread's next message. Like the composer's draft they
// belong to the window: they survive switching threads, not a restart. The model is
// `state/notes.ts`.

import { useCallback, useRef, useSyncExternalStore } from "react";

import {
  type CardOrder,
  type EntryPositions,
  type Note,
  type NoteMark,
  addNote,
  addReply,
  arrangeNotes,
  editNote,
  keepSent,
  marksOn,
  moveNote,
  removeNote,
  typeNote,
} from "../../state/notes";

/** `noteId` is null for a new note. */
export type NoteDraft = { entryKey: string; noteId: string | null; quote: string; fragment: boolean; at?: number };

/** `sent` notes are shown read-only where they were left; not stored with the message, so a restart forgets them. */
type ThreadNotes = {
  /** In the order added. */
  notes: readonly Note[];
  order: CardOrder;
  manual: readonly string[];
  /** `notes` as arranged by `order`: a note's number is its place here. */
  cards: readonly Note[];
  draft: NoteDraft | null;
  sent: readonly Note[];
  /** The card the composer is to focus. */
  focus: string | null;
};

const EMPTY: ThreadNotes = { notes: [], order: "reply", manual: [], cards: [], draft: null, sent: [], focus: null };
const threads = new Map<string, ThreadNotes>();
const positions = new Map<string, EntryPositions>();
const NOWHERE: EntryPositions = new Map();
const watchers = new Set<() => void>();
let counter = 0;

function read(threadId: string): ThreadNotes {
  return threads.get(threadId) ?? EMPTY;
}

function sameList(a: readonly Note[], b: readonly Note[]): boolean {
  return a.length === b.length && a.every((note, index) => note === b[index]);
}

function write(threadId: string, change: (current: ThreadNotes) => ThreadNotes): void {
  const current = read(threadId);
  let next = change(current);
  // A manual order ends with the last card it was of.
  if (next.notes.length === 0 && (next.manual.length > 0 || next.order === "custom")) {
    next = { ...next, manual: [], order: next.order === "custom" ? "reply" : next.order };
  }
  const cards = arrangeNotes(next.notes, next.order, next.manual, positions.get(threadId) ?? NOWHERE);
  if (!sameList(cards, current.cards)) next = { ...next, cards };
  if (next === current) return;
  threads.set(threadId, next);
  for (const watcher of watchers) watcher();
}

function watch(watcher: () => void): () => void {
  watchers.add(watcher);
  return () => watchers.delete(watcher);
}

/** `select` must give the same value for the same state. */
function useThreadState<T>(threadId: string, select: (state: ThreadNotes) => T): T {
  return useSyncExternalStore(watch, () => select(read(threadId)));
}

const whole = (state: ThreadNotes) => state;

export function useThreadNotes(threadId: string): ThreadNotes {
  return useThreadState(threadId, whole);
}

export function useSentNotes(threadId: string): readonly Note[] {
  return useThreadState(threadId, (state) => state.sent);
}

export function useNoteDraft(threadId: string): NoteDraft | null {
  return useThreadState(threadId, (state) => state.draft);
}

/** The entries with notes, one a line: typing in a card does not change it. */
export function useNotedKeys(threadId: string): string {
  return useThreadState(threadId, (state) =>
    [...new Set([...state.notes, ...state.sent].map((note) => note.entryKey))].join("\n"),
  );
}

/** The marks of one entry, the same list until one of them changes. */
export function useEntryMarks(threadId: string, entryKey: string): readonly NoteMark[] {
  const last = useRef<{ signature: string; marks: readonly NoteMark[] }>({ signature: "[]", marks: [] });
  const get = useCallback(() => {
    const { cards, sent, draft } = read(threadId);
    const marks = marksOn(entryKey, cards, sent, draft);
    const signature = JSON.stringify(marks);
    if (signature !== last.current.signature) last.current = { signature, marks };
    return last.current.marks;
  }, [threadId, entryKey]);
  return useSyncExternalStore(watch, get);
}

function nextId(): string {
  return `note-${++counter}`;
}

/** The timeline says where its entries are, for the order "as in the reply". */
export function setEntryOrder(threadId: string, keys: readonly string[]): void {
  positions.set(threadId, new Map(keys.map((key, index) => [key, index])));
  write(threadId, (current) => current);
}

export function startNote(threadId: string, draft: Omit<NoteDraft, "noteId">): void {
  write(threadId, (current) => ({ ...current, draft: { ...draft, noteId: null } }));
}

export function startReply(threadId: string, reply: Omit<NoteDraft, "noteId">): void {
  const id = nextId();
  write(threadId, (current) => ({ ...current, notes: addReply(current.notes, { ...reply, id }), focus: id }));
}

export function takeFocus(threadId: string): void {
  write(threadId, (current) => (current.focus === null ? current : { ...current, focus: null }));
}

export function editSavedNote(threadId: string, note: Note): void {
  write(threadId, (current) => ({
    ...current,
    draft: { entryKey: note.entryKey, noteId: note.id, quote: note.quote, fragment: note.fragment, at: note.at },
  }));
}

export function closeDraft(threadId: string): void {
  write(threadId, (current) => (current.draft ? { ...current, draft: null } : current));
}

/** Removes a saved note when its text is emptied. */
export function saveDraftNote(threadId: string, text: string): void {
  write(threadId, (current) => {
    const draft = current.draft;
    if (!draft) return current;
    const notes =
      draft.noteId === null
        ? addNote(current.notes, {
            id: nextId(),
            entryKey: draft.entryKey,
            quote: draft.quote,
            fragment: draft.fragment,
            at: draft.at,
            text,
          })
        : editNote(current.notes, draft.noteId, text);
    return { ...current, notes, draft: null };
  });
}

export function typeInNote(threadId: string, id: string, text: string): void {
  write(threadId, (current) => ({ ...current, notes: typeNote(current.notes, id, text) }));
}

export function setCardOrder(threadId: string, order: CardOrder): void {
  write(threadId, (current) => (current.order === order ? current : { ...current, order }));
}

/** Moves a card to index `to`; the order is manual from then on. */
export function moveCard(threadId: string, id: string, to: number): void {
  write(threadId, (current) => {
    const ids = current.cards.map((card) => card.id);
    const manual = moveNote(ids, id, to);
    return manual === ids ? current : { ...current, order: "custom", manual };
  });
}

export function deleteNote(threadId: string, id: string): void {
  write(threadId, (current) => {
    const notes = removeNote(current.notes, id);
    const draft = current.draft?.noteId === id ? null : current.draft;
    return notes === current.notes && draft === current.draft ? current : { ...current, notes, draft };
  });
}

/** `taken` went with a message; a card added while it was sending stays. */
export function clearNotes(threadId: string, taken: readonly Note[]): void {
  if (taken.length === 0) return;
  const gone = new Set(taken.map((note) => note.id));
  write(threadId, (current) => {
    const notes = current.notes.filter((note) => !gone.has(note.id));
    return {
      ...current,
      notes,
      manual: [],
      order: current.order === "custom" ? "reply" : current.order,
      sent: keepSent(current.sent, taken),
    };
  });
}

// Notes an entry's text shows in place; a new note elsewhere is written under its entry.
const anchored = new Map<string, readonly string[]>();
const anchorWatchers = new Set<() => void>();
const NONE: readonly string[] = [];

function anchorKey(threadId: string, entryKey: string): string {
  return `${threadId}\n${entryKey}`;
}

/** Ids are note ids or `DRAFT_MARK`. */
export function setAnchored(threadId: string, entryKey: string, ids: readonly string[]): void {
  const key = anchorKey(threadId, entryKey);
  const current = anchored.get(key) ?? NONE;
  if (current.length === ids.length && current.every((id, index) => id === ids[index])) return;
  if (ids.length === 0) anchored.delete(key);
  else anchored.set(key, ids);
  for (const watcher of anchorWatchers) watcher();
}

export function useAnchored(threadId: string, entryKey: string): readonly string[] {
  const key = anchorKey(threadId, entryKey);
  const get = useCallback(() => anchored.get(key) ?? NONE, [key]);
  const subscribe = useCallback((watcher: () => void) => {
    anchorWatchers.add(watcher);
    return () => anchorWatchers.delete(watcher);
  }, []);
  return useSyncExternalStore(subscribe, get);
}

// The thread's timeline listens while drawn, to bring a note's entry into view.
export type RevealOptions = {
  /** Unfold the entry, and the group of steps it is in. */
  open?: boolean;
  /** Bring this text of the entry into view, not only its start. */
  passage?: { quote: string; at?: number };
  /** Instead of an entry key: find the reply this quote was taken from, before entry `before`. */
  quoted?: { quote: string; before: string };
};
type Revealer = (entryKey: string, options?: RevealOptions) => void;
const revealers = new Map<string, Revealer>();

export function listenReveal(threadId: string, revealer: Revealer): () => void {
  revealers.set(threadId, revealer);
  return () => {
    if (revealers.get(threadId) === revealer) revealers.delete(threadId);
  };
}

export function revealEntry(threadId: string, entryKey: string, options?: RevealOptions): void {
  revealers.get(threadId)?.(entryKey, options);
}
