import { describe, expect, it } from "vitest";

import type { AgentStatus, ModelInfo, PluginInfo, ReviewAgent, Settings } from "../api/protocol.gen";
import {
  type AgentsKnown,
  type PickedAgent,
  type ReviewMemory,
  pickFor,
  readReviewAgent,
  readReviewPicks,
  sameAgent,
  startingAgent,
  withReviewPick,
  withSetAgent,
} from "./reviewAgent";
import { sameSettings } from "./settings";

const model = (id: string, name: string, efforts: string[], is_default = false): ModelInfo => ({ id, name, efforts, is_default });
const plugin = (id: string, name: string) => ({ id, enabled: true, providers: [{ id, name, capabilities: {} }] }) as unknown as PluginInfo;
const status = (provider: string, patch: Partial<AgentStatus> = {}): AgentStatus => ({
  provider,
  name: provider,
  example: false,
  installed: true,
  enabled: true,
  ...patch,
});
const listed = (...items: ModelInfo[]) => ({ loading: false, error: null, items });

const plugins = [plugin("claude", "Claude Code"), plugin("codex", "Codex")];
const base: AgentsKnown = {
  plugins,
  allPlugins: plugins,
  agents: { agents: [status("claude"), status("codex")], default_provider: "claude" },
  settings: {},
  models: {
    claude: listed(model("sonnet", "Sonnet", ["low", "high"], true), model("haiku", "Haiku", [])),
    codex: listed(model("gpt", "GPT", ["low", "xhigh"], true)),
  },
};
const none: ReviewMemory = { last: null, thread: {} };
const picked = (provider: string, model: string | null = null, effort: string | null = null): PickedAgent => ({ provider, model, effort });
const set = (agent: ReviewAgent, more: Settings = {}): AgentsKnown => ({ ...base, settings: { ...more, reviews: { agent } } });

describe("the agent of a new review while none is set", () => {
  it("is the one last picked, else what a new thread starts with", () => {
    const thread = { provider: "codex", agents: { codex: { model: "gpt", effort: "low", mode: "full" } } };
    expect(startingAgent(base, none, null)).toEqual({ agent: picked("claude"), problem: null });
    expect(startingAgent(base, { last: null, thread }, null).agent).toEqual(picked("codex", "gpt", "low"));
    expect(startingAgent(base, { last: picked("claude", "haiku"), thread }, null).agent).toEqual(picked("claude", "haiku"));
    const settings = { default_provider: "codex" };
    expect(startingAgent({ ...base, settings }, { last: picked("claude", "haiku"), thread }, null).agent?.provider).toBe("claude");
  });

  it("is none where no agent is there", () => {
    const agents = { agents: [status("claude", { installed: false }), status("codex", { installed: false })] };
    expect(startingAgent({ ...base, agents }, none, null)).toEqual({ agent: undefined, problem: null });
  });
});

describe("the agent the settings name", () => {
  const last: ReviewMemory = { last: picked("claude", "haiku"), thread: { provider: "claude" } };

  it("goes before the last pick, with what its new threads get where nothing is named", () => {
    expect(startingAgent(set({ provider: "codex", effort: "xhigh" }), last, null)).toEqual({ agent: picked("codex", null, "xhigh"), problem: null });
    const own = { providers: { codex: { model: "gpt", effort: "low" } } };
    expect(startingAgent(set({ provider: "codex" }, own), last, null).agent).toEqual(picked("codex", "gpt", "low"));
  });

  it("gives way to the one picked for a review", () => {
    const known = set({ provider: "codex" });
    expect(startingAgent(known, last, picked("claude", "sonnet", "high"))).toEqual({ agent: picked("claude", "sonnet", "high"), problem: null });
  });

  it.each([
    ["is not installed", [status("claude"), status("codex", { installed: false })]],
    ["is turned off", [status("claude"), status("codex", { enabled: false })]],
    ["is not there: its plugin", [status("claude")]],
  ])("that %s is replaced, and that is said", (why, agents) => {
    const starting = startingAgent({ ...set({ provider: "codex" }), agents: { agents } }, last, null);
    expect(starting.agent).toEqual(picked("claude", "haiku"));
    expect(starting.problem).toContain(`Codex, set in Settings → Reviews, ${why}`);
    expect(starting.problem).toContain("Using Claude Code · Haiku instead.");
  });

  it("runs another model or effort where it no longer has the one set, and that is said", () => {
    const gone = startingAgent(set({ provider: "claude", model: "opus", effort: "high" }), none, null);
    expect(gone.agent).toEqual(picked("claude", null, "high"));
    expect(gone.problem).toBe("Claude Code has no model opus, set in Settings → Reviews. Using its default model instead.");
    const effort = startingAgent(set({ provider: "claude", model: "sonnet", effort: "max" }), none, null);
    expect(effort.agent).toEqual(picked("claude", "sonnet"));
    expect(effort.problem).toBe("Sonnet has no max effort, set in Settings → Reviews. Using its default instead.");
  });

  it("is taken at its word until its models and the agents are known", () => {
    const known = set({ provider: "claude", model: "opus", effort: "max" });
    const asked = { agent: picked("claude", "opus", "max"), problem: null };
    expect(startingAgent({ ...known, agents: null, models: {} }, none, null)).toEqual(asked);
    expect(startingAgent({ ...known, models: { claude: { loading: false, error: "no network", items: [] } } }, none, null)).toEqual(asked);
  });

  it("stands in for a pick whose agent is gone", () => {
    const agents = { agents: [status("claude", { installed: false }), status("codex")] };
    const starting = startingAgent({ ...set({ provider: "codex" }), agents }, none, picked("claude"));
    expect(starting.agent).toEqual(picked("codex"));
    expect(starting.problem).toBe("Claude Code, picked for this review, is not installed. Using Codex · GPT instead.");
  });

  it("leaves nothing to save once it is taken back", () => {
    const settings = withSetAgent({}, picked("codex", "gpt"));
    expect(settings.reviews?.agent).toMatchObject({ provider: "codex", model: "gpt" });
    expect(sameSettings(withSetAgent(settings, null), {})).toBe(true);
  });
});

describe("what is picked for a review before it is started", () => {
  const [one, two] = [{ plugin: "gitlab", id: "1" }, { plugin: "gitlab", id: "2" }];

  it("is kept for that review alone", () => {
    const picks = readReviewPicks(JSON.parse(JSON.stringify(withReviewPick([], one, picked("codex", "gpt")))));
    expect(pickFor(picks, one)).toEqual(picked("codex", "gpt"));
    expect(pickFor(picks, two)).toBeNull();
    expect(pickFor(withReviewPick(picks, one, picked("claude")), one)).toEqual(picked("claude"));
    expect(withReviewPick(picks, one, null)).toEqual([]);
  });

  it("does not pile up", () => {
    let picks = withReviewPick([], one, picked("codex"));
    for (let id = 100; id < 200; id++) picks = withReviewPick(picks, { plugin: "gitlab", id: String(id) }, picked("codex"));
    expect(picks).toHaveLength(50);
    expect(pickFor(picks, one)).toBeNull();
  });

  it("is none of its own where it is what the settings give", () => {
    const settings = { providers: { codex: { model: "gpt" } } };
    expect(sameAgent(picked("codex", "gpt"), picked("codex"), settings)).toBe(true);
    expect(sameAgent(picked("codex", "gpt", "low"), picked("codex"), settings)).toBe(false);
  });

  it("is read back only as it was written", () => {
    expect(readReviewAgent({ provider: "codex", model: "m", effort: "" })).toEqual(picked("codex", "m"));
    for (const raw of [null, "codex", {}, { provider: 1 }]) expect(readReviewAgent(raw)).toBeNull();
    for (const raw of [null, {}, ["x"], [["k", 1]], [[1, { provider: "codex" }]]]) expect(readReviewPicks(raw)).toEqual([]);
  });
});
