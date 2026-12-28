import { describe, expect, it } from "vitest";

import type { McpServerStatus, Settings, Thread, ToolBucket } from "../api/protocol.gen";
import {
  agentOwnMcpServers,
  threadMcpRows,
  threadMcpSummary,
  draftOf,
  filterMcpEntries,
  joinArgs,
  mcpCounts,
  mcpEntries,
  mcpToolsOf,
  mcpNameProblem,
  mcpUsage,
  renamedMcpServer,
  serverOf,
  splitArgs,
  withMcpServer,
} from "./mcp";

function thread(id: string, provider: string, servers: McpServerStatus[], archived = false): Thread {
  return {
    id,
    provider,
    cwd: "/work",
    status: "idle",
    created_at: 1,
    updated_at: 1,
    last_seq: 1,
    mcp_servers: servers,
    archived,
  } as Thread;
}

describe("command lines", () => {
  it("split as a shell would and join back", () => {
    expect(splitArgs(`npx -y "my server" 'a "b"' c\\ d`)).toEqual(["npx", "-y", "my server", 'a "b"', "c d"]);
    expect(splitArgs(`  `)).toEqual([]);
    expect(splitArgs(`""`)).toEqual([""]);
    expect(splitArgs(`npx "open`)).toBeNull();
    const words = ["npx", "-y", "my server", "it's", "", "--url=https://x/y"];
    expect(splitArgs(joinArgs(words))).toEqual(words);
    expect(joinArgs(["npx", "-y", "docs"])).toBe("npx -y docs");
  });
});

describe("server drafts", () => {
  it("become the server they describe, and come back from it", () => {
    const draft = { ...draftOf("docs", undefined), commandLine: "npx -y docs", env: [{ name: "TOKEN", value: "t" }] };
    const server = serverOf(draft);
    expect(server).toEqual({
      transport: { type: "stdio", command: "npx", args: ["-y", "docs"], env: { TOKEN: "t" } },
      disabled: undefined,
    });
    expect(draftOf("docs", server as never)).toEqual({ ...draft, disabled: false });

    const http = serverOf({ ...draftOf("web", undefined), kind: "http", url: " https://x/mcp ", disabled: true });
    expect(http).toEqual({ transport: { type: "http", url: "https://x/mcp" }, disabled: true });
  });

  it("keep how an HTTP server signs in through an edit", () => {
    const oauth = { client_id: "c-1" };
    const signing = { transport: { type: "http" as const, url: "https://x/mcp" }, oauth };
    const edited = serverOf({ ...draftOf("web", signing), url: "https://y/mcp" });
    expect(edited).toEqual({ transport: { type: "http", url: "https://y/mcp" }, oauth, disabled: undefined });
    // A program does not sign in.
    expect(serverOf({ ...draftOf("web", signing), kind: "stdio", commandLine: "x" })).not.toHaveProperty("oauth");
  });

  it("keep a redirect URI and client id, trimmed, and leave out empty ones", () => {
    const draft = { ...draftOf("shop", undefined), kind: "http" as const, url: "https://x/mcp" };
    const oauth = { client_id: " c-1 ", redirect_uri: " http://localhost:3000/callback", scopes: "" };
    expect(serverOf({ ...draft, oauth })).toEqual({
      transport: { type: "http", url: "https://x/mcp" },
      oauth: { client_id: "c-1", redirect_uri: "http://localhost:3000/callback" },
      disabled: undefined,
    });
    expect(serverOf({ ...draft, oauth: { redirect_uri: "localhost:3000" } })).toHaveProperty("problem");
    const post = serverOf({ ...draft, oauth: { client_id: "c-1", token_auth_method: "client_secret_post" } });
    expect(post).toHaveProperty("oauth", { client_id: "c-1", token_auth_method: "client_secret_post" });
  });

  it("refuse a variable or a header named twice rather than drop one", () => {
    const rows = [
      { name: "A", value: "1" },
      { name: " A ", value: "2" },
    ];
    const stdio = { ...draftOf("docs", undefined), commandLine: "x", env: rows };
    expect(serverOf(stdio)).toEqual({ problem: "Variables: A is named twice" });
    const http = { ...draftOf("web", undefined), kind: "http" as const, url: "https://x/mcp", headers: rows };
    expect(serverOf(http)).toEqual({ problem: "Headers: A is named twice" });
  });

  it("say what is missing", () => {
    expect(serverOf(draftOf("docs", undefined))).toEqual({ problem: "Give the program that runs the server" });
    expect(serverOf({ ...draftOf("docs", undefined), commandLine: "npx 'x" })).toEqual({ problem: "A quote is not closed" });
    expect(serverOf({ ...draftOf("web", undefined), kind: "http", url: "ftp://x" })).toHaveProperty("problem");
    expect(mcpNameProblem("docs-2_x", [])).toBeNull();
    expect(mcpNameProblem("my docs", [])).toMatch(/Letters/);
    expect(mcpNameProblem("docs", ["docs"])).toMatch(/already/);
  });
});

describe("settings", () => {
  it("add, rename and remove servers without touching the rest", () => {
    const server = { transport: { type: "stdio" as const, command: "npx" } };
    const base: Settings = { default_provider: "codex" };
    const added = withMcpServer(base, "docs", server);
    expect(added).toEqual({ default_provider: "codex", mcp_servers: { docs: server } });
    expect(renamedMcpServer(added, "docs", "notes", server).mcp_servers).toEqual({ notes: server });
    expect(withMcpServer(added, "docs", null).mcp_servers).toEqual({});
  });
});

describe("statuses", () => {
  const threads = [
    thread("a", "codex", [
      { name: "docs", state: "ready" },
      { name: "playwright", state: "failed", error: "no browser" },
    ]),
    thread("b", "claude-code", [
      { name: "docs", state: "failed", error: "ENOENT" },
      { name: "playwright", state: "ready" },
    ]),
    thread("c", "codex", [{ name: "docs", state: "failed", error: "ENOENT" }], true),
  ];

  it("are summed up over the live threads", () => {
    expect(mcpUsage(threads, "docs")).toEqual({ counts: { ready: 1, failed: 1 }, errors: ["ENOENT"] });
    expect(mcpUsage(threads, "nope")).toEqual({ counts: {}, errors: [] });
  });

  it("tell the agents' own servers from qcc's", () => {
    const settings: Settings = { mcp_servers: { docs: { transport: { type: "stdio", command: "npx" } } } };
    expect(agentOwnMcpServers(threads, settings)).toEqual([
      {
        name: "playwright",
        providers: ["claude-code", "codex"],
        usage: { counts: { failed: 1, ready: 1 }, errors: ["no browser"] },
      },
    ]);
  });
});

describe("a thread's servers", () => {
  it("list what the session reports, then what it keeps off, and what waits for the next session", () => {
    const settings: Settings = { mcp_servers: { docs: { transport: { type: "stdio", command: "npx" } } } };
    const settings2: Settings = {
      mcp_servers: {
        docs: { transport: { type: "stdio", command: "npx" } },
        web: { transport: { type: "http", url: "https://x" } },
        notes: { transport: { type: "stdio", command: "uvx" } },
      },
    };
    const rows = threadMcpRows(
      {
        ...thread("a", "claude-code", [
          { name: "web", state: "ready" },
          { name: "notes", state: "disabled" },
          { name: "playwright", state: "ready" },
          { name: "blender", state: "disabled" },
        ]),
        mcp_disabled: ["docs", "playwright", "web"],
      },
      settings2,
    );
    expect(rows.map(({ name, off, ours, pending, pendingOn }) => ({ name, off, ours, pending, pendingOn }))).toEqual([
      { name: "web", off: true, ours: true, pending: true, pendingOn: false },
      { name: "notes", off: false, ours: true, pending: false, pendingOn: true },
      // The agent's own: shown as reported, never waiting on the thread.
      { name: "playwright", off: true, ours: false, pending: false, pendingOn: false },
      { name: "blender", off: false, ours: false, pending: false, pendingOn: false },
      { name: "docs", off: true, ours: true, pending: false, pendingOn: false },
    ]);
    // Turned back on before a session took it: still listed, as qcc's.
    const again = threadMcpRows({ ...thread("b", "codex", []), mcp_disabled: [] }, settings);
    expect(again.map((row) => [row.name, row.off, row.status])).toEqual([["docs", false, undefined]]);
  });

  it("are summed up by how they stand in the thread", () => {
    const rows = threadMcpRows(
      {
        ...thread("a", "claude-code", [
          { name: "web", state: "ready" },
          { name: "mail", state: "needs-auth" },
          { name: "drive", state: "needs-auth" },
          { name: "docs", state: "ready" },
        ]),
        mcp_disabled: ["docs"],
      },
      { mcp_servers: { notes: { transport: { type: "stdio", command: "uvx" } } } },
    );
    expect(threadMcpSummary(rows).map((part) => part.label)).toEqual(["1 ready", "2 need sign-in", "1 off", "1 not reported"]);
  });
});

describe("the MCP screen", () => {
  const settings = {
    mcp_servers: {
      docs: { transport: { type: "http", url: "https://docs.example/mcp" } },
      files: { transport: { type: "stdio", command: "npx", args: ["files"] } },
      old: { transport: { type: "stdio", command: "old" }, disabled: true },
    },
  } as Settings;
  const threads = [
    thread("a", "claude-code", [
      { name: "docs", state: "ready" },
      { name: "files", state: "failed", error: "spawn npx ENOENT" },
      { name: "github", state: "needs-auth" },
    ]),
    thread("b", "codex", [
      { name: "docs", state: "ready" },
      { name: "files", state: "ready" },
      { name: "github", state: "ready" },
      { name: "linear", state: "disabled" },
    ]),
    thread("c", "codex", [{ name: "docs", state: "disabled" }]),
  ];

  it("gives each server its worst state and the threads it is in use in", () => {
    const { managed, agents } = mcpEntries(threads, settings);
    expect(managed.map((entry) => [entry.name, entry.state, entry.threads])).toEqual([
      ["docs", "ready", 2],
      ["files", "failed", 2],
      ["old", "disabled", 0],
    ]);
    expect(managed[0]?.providers).toEqual(["claude-code", "codex"]);
    expect(agents.map((entry) => [entry.name, entry.state, entry.providers])).toEqual([
      ["github", "needs-auth", ["claude-code", "codex"]],
      ["linear", "disabled", ["codex"]],
    ]);
    expect(mcpEntries([], settings).managed[1]?.state).toBe("unreported");
  });

  it("counts and filters by state and by words", () => {
    const { managed, agents } = mcpEntries(threads, settings);
    const all = [...managed, ...agents];
    expect(mcpCounts(all)).toEqual({ ready: 1, "needs-auth": 1, disabled: 2, failed: 1 });
    const describe = (entry: { providers: string[] }) => entry.providers.join(" ");
    expect(filterMcpEntries(all, "disabled", "", describe).map((entry) => entry.name)).toEqual(["old", "linear"]);
    expect(filterMcpEntries(all, null, "CODEX  gi", describe).map((entry) => entry.name)).toEqual(["github"]);
    expect(filterMcpEntries(all, "ready", "nothing", describe)).toEqual([]);
  });

  it("collects a server's tools from the usage statistics", () => {
    const bucket = (name: string, server: string | null, calls: number, failed = 0) =>
      ({ thread_id: "a", hour: 0, kind: server ? "mcp" : "tool", name, server, calls, failed }) as ToolBucket;
    const tools = mcpToolsOf(
      [
        bucket("mcp__docs__search", "docs", 2, 1),
        bucket("search", "docs", 3),
        bucket("fetch", "docs", 1),
        bucket("fetch", "files", 9),
        bucket("Read", null, 5),
      ],
      "docs",
    );
    expect(tools).toEqual([
      { name: "search", calls: 5, failed: 1 },
      { name: "fetch", calls: 1, failed: 0 },
    ]);
  });
});
