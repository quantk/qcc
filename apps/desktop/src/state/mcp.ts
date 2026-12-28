import type {
  McpAuthState,
  McpOAuth,
  McpServerSettings,
  McpServerStatus,
  McpState,
  McpTransport,
  Settings,
  Thread,
  ToolBucket,
} from "../api/protocol.gen";
import { type EnvRow, envOf, envProblem, envRows } from "./settings";

export const mcpStateLabel: Record<McpState, string> = {
  starting: "Connecting",
  ready: "Ready",
  failed: "Failed",
  "needs-auth": "Needs sign-in",
  disabled: "Off",
};

export const mcpAuthLabel: Record<McpAuthState, string> = {
  "signed-in": "Signed in",
  "signed-out": "Not signed in",
  expired: "Sign-in expired",
};

export function mcpServersOf(settings: Settings | undefined): [string, McpServerSettings][] {
  return Object.entries(settings?.mcp_servers ?? {}).sort(([a], [b]) => a.localeCompare(b));
}

export function withMcpServer(settings: Settings, name: string, server: McpServerSettings | null): Settings {
  const servers = { ...settings.mcp_servers };
  if (server) servers[name] = server;
  else delete servers[name];
  return { ...settings, mcp_servers: servers };
}

export function renamedMcpServer(settings: Settings, from: string, to: string, server: McpServerSettings): Settings {
  return withMcpServer(from === to ? settings : withMcpServer(settings, from, null), to, server);
}

/** Mirrors the daemon's checks. */
export function mcpNameProblem(name: string, taken: readonly string[]): string | null {
  if (!name) return "Give the server a name";
  if (!/^[A-Za-z0-9_-]+$/.test(name)) return "Letters, digits, _ and - only: agents put the name in tool names";
  if (taken.includes(name)) return `There already is a server called ${name}`;
  return null;
}

export function transportSummary(transport: McpTransport): string {
  return transport.type === "stdio" ? joinArgs([transport.command, ...(transport.args ?? [])]) : transport.url;
}

export type McpDraft = {
  name: string;
  kind: "stdio" | "http";
  commandLine: string;
  env: EnvRow[];
  url: string;
  headers: EnvRow[];
  /** qcc signs in to the HTTP server and agents reach it through qcc. */
  oauth: McpOAuth | null;
  disabled: boolean;
};

export function draftOf(name: string, server: McpServerSettings | undefined): McpDraft {
  const transport = server?.transport;
  return {
    name,
    kind: transport?.type ?? "stdio",
    commandLine: transport?.type === "stdio" ? transportSummary(transport) : "",
    env: transport?.type === "stdio" ? envRows(transport.env) : [],
    url: transport?.type === "http" ? transport.url : "",
    headers: transport?.type === "http" ? envRows(transport.headers) : [],
    oauth: transport?.type === "http" ? (server?.oauth ?? null) : null,
    disabled: server?.disabled ?? false,
  };
}

export function serverOf(draft: McpDraft): McpServerSettings | { problem: string } {
  const disabled = draft.disabled || undefined;
  if (draft.kind === "http") {
    const url = draft.url.trim();
    if (!/^https?:\/\/./.test(url)) return { problem: "The URL must start with http:// or https://" };
    const repeated = envProblem(draft.headers);
    if (repeated) return { problem: `Headers: ${repeated}` };
    const headers = envOf(draft.headers);
    const oauth = draft.oauth && oauthOf(draft.oauth);
    if (oauth && "problem" in oauth) return oauth;
    return {
      transport: { type: "http", url, ...(Object.keys(headers).length ? { headers } : {}) },
      ...(oauth ? { oauth } : {}),
      disabled,
    };
  }
  const words = splitArgs(draft.commandLine);
  if (words === null) return { problem: "A quote is not closed" };
  const [command, ...args] = words;
  if (!command) return { problem: "Give the program that runs the server" };
  const repeated = envProblem(draft.env);
  if (repeated) return { problem: `Variables: ${repeated}` };
  const env = envOf(draft.env);
  return {
    transport: {
      type: "stdio",
      command,
      ...(args.length ? { args } : {}),
      ...(Object.keys(env).length ? { env } : {}),
    },
    disabled,
  };
}

/** Trimmed, with empty fields left out. */
export function oauthOf(oauth: McpOAuth): McpOAuth | { problem: string } {
  const trimmed: McpOAuth = {};
  for (const key of ["client_id", "client_secret", "scopes", "redirect_uri"] as const) {
    const value = oauth[key]?.trim();
    if (value) trimmed[key] = value;
  }
  if (oauth.token_auth_method) trimmed.token_auth_method = oauth.token_auth_method;
  if (trimmed.redirect_uri && !/^https?:\/\/./.test(trimmed.redirect_uri)) {
    return { problem: "The redirect URI must start with http:// or https://" };
  }
  return trimmed;
}

/** Plain shell quoting only; null when a quote is left open. */
export function splitArgs(line: string): string[] | null {
  const words: string[] = [];
  let word = "";
  let inWord = false;
  let quote: '"' | "'" | null = null;
  for (let index = 0; index < line.length; index++) {
    const char = line.charAt(index);
    if (quote === "'") {
      if (char === "'") quote = null;
      else word += char;
    } else if (char === "\\" && index + 1 < line.length) {
      word += line.charAt(++index);
      inWord = true;
    } else if (quote === '"') {
      if (char === '"') quote = null;
      else word += char;
    } else if (char === '"' || char === "'") {
      quote = char;
      inWord = true;
    } else if (/\s/.test(char)) {
      if (inWord) words.push(word);
      word = "";
      inWord = false;
    } else {
      word += char;
      inWord = true;
    }
  }
  if (quote) return null;
  if (inWord) words.push(word);
  return words;
}

export function joinArgs(words: readonly string[]): string {
  return words.map((word) => (word && /^[\w@%+=:,./-]+$/.test(word) ? word : `'${word.replaceAll("'", `'\\''`)}'`)).join(" ");
}

export type McpUsage = {
  counts: Partial<Record<McpState, number>>;
  errors: string[];
};

export function mcpUsage(threads: readonly Thread[], name: string): McpUsage {
  const counts: Partial<Record<McpState, number>> = {};
  const errors = new Set<string>();
  for (const thread of threads) {
    if (thread.archived) continue;
    const server = thread.mcp_servers?.find((candidate) => candidate.name === name);
    if (!server) continue;
    counts[server.state] = (counts[server.state] ?? 0) + 1;
    if (server.error) errors.add(server.error);
  }
  return { counts, errors: [...errors] };
}

/** A server from an agent's own configuration, not given by qcc. */
export type AgentMcpServer = { name: string; providers: string[]; usage: McpUsage };

export function agentOwnMcpServers(threads: readonly Thread[], settings: Settings | undefined): AgentMcpServer[] {
  const ours = new Set(Object.keys(settings?.mcp_servers ?? {}));
  const providers = new Map<string, Set<string>>();
  for (const thread of threads) {
    if (thread.archived) continue;
    for (const server of thread.mcp_servers ?? []) {
      if (ours.has(server.name)) continue;
      const seen = providers.get(server.name) ?? new Set<string>();
      seen.add(thread.provider);
      providers.set(server.name, seen);
    }
  }
  return [...providers.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([name, seen]) => ({ name, providers: [...seen].sort(), usage: mcpUsage(threads, name) }));
}

export type ThreadMcpRow = {
  name: string;
  status: McpServerStatus | undefined;
  off: boolean;
  ours: boolean;
  /** Off for the thread, but the session has not taken the change yet. */
  pending: boolean;
  /** On for the thread, but the session has not taken the change yet. */
  pendingOn: boolean;
};

/** Every server the thread can switch stays in sight, even when the session does not report it. */
export function threadMcpRows(thread: Thread, settings: Settings | undefined): ThreadMcpRow[] {
  const ours = settings?.mcp_servers ?? {};
  const off = new Set(thread.mcp_disabled ?? []);
  const reported = thread.mcp_servers ?? [];
  // Only qcc's servers are the thread's to switch, so only theirs can wait for a
  // session to take a change; an agent's own may be off in its own settings.
  const rows: ThreadMcpRow[] = reported.map((status) => ({
    name: status.name,
    status,
    off: off.has(status.name),
    ours: status.name in ours,
    pending: status.name in ours && off.has(status.name) && status.state !== "disabled",
    pendingOn: status.name in ours && !off.has(status.name) && status.state === "disabled",
  }));
  const listed = (name: string) => rows.some((row) => row.name === name);
  for (const name of [...off].sort()) {
    if (!listed(name)) rows.push({ name, status: undefined, off: true, ours: name in ours, pending: false, pendingOn: false });
  }
  for (const [name, server] of mcpServersOf(settings)) {
    if (!server.disabled && !listed(name)) {
      rows.push({ name, status: undefined, off: false, ours: true, pending: false, pendingOn: false });
    }
  }
  return rows;
}

/** How a server stands across the threads that report it; `unreported` when none does. */
export type McpOverall = McpState | "unreported";

/** The worst first: a server failing in one thread needs a look even if it works in others. */
const SEVERITY: McpState[] = ["failed", "needs-auth", "starting", "ready", "disabled"];

export function mcpOverall(usage: McpUsage, server?: McpServerSettings): McpOverall {
  if (server?.disabled) return "disabled";
  return SEVERITY.find((state) => usage.counts[state]) ?? "unreported";
}

/** A row of the MCP screen: a server set up in qcc (`server`) or one from the agents' own configuration. */
export type McpEntry = {
  name: string;
  server?: McpServerSettings;
  /** The agents whose threads report it. */
  providers: string[];
  usage: McpUsage;
  state: McpOverall;
  /** Threads that report it, except those it is off in. */
  threads: number;
};

function inUse(usage: McpUsage): number {
  return Object.entries(usage.counts).reduce((sum, [state, count]) => (state === "disabled" ? sum : sum + (count ?? 0)), 0);
}

function reportingProviders(threads: readonly Thread[], name: string): string[] {
  const seen = new Set<string>();
  for (const thread of threads) {
    if (!thread.archived && thread.mcp_servers?.some((server) => server.name === name)) seen.add(thread.provider);
  }
  return [...seen].sort();
}

export function mcpEntries(threads: readonly Thread[], settings: Settings | undefined): { managed: McpEntry[]; agents: McpEntry[] } {
  const managed = mcpServersOf(settings).map(([name, server]): McpEntry => {
    const usage = mcpUsage(threads, name);
    return { name, server, providers: reportingProviders(threads, name), usage, state: mcpOverall(usage, server), threads: inUse(usage) };
  });
  const agents = agentOwnMcpServers(threads, settings).map(
    ({ name, providers, usage }): McpEntry => ({ name, providers, usage, state: mcpOverall(usage), threads: inUse(usage) }),
  );
  return { managed, agents };
}

/** The counters at the top of the MCP screen, each a filter of its list. */
export type McpFilter = "ready" | "needs-auth" | "disabled" | "failed";

export const MCP_FILTERS: McpFilter[] = ["ready", "needs-auth", "disabled", "failed"];

export function mcpCounts(entries: readonly McpEntry[]): Record<McpFilter, number> {
  const counts: Record<McpFilter, number> = { ready: 0, "needs-auth": 0, disabled: 0, failed: 0 };
  for (const entry of entries) {
    if ((MCP_FILTERS as string[]).includes(entry.state)) counts[entry.state as McpFilter]++;
  }
  return counts;
}

/** `describe` gives the words beyond the name a query may match: the command or URL, the agents' names. */
export function filterMcpEntries(
  entries: readonly McpEntry[],
  filter: McpFilter | null,
  query: string,
  describe: (entry: McpEntry) => string,
): McpEntry[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return entries.filter((entry) => {
    if (filter && entry.state !== filter) return false;
    const text = `${entry.name} ${describe(entry)}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
}

export type McpToolUse = { name: string; calls: number; failed: number };

/**
 * The server's tools that agents called, from the usage statistics: the client learns of a
 * tool only when one is called. Claude Code names them `mcp__<server>__<tool>`; the prefix goes.
 */
export function mcpToolsOf(buckets: readonly ToolBucket[], server: string): McpToolUse[] {
  const tools = new Map<string, McpToolUse>();
  const prefix = `mcp__${server}__`;
  for (const bucket of buckets) {
    if (bucket.kind !== "mcp" || bucket.server !== server) continue;
    const name = bucket.name.startsWith(prefix) ? bucket.name.slice(prefix.length) : bucket.name;
    const tool = tools.get(name) ?? { name, calls: 0, failed: 0 };
    tool.calls += bucket.calls;
    tool.failed += bucket.failed;
    tools.set(name, tool);
  }
  return [...tools.values()].sort((a, b) => b.calls - a.calls || a.name.localeCompare(b.name));
}

/** How a server stands in one thread: off there, as its session reports it, or not reported. */
export function threadMcpState(row: ThreadMcpRow): McpOverall {
  return row.off ? "disabled" : (row.status?.state ?? "unreported");
}

const SUMMARY_ORDER: McpOverall[] = ["ready", "needs-auth", "starting", "failed", "disabled", "unreported"];

const summaryWord: Record<McpOverall, string> = {
  ready: "ready",
  "needs-auth": "need sign-in",
  starting: "starting",
  failed: "failed",
  disabled: "off",
  unreported: "not reported",
};

/** `3 ready · 3 need sign-in · 1 off`, as parts; the states no server is in are left out. */
export function threadMcpSummary(rows: readonly ThreadMcpRow[]): { state: McpOverall; count: number; label: string }[] {
  const counts = new Map<McpOverall, number>();
  for (const row of rows) counts.set(threadMcpState(row), (counts.get(threadMcpState(row)) ?? 0) + 1);
  return SUMMARY_ORDER.flatMap((state) => {
    const count = counts.get(state) ?? 0;
    return count > 0 ? [{ state, count, label: `${count} ${summaryWord[state]}` }] : [];
  });
}
