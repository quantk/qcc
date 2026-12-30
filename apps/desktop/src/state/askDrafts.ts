// What is being asked or said about a change and not sent yet. The fields scroll out of the virtualized diff, and the
// diff itself is drawn anew once the review moves to another commit, so the text is kept here.

import { useSyncExternalStore } from "react";

import type { CodePlace, Severity, ThreadId } from "../api/protocol.gen";

/** Whom the field speaks to. The author hears nothing before a comment is sent. */
export type Addressee = "agent" | "author";

export type AskDraft = {
  to: Addressee;
  /** Null: about the whole change. */
  place: CodePlace | null;
  text: string;
  /** How serious the user says it is, whoever it is said to. */
  severity?: Severity;
  /** Selecting text keeps it selected, to be copied, so the field waits to be typed in. */
  focus: boolean;
  sending?: boolean;
  error?: string;
};

/** What is typed in the field at the end of a conversation. */
export type TalkDraft = {
  text: string;
  /** It was asked for by a button elsewhere, and is to take the keys once it is drawn. */
  focus?: boolean;
  /** The user came to it, so it says what can be asked and how; or a text to change is open in it. */
  entered?: boolean;
  /** The text that was opened to be changed. */
  from?: string;
  sending?: boolean;
  error?: string;
};

const NOTHING_TYPED: TalkDraft = { text: "" };

let drafts: ReadonlyMap<ThreadId, AskDraft> = new Map();
let talks: ReadonlyMap<string, TalkDraft> = new Map();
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

/** Comments typed and closed unsaved, by the place they are about. */
const unsaved = new Map<string, Pick<AskDraft, "text" | "severity">>();

const unsavedKey = (review: ThreadId, place: CodePlace | null): string => JSON.stringify([review, place?.path, place?.lines]);

/**
 * Opens the field elsewhere with what was typed in it already, or with the comment that was
 * closed unsaved there.
 */
export function moveAskDraft(review: ThreadId, place: CodePlace | null, focus: boolean): void {
  const before = drafts.get(review);
  if (before?.sending) return;
  if (before?.text.trim()) return setAskDraft(review, { to: before.to, place, text: before.text, severity: before.severity, focus });
  const left = unsaved.get(unsavedKey(review, place));
  setAskDraft(review, { to: left ? "author" : (before?.to ?? "agent"), place, text: "", severity: before?.severity, ...left, focus });
}

/** True when a comment was typed in it, which is there again once the field is opened in the same place. */
export function closeAskDraft(review: ThreadId): boolean {
  const draft = drafts.get(review);
  if (!draft || draft.sending) return false;
  const key = unsavedKey(review, draft.place);
  const typed = draft.text.trim() !== "";
  const keeps = typed && draft.to === "author";
  if (keeps) unsaved.set(key, { text: draft.text, severity: draft.severity });
  else if (!typed) unsaved.delete(key);
  setAskDraft(review, null);
  return keeps;
}

/** The comment is a draft of the review now. */
export function forgetUnsaved(review: ThreadId, place: CodePlace | null): void {
  unsaved.delete(unsavedKey(review, place));
}

/** Kept by the finding, so that the field stays the same as its first question becomes a conversation. */
export const talkKey = (review: ThreadId, about: string): string => `${review}/${about}`;

export function useTalkDraft(key: string): TalkDraft {
  return useSyncExternalStore(subscribe, () => talks.get(key)) ?? NOTHING_TYPED;
}

export function talkDraft(key: string): TalkDraft {
  return talks.get(key) ?? NOTHING_TYPED;
}

/** There is something in the field, or the user is in it. */
export const isTyped = (key: string): boolean => talks.has(key);

export function updateTalkDraft(key: string, change: Partial<TalkDraft>): void {
  const draft = { ...talkDraft(key), ...change };
  const next = new Map(talks);
  if (draft.text || draft.focus || draft.entered || draft.sending || draft.error) next.set(key, draft);
  else next.delete(key);
  talks = next;
  changed();
}
