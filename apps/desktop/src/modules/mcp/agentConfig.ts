/**
 * Where an agent keeps its own MCP servers, for the bundled agents. The daemon does not tell
 * (no provider reports it yet), so this is the app's knowledge of them; an agent missing here
 * is pointed to its own configuration in general words.
 */
export type AgentMcpConfig = { files: string[]; command?: string };

const KNOWN: Record<string, AgentMcpConfig> = {
  "claude-code": { files: ["~/.claude.json", ".mcp.json in the project"], command: "claude mcp" },
  codex: { files: ["~/.codex/config.toml"], command: "codex mcp" },
  opencode: { files: ["~/.config/opencode/opencode.json", "opencode.json in the project"] },
  agy: { files: ["~/.gemini/config/mcp_config.json"], command: "agy mcp" },
  cursor: {
    files: [
      "~/.cursor/mcp.json",
      ".cursor/mcp.json in the project",
      "~/.grok/config.toml",
      ".grok/config.toml in the project",
    ],
    command: "agent mcp",
  },
  dsh: { files: ["~/.dsh/cordis.patch.yml", "~/.dsh/profiles/acp/cordis.patch.yml"] },
};

export function agentMcpConfig(provider: string): AgentMcpConfig | undefined {
  return KNOWN[provider];
}
