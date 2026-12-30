import { describe, expect, it } from "vitest";

import type { Item, ItemStatus } from "../api/protocol.gen";
import {
  AGENT_SILENCE_MS,
  COMMAND_SILENCE_MS,
  currentStep,
  lastThought,
  silenceLabel,
  stepAction,
  stepWords,
  untilSilence,
  watchedSilence,
} from "./liveSteps";
import type { ItemEntry } from "./timeline";

const step = (key: string, shape: object, status: ItemStatus = "pending", ts = 0): ItemEntry =>
  ({ kind: "item", key, ts, item: { id: key, status, ...shape } as Item }) as ItemEntry;
const command = (key: string, status?: ItemStatus, extra: object = {}) => step(key, { type: "command", command: key, ...extra }, status);

describe("the step the agent is at", () => {
  it("is the last begun of those running", () => {
    expect(currentStep([command("a"), command("b"), command("c", "completed")])?.key).toBe("b");
  });

  it("is the last one when none runs, a command in the background aside", () => {
    const left = command("a", "pending", { task: { id: "t", background: true } });
    expect(currentStep([left, command("b", "completed")])?.key).toBe("b");
    expect(currentStep([])).toBeUndefined();
  });
});

describe("what is said of a step", () => {
  const said = (shape: object, status?: ItemStatus) => stepAction(step("a", shape, status).item, "/w");

  it("is what it does, or did", () => {
    expect(said({ type: "command", command: "make" })).toEqual({ text: "Running", code: "make" });
    expect(said({ type: "command", command: "make" }, "failed")).toEqual({ text: "Ran", code: "make" });
    expect(said({ type: "fileRead", path: "/w/a.rs" })).toEqual({ text: "Reading", code: "a.rs" });
    expect(said({ type: "fileChange", path: "/w/a.rs" }, "completed")).toEqual({ text: "Edited", code: "a.rs" });
    expect(said({ type: "reasoning", text: "" })).toEqual({ text: "Thinking" });
    expect(said({ type: "tool", name: "Fetch", input: { url: "x" } })).toEqual({ text: "Fetch", code: '{"url":"x"}' });
    expect(said({ type: "tool", name: "Monitor", input: { description: "the build" }, task: { id: "t" } })).toEqual({ text: "Monitor the build" });
  });

  it("goes with the last line it printed, or the sentence of its thinking", () => {
    expect(stepWords(command("a").item, "one\ntwo\n")).toBe("two");
    expect(stepWords(command("a", "completed", { output: "done\n" }).item, undefined)).toBe("done");
    expect(stepWords(command("a").item, undefined)).toBeNull();
    expect(stepWords(step("a", { type: "fileRead", path: "/a" }).item, undefined)).toBeNull();
    expect(lastThought("First.\n\nThe list empties. So **is_done** is `true`")).toBe("So is_done is true");
    expect(lastThought("## Checking the wait")).toBe("Checking the wait");
    expect(lastThought("  \n")).toBeNull();
  });
});

describe("silence", () => {
  const watched = (some: Partial<Parameters<typeof watchedSilence>[0]>) =>
    watchedSilence({ step: undefined, elsewhere: false, printedAt: undefined, tellsOutput: true, heardAt: 1000, ...some });

  it("of a command is counted from its last output, or from its start", () => {
    expect(watched({ step: command("a") })).toEqual({ of: "command", since: 0, limit: COMMAND_SILENCE_MS });
    expect(watched({ step: command("a"), printedAt: 700 })).toMatchObject({ of: "command", since: 700 });
  });

  it("of a command means nothing where its agent does not tell what it prints", () => {
    expect(watched({ step: command("a"), tellsOutput: false })).toBeNull();
    // This one did after all.
    expect(watched({ step: command("a"), tellsOutput: false, printedAt: 700 })).toMatchObject({ of: "command" });
  });

  it("of the agent counts only while nothing else runs", () => {
    const agent = { of: "agent", since: 1000, limit: AGENT_SILENCE_MS };
    expect(watched({})).toEqual(agent);
    expect(watched({ step: command("a", "completed") })).toEqual(agent);
    expect(watched({ step: step("a", { type: "reasoning", text: "" }) })).toEqual(agent);
    expect(watched({ step: step("a", { type: "tool", name: "Fetch" }) })).toBeNull();
    expect(watched({ elsewhere: true })).toBeNull();
    expect(watched({ heardAt: undefined })).toBeNull();
  });

  it("is told of from the limit on, by whole minutes", () => {
    expect(silenceLabel(0, COMMAND_SILENCE_MS, COMMAND_SILENCE_MS - 1)).toBeNull();
    expect(silenceLabel(0, COMMAND_SILENCE_MS, COMMAND_SILENCE_MS)).toBe("3m");
    expect(silenceLabel(0, AGENT_SILENCE_MS, 239_000)).toBe("3m");
    expect(silenceLabel(0, AGENT_SILENCE_MS, 65 * 60_000)).toBe("1h 5m");
    expect(silenceLabel(undefined, AGENT_SILENCE_MS, 1e9)).toBeNull();
    expect(untilSilence(0, COMMAND_SILENCE_MS, 60_000)).toBe(120_000);
    expect(untilSilence(0, COMMAND_SILENCE_MS, 190_000)).toBe(50_000);
  });
});
