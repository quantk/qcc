// What is being asked and not sent yet. The fields scroll out of the virtualized diff, and the
// diff itself is drawn anew once the review moves to another commit, so the text is kept here.

import { useSyncExternalStore } from "react";

import type { AskedFinding, CodePlace, ThreadId } from "../api/protocol.gen";

export type AskDraft = {
  /** Null: about the whole change. */
  place: CodePlace | null;
  /** What the pre-review found there, when the question is about that. */
  finding?: AskedFinding;
  text: string;
  /** Selecting text keeps it selected, to be copied, so the field waits to be typed in. */
  focus: boolean;
  sending?: boolean;
  error?: string;
};

let drafts: ReadonlyMap<ThreadId, AskDraft> = new Map();
let further: ReadonlyMap<ThreadId, string> = new Map();
const listeners = new Set<() => void>();

function changed() {
  for (const listener of listeners) listener();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** One field is open in a review at a time. */
export function useAskDraft(review: ThreadId): AskDraft | null {
  return useSyncExternalStore(subscribe, () => drafts.get(review)) ?? null;
}

export function askDraft(review: ThreadId): AskDraft | null {
  return drafts.get(review) ?? null;
}

export function setAskDraft(review: ThreadId, draft: AskDraft | null): void {
  const next = new Map(drafts);
  if (draft) next.set(review, draft);
  else next.delete(review);
  drafts = next;
  changed();
}

/** Opens the field elsewhere with what was typed in it already. */
export function moveAskDraft(review: ThreadId, place: CodePlace | null, focus: boolean, finding?: AskedFinding): void {
  const before = drafts.get(review);
  if (before?.sending) return;
  setAskDraft(review, { place, text: before?.text ?? "", focus, ...(finding ? { finding } : {}) });
}

/** What is typed under an answer, by the question's thread. */
export function useFurther(question: ThreadId): string {
  return useSyncExternalStore(subscribe, () => further.get(question)) ?? "";
}

export function setFurther(question: ThreadId, text: string): void {
  const next = new Map(further);
  if (text) next.set(question, text);
  else next.delete(question);
  further = next;
  changed();
}
