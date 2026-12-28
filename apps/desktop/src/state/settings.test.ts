import { describe, expect, it } from "vitest";

import type { Settings } from "../api/protocol.gen";
import {
  agentSummary,
  envOf,
  envRows,
  missingPrograms,
  rebaseDraft,
  sameSettings,
  withProgram,
  withProvider,
} from "./settings";

describe("settings drafts", () => {
  it("drop an agent once nothing is set for it", () => {
    let settings = withProvider({}, "codex", { model: "gpt-x" });
    expect(settings.providers).toEqual({ codex: { model: "gpt-x" } });
    settings = withProvider(settings, "codex", { model: null });
    expect(settings.providers).toEqual({});
  });

  it("keep a choice to offer an agent or not until it is left to installedness again", () => {
    let settings = withProvider({}, "codex", { enabled: false });
    expect(settings.providers).toEqual({ codex: { enabled: false } });
    settings = withProvider(settings, "codex", { enabled: null });
    expect(settings.providers).toEqual({});
  });

  it("set and clear program paths", () => {
    const settings = withProgram({}, "claude", " /opt/claude ");
    expect(settings.programs).toEqual({ claude: "/opt/claude" });
    expect(withProgram(settings, "claude", "").programs).toEqual({});
  });

  it("turn environment rows into variables", () => {
    expect(envRows({ A: "1" })).toEqual([{ name: "A", value: "1" }]);
    expect(envOf([{ name: " A ", value: "1" }, { name: "", value: "lost" }])).toEqual({ A: "1" });
  });

  it("sum up a folded agent card", () => {
    const label = (mode: string) => `mode ${mode}`;
    expect(agentSummary({}, label)).toBe("Agent's own defaults");
    expect(agentSummary({ enabled: false }, label)).toBe("Agent's own defaults");
    expect(agentSummary({ model: "opus", effort: "high", permission_mode: "auto", env: { A: "1", B: "2" } }, label)).toBe(
      "opus · high · mode auto · 2 variables",
    );
    expect(agentSummary({ env: { A: "1" } }, label)).toBe("1 variable");
  });

  it("name the programs that cannot run", () => {
    expect(
      missingPrograms([
        { name: "claude", plugins: [], path: "/bin/claude" },
        { name: "codex", plugins: [], path: null, error: "Not found" },
      ]),
    ).toEqual(["codex"]);
  });

});

describe("a draft of the settings while another client changes them", () => {
  const base: Settings = { default_provider: "claude", providers: { claude: { model: "opus" } } };

  it("keeps what was edited and takes the rest as it is now", () => {
    const draft: Settings = { ...base, resume_after_limit: true, providers: { claude: { model: "haiku" } } };
    const latest: Settings = {
      default_provider: "codex",
      providers: { claude: { model: "opus" }, codex: { effort: "high" } },
      mcp_servers: { docs: { transport: { type: "stdio", command: "docs-mcp" } } },
    };
    expect(rebaseDraft(base, draft, latest)).toEqual({
      default_provider: "codex",
      resume_after_limit: true,
      providers: { claude: { model: "haiku" }, codex: { effort: "high" } },
      mcp_servers: latest.mcp_servers,
    });
  });

  it("keeps a removal, and follows one made elsewhere", () => {
    const draft = withProvider(base, "claude", { model: null });
    expect(rebaseDraft(base, draft, { ...base, resume_after_limit: true }).providers?.claude).toBeUndefined();
    expect(rebaseDraft(base, { ...base, resume_after_limit: true }, {})).toEqual({ resume_after_limit: true });
  });

  it("has nothing of its own once it says what is saved", () => {
    expect(sameSettings({ ...base, report_children: null }, base)).toBe(true);
    expect(sameSettings({ providers: {}, default_provider: "claude" }, { default_provider: "claude" })).toBe(true);
    expect(sameSettings({ ...base, resume_after_limit: true }, base)).toBe(false);
  });
});
