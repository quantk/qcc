// One reader for the window: the sidebar's count and the screen show the same answer.

import { useEffect, useReducer, useSyncExternalStore } from "react";

import type { ProviderId, ReviewRef, Settings } from "../../api/protocol.gen";
import { NEW_THREAD_MEMORY, readNewThreadMemory } from "../../state/newThread";
import {
  type AgentsKnown,
  type PickedAgent,
  REVIEW_AGENT,
  REVIEW_PICKS,
  type ReviewMemory,
  type StartingAgent,
  agentWords,
  pickFor,
  readReviewAgent,
  readReviewPicks,
  sameAgent,
  setAgentOf,
  startingAgent,
  withReviewPick,
} from "../../state/reviewAgent";
import { ReviewsReader, type ReviewsState, listInputs, reviewPlugins } from "../../state/reviews";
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
  reviewPlugins(state.allPlugins)
    .map(({ id }) => id)
    .join(" ");

/** Keeps the list fresh while the window is in sight, and reads it again once a token or a server changed. */
export function watchReviews(): () => void {
  const canAsk = () => {
    const state = store().getState();
    return state.daemon.status === "connected" && reviewSources(state) !== "" && document.visibilityState === "visible";
  };
  const look = (options: { maxAge?: number; fresh?: boolean }) => {
    if (canAsk()) void reviews.refresh("involvingMe", options);
  };
  let known: readonly string[] = [];
  const changed = () => {
    const state = store().getState();
    const inputs = listInputs(state.allPlugins, state.settings?.settings, state.secrets?.secrets ?? []);
    const now = [state.daemon.status, reviewSources(state), inputs];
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

const memory = (): ReviewMemory => ({
  last: readReviewAgent(readJson(REVIEW_AGENT)),
  thread: readNewThreadMemory(readJson(NEW_THREAD_MEMORY)),
});
const picks = () => readReviewPicks(readJson(REVIEW_PICKS));

/** As the window knows it now, or with the settings as a draft has them. */
function useAgentsKnown(draft?: Settings): AgentsKnown {
  const plugins = useApp((state) => state.plugins);
  const allPlugins = useApp((state) => state.allPlugins);
  const agents = useApp((state) => state.agents);
  const models = useApp((state) => state.models);
  const saved = useApp((state) => state.settings?.settings);
  return { plugins, allPlugins, agents, models, settings: draft ?? saved };
}

/** Its default model is known, and whether it still has the one asked for, once its models are listed. */
function useModelsOf(provider: ProviderId | undefined) {
  useEffect(() => {
    if (provider) void store().loadModels(provider);
  }, [provider]);
}

/** What new reviews start with by the settings as the draft has them. */
export function useReviewer(draft: Settings): StartingAgent & { words: string | null } {
  const known = useAgentsKnown(draft);
  const starting = startingAgent(known, memory(), null, "");
  useModelsOf(starting.agent?.provider);
  return { ...starting, words: starting.agent ? agentWords(known, starting.agent) : null };
}

/** An agent slow to list its models is not waited for longer: it says itself what it does not know. */
const MODELS_PATIENCE_MS = 15_000;

function modelsListed(provider: ProviderId): Promise<void> {
  void store().loadModels(provider);
  return new Promise((resolve) => {
    const settled = () => !store().getState().models[provider]?.loading;
    if (settled()) return resolve();
    const done = () => {
      clearTimeout(timer);
      stop();
      resolve();
    };
    const timer = setTimeout(done, MODELS_PATIENCE_MS);
    const stop = store().subscribe(() => settled() && done());
  });
}

/** The agent that review starts with, and a way to pick another for it. */
export function useReviewAgent(at: ReviewRef): StartingAgent & {
  pick: (agent: PickedAgent) => void;
  /** The agent to start it with, or null if what is shown changed on the last look at its models. */
  confirm: () => Promise<PickedAgent | null>;
  /** It is started: its thread remembers the agent from now on. */
  started: () => void;
} {
  const [, reread] = useReducer((count: number) => count + 1, 0);
  const known = useAgentsKnown();
  const starting = startingAgent(known, memory(), pickFor(picks(), at));
  useModelsOf(starting.agent?.provider);
  const keep = (agent: PickedAgent | null) => {
    saveJson(REVIEW_PICKS, withReviewPick(picks(), at, agent));
    reread();
  };
  return {
    ...starting,
    pick: (agent) => {
      const { settings } = known;
      const set = setAgentOf(settings);
      if (!set) saveJson(REVIEW_AGENT, agent);
      keep(set && !sameAgent(agent, set, settings) ? agent : null);
    },
    confirm: async () => {
      const { agent } = starting;
      if (!agent) return null;
      await modelsListed(agent.provider);
      const state = store().getState();
      const now = startingAgent({ ...state, settings: state.settings?.settings }, memory(), pickFor(picks(), at));
      return now.agent && sameAgent(now.agent, agent, state.settings?.settings) ? now.agent : null;
    },
    started: () => keep(null),
  };
}
