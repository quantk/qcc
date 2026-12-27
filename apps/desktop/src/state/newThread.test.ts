import { describe, expect, it } from "vitest";

import type { ModelInfo, Project, Settings } from "../api/protocol.gen";
import {
  agentChoice,
  memoryFor,
  newThreadStart,
  readNewThreadMemory,
  rememberNewThread,
  startingProvider,
} from "./newThread";

const app: Project = { id: "prj_app", name: "App", folders: ["/src/app", "/src/app-docs"], created_at: 0 };
const site: Project = { id: "prj_site", name: "Site", folders: ["/src/site"], created_at: 0 };
const projects = [app, site];

const started = { provider: "claude-code", mode: "", model: null, effort: null };

describe("newThreadStart", () => {
  it("starts outside any project when not opened from one", () => {
    const memory = { cwd: "/tmp/scratch", folders: { prj_app: "/src/app-docs" } };
    expect(newThreadStart(memory, undefined, projects)).toEqual({ project: null, cwd: "/tmp/scratch" });
    expect(newThreadStart({}, undefined, projects)).toEqual({ project: null, cwd: "" });
  });

  it("starts in the project it was opened from, in the folder last used there", () => {
    const memory = { cwd: "/tmp/scratch", folders: { prj_app: "/src/app-docs" } };
    expect(newThreadStart(memory, "prj_app", projects)).toEqual({ project: "prj_app", cwd: "/src/app-docs" });
    expect(newThreadStart(memory, "prj_site", projects)).toEqual({ project: "prj_site", cwd: "/src/site" });
  });

  it("falls back to the first folder when the remembered one left the project", () => {
    const memory = { folders: { prj_app: "/src/gone" } };
    expect(newThreadStart(memory, "prj_app", projects)).toEqual({ project: "prj_app", cwd: "/src/app" });
  });

  it("ignores a project that no longer exists", () => {
    expect(newThreadStart({ cwd: "/tmp" }, "prj_gone", projects)).toEqual({ project: null, cwd: "/tmp" });
  });
});

describe("rememberNewThread", () => {
  it("remembers the directory of a thread outside projects", () => {
    const next = rememberNewThread({ folders: { prj_app: "/src/app" } }, { ...started, project: undefined, cwd: "/tmp/x" });
    expect(next).toEqual({
      provider: "claude-code",
      agents: { "claude-code": { model: null, effort: null, mode: "" } },
      folders: { prj_app: "/src/app" },
      cwd: "/tmp/x",
    });
  });

  it("remembers a project folder for that project only", () => {
    const next = rememberNewThread({ cwd: "/tmp/x" }, { ...started, model: "haiku", project: app, cwd: "/src/app-docs" });
    expect(next.cwd).toBe("/tmp/x");
    expect(next.folders).toEqual({ prj_app: "/src/app-docs" });
    expect(next.agents?.["claude-code"]?.model).toBe("haiku");
  });

  it("remembers the choice for its agent and keeps the others", () => {
    const previous = { provider: "codex", agents: { codex: { model: "o3", effort: "high", mode: "plan" } } };
    const next = rememberNewThread(previous, { ...started, model: "haiku", project: undefined, cwd: "/tmp" });
    expect(next.agents).toEqual({
      codex: { model: "o3", effort: "high", mode: "plan" },
      "claude-code": { model: "haiku", effort: null, mode: "" },
    });
  });

  it("does not remember another directory picked inside a project", () => {
    const next = rememberNewThread({ cwd: "/tmp/x" }, { ...started, project: app, cwd: "/elsewhere" });
    expect(next.cwd).toBe("/tmp/x");
    expect(next.folders).toBeUndefined();
  });
});

describe("readNewThreadMemory", () => {
  it("reads nothing from garbage", () => {
    expect(readNewThreadMemory(null)).toEqual({});
    expect(readNewThreadMemory("x")).toEqual({});
  });

  it("turns the old project and directory into that project's folder", () => {
    const memory = readNewThreadMemory({ provider: "codex", cwd: "/src/app", project: "prj_app", model: "o3" });
    expect(memory.cwd).toBeUndefined();
    expect(memory.folders).toEqual({ prj_app: "/src/app" });
    expect(memory.provider).toBe("codex");
    expect(newThreadStart(memory, undefined, projects)).toEqual({ project: null, cwd: "" });
  });

  it("keeps an old directory chosen without a project", () => {
    expect(readNewThreadMemory({ cwd: "/tmp/x" }).cwd).toBe("/tmp/x");
  });

  it("round-trips what it remembers", () => {
    const memory = {
      provider: "codex",
      agents: { codex: { model: "o3", effort: null, mode: "plan" } },
      cwd: "/tmp/x",
      folders: { prj_app: "/src/app" },
    };
    expect(readNewThreadMemory(JSON.parse(JSON.stringify(memory)))).toEqual(memory);
  });

  it("gives the old flat choice to the agent it was made for", () => {
    const memory = readNewThreadMemory({ provider: "codex", model: "o3", effort: "high", mode: "plan" });
    expect(memory.agents).toEqual({ codex: { model: "o3", effort: "high", mode: "plan" } });
    expect(readNewThreadMemory({ provider: "codex" }).agents).toBeUndefined();
    expect(readNewThreadMemory({ model: "o3" }).agents).toBeUndefined();
  });
});

const settings = (value: Partial<Settings>) => value as Settings;
const model = (id: string, efforts: string[] = [], is_default = false): ModelInfo =>
  ({ id, name: id, is_default, efforts }) as ModelInfo;
const listed = (...items: ModelInfo[]) => ({ loading: false, items, error: null });

describe("startingProvider", () => {
  const pickable = [{ id: "claude-code" }, { id: "codex" }];

  it("prefers the default agent from the settings, then the last one used", () => {
    const memory = { provider: "codex" };
    expect(startingProvider(memory, settings({ default_provider: "claude-code" }), pickable)).toBe("claude-code");
    expect(startingProvider(memory, undefined, pickable)).toBe("codex");
  });

  it("falls back to the first agent that can be picked", () => {
    expect(startingProvider({ provider: "gone" }, undefined, pickable)).toBe("claude-code");
    expect(startingProvider({}, undefined, [])).toBeUndefined();
  });

  it("takes the daemon's default agent when nothing saved can be picked", () => {
    expect(startingProvider({}, undefined, pickable, null, "codex")).toBe("codex");
    expect(startingProvider({ provider: "claude-code" }, undefined, pickable, null, "codex")).toBe("claude-code");
    expect(startingProvider({}, settings({ default_provider: "gone" }), pickable, null, "codex")).toBe("codex");
  });
});

describe("agentChoice", () => {
  const memory = readNewThreadMemory({ provider: "codex", model: "gpt-5", effort: "high", mode: "plan" });

  it("offers an agent the choice made for it, not one made for another agent", () => {
    expect(agentChoice(memory, undefined, "codex", undefined)).toEqual({ model: "gpt-5", effort: "high", mode: "plan" });
    expect(agentChoice(memory, undefined, "claude-code", undefined)).toEqual({ model: null, effort: null, mode: "" });
  });

  it("falls back to the agent's defaults from the settings", () => {
    const defaults = settings({ providers: { "claude-code": { model: "haiku", effort: "low", permission_mode: "ask" } } });
    expect(agentChoice(memory, defaults, "claude-code", undefined)).toEqual({ model: "haiku", effort: "low", mode: "ask" });
  });

  it("drops a remembered model the agent no longer lists", () => {
    const models = listed(model("gpt-6", ["low", "high"], true));
    expect(agentChoice(memory, undefined, "codex", models)).toEqual({ model: null, effort: "high", mode: "plan" });
    const fewer = listed(model("gpt-6", ["low"], true));
    expect(agentChoice(memory, undefined, "codex", fewer)).toEqual({ model: null, effort: null, mode: "plan" });
  });

  it("keeps a remembered model while the list is unknown, or when it is listed", () => {
    const kept = { model: "gpt-5", effort: "high", mode: "plan" };
    expect(agentChoice(memory, undefined, "codex", { loading: true, items: [], error: null })).toEqual(kept);
    expect(agentChoice(memory, undefined, "codex", { loading: false, items: [], error: "offline" })).toEqual(kept);
    expect(agentChoice(memory, undefined, "codex", listed(model("gpt-5")))).toEqual(kept);
  });
});

describe("choices per project", () => {
  const pickable = [{ id: "claude-code" }, { id: "codex" }];
  const global = rememberNewThread({}, { ...started, provider: "codex", model: "o3", mode: "plan", project: undefined, cwd: "/tmp" });
  const memory = rememberNewThread(global, { ...started, model: "haiku", mode: "ask", project: app, cwd: "/src/app" });

  it("starts a project with the agent and choices last used there", () => {
    expect(startingProvider(memory, settings({ default_provider: "codex" }), pickable, "prj_app")).toBe("claude-code");
    expect(agentChoice(memoryFor(memory, "prj_app"), undefined, "claude-code", undefined)).toEqual({
      model: "haiku",
      effort: null,
      mode: "ask",
    });
  });

  it("starts a project never used with the last choices overall", () => {
    expect(startingProvider(memory, undefined, pickable, "prj_site")).toBe("claude-code");
    expect(agentChoice(memoryFor(memory, "prj_site"), undefined, "codex", undefined)).toEqual({
      model: "o3",
      effort: null,
      mode: "plan",
    });
  });

  it("keeps the last choices overall for the agents not used in the project", () => {
    expect(agentChoice(memoryFor(memory, "prj_app"), undefined, "codex", undefined)?.model).toBe("o3");
  });

  it("does not let a project's agent leak into threads outside projects", () => {
    const outside = rememberNewThread(memory, { ...started, provider: "codex", project: undefined, cwd: "/tmp" });
    expect(startingProvider(outside, undefined, pickable, "prj_app")).toBe("claude-code");
    expect(startingProvider(outside, undefined, pickable, null)).toBe("codex");
  });

  it("skips a project's agent that can no longer be picked", () => {
    expect(startingProvider(memory, settings({ default_provider: "codex" }), [{ id: "codex" }], "prj_app")).toBe("codex");
  });

  it("round-trips", () => {
    expect(readNewThreadMemory(JSON.parse(JSON.stringify(memory)))).toEqual(memory);
    expect(readNewThreadMemory({ projects: { prj_app: { agents: {} }, prj_x: 3 } }).projects).toBeUndefined();
  });
});
