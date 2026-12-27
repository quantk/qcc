import type { AgentListResult, AgentStatus, ProviderId } from "../api/protocol.gen";

export function agentOf(agents: AgentListResult | null, provider: ProviderId): AgentStatus | undefined {
  return agents?.agents.find((agent) => agent.provider === provider);
}

/** True only for an agent the daemon looked for and did not find. */
export function isMissing(agents: AgentListResult | null, provider: ProviderId): boolean {
  return agentOf(agents, provider)?.installed === false;
}

/** The agents a user could install: real ones whose program is not found. */
export function installable(agents: AgentListResult | null): AgentStatus[] {
  return agents?.agents.filter((agent) => !agent.example && !agent.installed && agent.program) ?? [];
}

/** The agents to tell the user about: offered, or named as the default, and not there to run. */
export function brokenAgents(agents: AgentListResult | null, defaultProvider: ProviderId | null | undefined): AgentStatus[] {
  return (
    agents?.agents.filter((agent) => !agent.installed && (agent.enabled || agent.provider === defaultProvider)) ?? []
  );
}
