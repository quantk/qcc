// Which part of a thread is in sight: what is said on the code host, or the conversation with
// the agent. The one open when a card opens stays until the user picks the other: what comes
// meanwhile is told by a dot. A pick is remembered as long as the app runs.

import { useEffect, useSyncExternalStore } from "react";

import type { ThreadId } from "../api/protocol.gen";
import { talkKey } from "./askDrafts";
import { talkState } from "./reviewTalks";
import { type ReviewThread, type ThreadTab, lastSaid, messagesThere } from "./reviewThreads";

type Tab = { tab: ThreadTab; picked: boolean };

let tabs: ReadonlyMap<string, Tab> = new Map();
const listeners = new Set<() => void>();

function keep(key: string, tab: Tab | null) {
  const next = new Map(tabs);
  if (tab) next.set(key, tab);
  else next.delete(key);
  tabs = next;
  for (const listener of listeners) listener();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** The user, or what they pressed, wants to see that part. */
export function showTab(review: ThreadId, thread: string, tab: ThreadTab): void {
  keep(talkKey(review, thread), { tab, picked: true });
}

/** Where something is new, then where the user has begun to write, then where it was last spoken. `typed`: there is unsaved text for the author. */
export function tabFor(thread: Pick<ReviewThread, "newsIn" | "questions" | "drafts" | "discussion" | "sent">, typed = false): ThreadTab {
  const { newsIn, questions, drafts } = thread;
  if (newsIn.host) return "host";
  if (newsIn.agent || talkState(questions) === "waiting") return "agent";
  if (drafts.length > 0 || typed) return "host";
  if (messagesThere(thread) === 0) return "agent";
  const spoke = Math.max(0, ...questions.map(({ created_at, last_turn_at }) => Math.max(created_at, last_turn_at ?? 0)));
  return spoke > (lastSaid(thread)?.at ?? 0) ? "agent" : "host";
}

/** The part in sight, once the card is open. */
export function useThreadTab(review: ThreadId, thread: ReviewThread, opened: boolean, typed: boolean): ThreadTab {
  const key = talkKey(review, thread.id);
  const kept = useSyncExternalStore(subscribe, () => tabs.get(key));
  const tab = kept?.tab ?? tabFor(thread, typed);
  useEffect(() => {
    const now = tabs.get(key);
    if (opened && !now) keep(key, { tab, picked: false });
    if (!opened && now && !now.picked) keep(key, null);
  }, [key, opened, tab]);
  return tab;
}
