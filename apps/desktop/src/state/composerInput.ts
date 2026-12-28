// How modules put text into a thread's composer without knowing who draws it: the composer
// listens while drawn, and whatever comes meanwhile waits in that thread's draft.

import type { NewAttachment } from "../api/protocol.gen";
import { placeSpeech } from "./spokenText";

export type InsertOptions = {
  /** It was dictated: it becomes a part of the sentence it lands in, and is marked for a moment. */
  spoken?: boolean;
};

/** Puts `text` in at the caret. */
type Listener = (text: string, options: InsertOptions) => void;

const listeners = new Map<string, Listener>();
// Unsent text survives switching between threads.
const drafts = new Map<string, string>();

export function readDraft(threadId: string): string {
  return drafts.get(threadId) ?? "";
}

export function saveDraft(threadId: string, text: string): void {
  drafts.set(threadId, text);
}

export function listenComposer(threadId: string, listener: Listener): () => void {
  listeners.set(threadId, listener);
  return () => {
    if (listeners.get(threadId) === listener) listeners.delete(threadId);
  };
}

/** At the caret, replacing what is selected; at the end of the draft while the composer is not drawn. */
export function insertIntoComposer(threadId: string, text: string, options: InsertOptions = {}): void {
  if (text === "") return;
  const listener = listeners.get(threadId);
  if (listener) {
    listener(text, options);
    return;
  }
  const draft = readDraft(threadId);
  const place = options.spoken ? placeSpeech : insertAt;
  saveDraft(threadId, place(draft, draft.length, draft.length, text).text);
}

const focusers = new Map<string, () => void>();

export function listenComposerFocus(threadId: string, focus: () => void): () => void {
  focusers.set(threadId, focus);
  return () => {
    if (focusers.get(threadId) === focus) focusers.delete(threadId);
  };
}

/** Whether there is a composer to write in: an archived thread has none. */
export function focusComposer(threadId: string): boolean {
  const focus = focusers.get(threadId);
  focus?.();
  return focus !== undefined;
}

type FileListener = (files: readonly NewAttachment[]) => void;

const fileListeners = new Map<string, FileListener>();
const waitingFiles = new Map<string, readonly NewAttachment[]>();

/** What came while the composer was not drawn is given at once. */
export function listenComposerFiles(threadId: string, listener: FileListener): () => void {
  fileListeners.set(threadId, listener);
  const waiting = waitingFiles.get(threadId);
  waitingFiles.delete(threadId);
  if (waiting) listener(waiting);
  return () => {
    if (fileListeners.get(threadId) === listener) fileListeners.delete(threadId);
  };
}

/** Attaches a file to the thread's next message. */
export function attachToComposer(threadId: string, file: NewAttachment): void {
  const listener = fileListeners.get(threadId);
  if (listener) listener([file]);
  else waitingFiles.set(threadId, [...(waitingFiles.get(threadId) ?? []), file]);
}

/**
 * `insertion` put between `text[0, start)` and `text[end, …)`, with a space on either side
 * where it would otherwise run into a word. `caret` is right after it.
 */
export function insertAt(text: string, start: number, end: number, insertion: string): { text: string; caret: number } {
  const before = text.slice(0, Math.max(0, Math.min(start, text.length)));
  const after = text.slice(Math.max(before.length, Math.min(end, text.length)));
  const lead = before !== "" && !/\s$/.test(before) && !/^[\s.,;:!?)\]}]/.test(insertion) ? " " : "";
  const trail = after !== "" && !/^[\s.,;:!?)\]}]/.test(after) && !/\s$/.test(insertion) ? " " : "";
  const placed = `${lead}${insertion}${trail}`;
  return { text: before + placed + after, caret: before.length + lead.length + insertion.length };
}
