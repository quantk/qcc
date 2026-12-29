// The agent a new review starts with: the one picked for it before it is started, else the one
// the settings name, else the one last picked, else what a new thread would start with. Once
// started, a review keeps its own, as any thread does.

import type { ModelInfo, ProviderId, ReviewRef, Settings } from "../api/protocol.gen";
import { agentOf, isMissing } from "./agents";
import { chosenModel, modelLabel, runningModelLabel } from "./models";
import { type NewThreadMemory, agentChoice, startingProvider } from "./newThread";
import { reviewKey } from "./reviews";
import { pickableProviders, providerName } from "./selectors";
import type { AppState } from "./store";

/** Null: what a new thread of the agent gets when none is named. */
export type PickedAgent = { provider: ProviderId; model: string | null; effort: string | null };

/** Where this window's storage keeps the agent last picked while the settings name none. */
export const REVIEW_AGENT = "qcc.review-agent";

/** Where it keeps those picked for one review that is not started yet. */
export const REVIEW_PICKS = "qcc.review-picks";

/** The oldest are forgotten: most reviews picked for are started, or never will be. */
const PICKS_KEPT = 50;

export function readReviewAgent(raw: unknown): PickedAgent | null {
  const { provider, model, effort } = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  if (typeof provider !== "string" || !provider) return null;
  const text = (value: unknown) => (typeof value === "string" && value ? value : null);
  return { provider, model: text(model), effort: text(effort) };
}

/** By `reviewKey`, the latest last. */
export type ReviewPicks = readonly (readonly [string, PickedAgent])[];

export function readReviewPicks(raw: unknown): ReviewPicks {
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((entry: unknown) => {
    const [key, picked] = Array.isArray(entry) ? (entry as unknown[]) : [];
    const agent = readReviewAgent(picked);
    return typeof key === "string" && agent ? [[key, agent] as const] : [];
  });
}

/** A null agent forgets the pick. */
export function withReviewPick(picks: ReviewPicks, at: ReviewRef, agent: PickedAgent | null): ReviewPicks {
  const key = reviewKey(at);
  const others = picks.filter(([other]) => other !== key);
  return agent ? [...others, [key, agent] as const].slice(-PICKS_KEPT) : others;
}

export const pickFor = (picks: ReviewPicks, at: ReviewRef): PickedAgent | null => picks.find(([key]) => key === reviewKey(at))?.[1] ?? null;

/** What the choice is made from: the daemon's word on agents, settings and models. */
export type AgentsKnown = Pick<AppState, "plugins" | "allPlugins" | "agents" | "models"> & { settings: Settings | undefined };

/** What this window remembers. */
export type ReviewMemory = { last: PickedAgent | null; thread: NewThreadMemory };

/** `problem`: why it is not the agent, model or effort asked for, in sentences. */
export type StartingAgent = { agent: PickedAgent | undefined; problem: string | null };

/** A model or effort left open is the one the agent's new threads get, as the daemon fills it in. */
function filled(agent: PickedAgent, settings: Settings | undefined): PickedAgent {
  const own = settings?.providers?.[agent.provider];
  return { ...agent, model: agent.model ?? own?.model ?? null, effort: agent.effort ?? own?.effort ?? null };
}

export const sameAgent = (a: PickedAgent, b: PickedAgent, settings: Settings | undefined): boolean => {
  const [left, right] = [filled(a, settings), filled(b, settings)];
  return left.provider === right.provider && left.model === right.model && left.effort === right.effort;
};

/** Why the agent cannot be started now; null too while it is not known. */
export function agentTrouble({ agents }: AgentsKnown, provider: ProviderId): string | null {
  if (!agents) return null;
  const agent = agentOf(agents, provider);
  if (!agent) return "is not there: its plugin is turned off, cannot start or is gone";
  if (!agent.installed) return "is not installed";
  return agent.enabled ? null : "is turned off";
}

/** The agent with the model and effort it still has, and what of those asked for it has not. */
function fitted(known: AgentsKnown, asked: PickedAgent, by: string): { agent: PickedAgent; problem: string | null } {
  const list = known.models[asked.provider];
  const models: readonly ModelInfo[] = list && !list.loading && !list.error ? list.items : [];
  const problems: string[] = [];
  let { model, effort } = asked;
  if (model && models.length > 0 && !models.some((candidate) => candidate.id === model)) {
    const instead = filled({ ...asked, model: null }, known.settings).model;
    const name = instead ? modelLabel(models, instead) : "its default model";
    problems.push(`${providerName(known.allPlugins, asked.provider)} has no model ${model}${by}. Using ${name} instead.`);
    model = null;
  }
  const info = chosenModel(models, filled({ ...asked, model }, known.settings).model);
  if (effort && info && !info.efforts?.includes(effort)) {
    problems.push(`${info.name} has no ${effort} effort${by}. Using its default instead.`);
    effort = null;
  }
  return { agent: filled({ ...asked, model, effort }, known.settings), problem: problems.join(" ") || null };
}

/** With none set: the one last picked, else what a new thread would start with. */
function unsetAgent({ plugins, agents, settings, models }: AgentsKnown, { last, thread }: ReviewMemory): PickedAgent | undefined {
  const installed = pickableProviders(plugins, agents).filter(({ id }) => !isMissing(agents, id));
  const memory: NewThreadMemory = last
    ? { ...thread, provider: last.provider, agents: { ...thread.agents, [last.provider]: { model: last.model, effort: last.effort, mode: "" } } }
    : thread;
  const wanted = settings && last ? { ...settings, default_provider: last.provider } : settings;
  const provider = startingProvider(memory, wanted, installed, null, agents?.default_provider);
  if (!provider) return undefined;
  const { model, effort } = agentChoice(memory, settings, provider, models[provider]);
  return { provider, model, effort };
}

/** "Claude Code · Opus · high effort" */
export function agentWords({ allPlugins, models }: AgentsKnown, { provider, model, effort }: PickedAgent): string {
  return [providerName(allPlugins, provider), runningModelLabel(models[provider]?.items ?? [], { model }), effort && `${effort} effort`]
    .filter(Boolean)
    .join(" · ");
}

const SET = ", set in Settings → Reviews";

/** What a review starts with. `picked`: what was picked for this one. `by`: how to call what the settings name. */
export function startingAgent(known: AgentsKnown, memory: ReviewMemory, picked: PickedAgent | null, by = SET): StartingAgent {
  const set = setAgentOf(known.settings);
  const asked = [...(picked ? [{ agent: picked, by: ", picked for this review" }] : []), ...(set ? [{ agent: set, by }] : [])];
  let trouble: string | null = null;
  for (const { agent, by } of asked) {
    const why = agentTrouble(known, agent.provider);
    if (!why) {
      const { agent: fits, problem } = fitted(known, agent, by);
      if (!trouble) return { agent: fits, problem };
      return { agent: fits, problem: [`${trouble} Using ${agentWords(known, fits)} instead.`, problem].filter(Boolean).join(" ") };
    }
    trouble ??= `${providerName(known.allPlugins, agent.provider)}${by}${by && ","} ${why}.`;
  }
  const agent = unsetAgent(known, memory);
  return { agent, problem: trouble && (agent ? `${trouble} Using ${agentWords(known, agent)} instead.` : trouble) };
}

export function setAgentOf(settings: Settings | undefined): PickedAgent | null {
  const set = settings?.reviews?.agent;
  return set ? { provider: set.provider, model: set.model ?? null, effort: set.effort ?? null } : null;
}

/** Null goes back to the one last picked. */
export function withSetAgent(settings: Settings, agent: PickedAgent | null): Settings {
  return { ...settings, reviews: { ...settings.reviews, agent } };
}
