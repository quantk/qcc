import { describe, expect, it } from "vitest";

import type { AgentListResult, AgentStatus, PluginInfo } from "../api/protocol.gen";
import { brokenAgents, installable, isMissing } from "./agents";
import { pickableProviders } from "./selectors";

function agent(provider: string, patch: Partial<AgentStatus> = {}): AgentStatus {
  const installed = patch.installed ?? true;
  return {
    provider,
    name: provider,
    example: false,
    installed,
    enabled: patch.choice ?? installed,
    program: { name: provider, install: `install ${provider}`, ...(installed ? { path: `/bin/${provider}` } : {}) },
    ...patch,
  };
}

const agents: AgentListResult = {
  agents: [
    agent("claude-code"),
    agent("codex", { installed: false }),
    agent("opencode", { installed: false, choice: true }),
    agent("dsh", { choice: false }),
    agent("echo", { example: true, program: null }),
  ],
  default_provider: "claude-code",
};

const plugins = agents.agents.map(
  ({ provider }) => ({ id: provider, providers: [{ id: provider, name: provider }] }) as unknown as PluginInfo,
);

const ids = (list: readonly { id?: string; provider?: string }[]) => list.map((item) => item.id ?? item.provider);

describe("which agents are offered", () => {
  it("offers what is installed or turned on, not what is missing or turned off", () => {
    expect(ids(pickableProviders(plugins, agents))).toEqual(["claude-code", "opencode", "echo"]);
  });

  it("offers every agent until the daemon has said", () => {
    expect(pickableProviders(plugins, null)).toHaveLength(plugins.length);
  });

  it("knows what to install and what to warn about", () => {
    expect(ids(installable(agents))).toEqual(["codex", "opencode"]);
    expect(ids(brokenAgents(agents, null))).toEqual(["opencode"]);
    expect(ids(brokenAgents(agents, "codex"))).toEqual(["codex", "opencode"]);
    expect(isMissing(agents, "opencode")).toBe(true);
    expect(isMissing(agents, "claude-code")).toBe(false);
    expect(isMissing(null, "codex")).toBe(false);
  });
});
