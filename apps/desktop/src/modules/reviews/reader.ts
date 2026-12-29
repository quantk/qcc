// One reader for the window: the sidebar's count and the screen show the same answer.

import { useReducer, useSyncExternalStore } from "react";

import type { ProviderId } from "../../api/protocol.gen";
import { NEW_THREAD_MEMORY, agentChoice, readNewThreadMemory, startingProvider } from "../../state/newThread";
import { REVIEW_AGENT, type ReviewAgent, readReviewAgent, reviewMemory, reviewSettings } from "../../state/reviewQuestions";
import { isMissing } from "../../state/agents";
import { ReviewsReader, type ReviewsState } from "../../state/reviews";
import { pickableProviders } from "../../state/selectors";
import { type AppState, store, useApp } from "../../state/store";
import { readJson, saveJson } from "../../util/storage";

const EVERY_MS = 5 * 60_000;
/** Coming back to the window looks again if the answer is older. */
const STALE_MS = 60_000;

export const reviews = new ReviewsReader({
  list: (scope, fresh) => store().api.call("review.list", { scope, fresh }),
  get: (ref) => store().api.call("review.get", ref),
});

export function useReviews(): ReviewsState {
  return useSyncExternalStore(reviews.subscribe, reviews.getState);
}

/** The plugins that list reviews, in a form that changes when they do. */
export const reviewSources = (state: AppState): string =>
  state.allPlugins.flatMap((plugin) => (plugin.enabled && plugin.review_source ? [plugin.id] : [])).join(" ");

/** Keeps the list fresh while the window is in sight, and reads it again once a token or a server changed. */
export function watchReviews(): () => void {
  const canAsk = () => {
    const state = store().getState();
    return state.daemon.status === "connected" && reviewSources(state) !== "" && document.visibilityState === "visible";
  };
  const look = (options: { maxAge?: number; fresh?: boolean }) => {
    if (canAsk()) void reviews.refresh("involvingMe", options);
  };
  let known: readonly unknown[] = [];
  const changed = () => {
    const state = store().getState();
    const now = [state.daemon.status, reviewSources(state), state.secrets, state.settings];
    if (now.every((value, index) => value === known[index])) return;
    const first = known.length === 0 || known[0] !== now[0] || known[1] !== now[1];
    known = now;
    look({ fresh: !first });
  };
  const stopStore = store().subscribe(changed);
  const timer = setInterval(() => look({}), EVERY_MS);
  const back = () => look({ maxAge: STALE_MS });
  window.addEventListener("focus", back);
  document.addEventListener("visibilitychange", back);
  changed();
  return () => {
    stopStore();
    clearInterval(timer);
    window.removeEventListener("focus", back);
    document.removeEventListener("visibilitychange", back);
  };
}

const pickedAgent = () => readReviewAgent(readJson(REVIEW_AGENT));

/**
 * The agent a review starts with, which runs only once it is asked something: the one last
 * picked on a review, else the one a new thread would start with.
 */
export function reviewAgent({ plugins, agents, settings }: AppState): ProviderId | undefined {
  const installed = pickableProviders(plugins, agents).filter(({ id }) => !isMissing(agents, id));
  const picked = pickedAgent();
  const memory = reviewMemory(readNewThreadMemory(readJson(NEW_THREAD_MEMORY)), picked);
  return startingProvider(memory, reviewSettings(settings?.settings, picked), installed, null, agents?.default_provider);
}

/** What a review is started with for that agent. */
export function agentParams(state: AppState, provider: ProviderId): { provider: ProviderId; model: string | null; effort: string | null } {
  const memory = reviewMemory(readNewThreadMemory(readJson(NEW_THREAD_MEMORY)), pickedAgent());
  const { model, effort } = agentChoice(memory, state.settings?.settings, provider, state.models[provider]);
  return { provider, model, effort };
}

/** The agent the next review starts with, and a way to pick another, as one is picked on a review. */
export function useReviewAgent(): { picked: ReviewAgent | undefined; pick: (agent: ReviewAgent) => void } {
  const [, reread] = useReducer((count: number) => count + 1, 0);
  const provider = useApp(reviewAgent);
  // Its default model is known once its models are listed.
  useApp((state) => (provider ? state.models[provider] : undefined));
  return {
    picked: provider ? agentParams(store().getState(), provider) : undefined,
    pick: (agent) => {
      saveJson(REVIEW_AGENT, agent);
      reread();
    },
  };
}
