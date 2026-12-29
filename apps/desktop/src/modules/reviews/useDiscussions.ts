// What people say of the change under review, as the daemon has it, and every thread of the
// review. The code host is asked when the review opens and when the user comes back to the window;
// the daemon asks it too, with the list of reviews and after an answer was sent.

import { useEffect, useMemo } from "react";

import type { KeptDiscussions, Thread } from "../../api/protocol.gen";
import { NOTHING_KEPT, type ReviewThread, reviewThreads } from "../../state/reviewThreads";
import { questionsOf } from "../../state/reviewQuestions";
import { store, useApp } from "../../state/store";

/** Looking elsewhere for a moment is no reason to ask again. */
const STALE_MS = 10_000;

export function useDiscussions({ id, archived = false }: Thread): KeptDiscussions {
  const connected = useApp((state) => state.daemon.status === "connected");
  useEffect(() => {
    if (!connected) return;
    // The last known is there at once, however long the code host takes.
    void store().readDiscussions(id);
    if (archived) return;
    void store().readDiscussions(id, true);
    const back = () => {
      const read = store().getState().discussions[id]?.read_at ?? 0;
      if (document.visibilityState === "visible" && Date.now() - read > STALE_MS) void store().readDiscussions(id, true);
    };
    window.addEventListener("focus", back);
    document.addEventListener("visibilitychange", back);
    return () => {
      window.removeEventListener("focus", back);
      document.removeEventListener("visibilitychange", back);
    };
  }, [connected, id, archived]);
  return useApp((state) => state.discussions[id]) ?? NOTHING_KEPT;
}

/** Every thread of the review, in no order. */
export function useAllThreads(review: Thread): readonly ReviewThread[] {
  const threads = useApp((state) => state.threads);
  const kept = useApp((state) => state.discussions[review.id]) ?? NOTHING_KEPT;
  return useMemo(() => reviewThreads({ review, questions: questionsOf(threads, review.id), kept }), [review, threads, kept]);
}

/** The code host as the user knows it, and whether it has discussions to show. */
export function useService(review: Thread): { service: string; discusses: boolean } {
  const plugin = review.review?.plugin;
  const source = useApp((state) => state.allPlugins.find(({ id }) => id === plugin)?.review_source);
  return { service: source?.name ?? plugin ?? "the code host", discusses: source?.discusses === true };
}
