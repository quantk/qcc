import { describe, expect, it } from "vitest";

import type { PermissionMode, ProviderInfo } from "../api/protocol.gen";
import { fitMode, questionMode, reviewMode, reviewModeChoices, reviewModeNotes, reviewPrompt, withReviewMode, withReviewPrompt } from "./reviewMode";
import { sameSettings } from "./settings";

const agent = (name: string, ...permission_modes: PermissionMode[]) =>
  ({ id: name, name, capabilities: { permission_modes } }) as unknown as ProviderInfo;
const claude = agent("Claude Code", "read-only", "ask", "accept-edits", "auto", "full");
const opencode = agent("opencode", "ask", "full");
const cursor = agent("Cursor", "ask", "full");
const antigravity = agent("Antigravity", "ask", "accept-edits", "full");

describe("the mode of reviews", () => {
  it("is auto until another is set, and setting auto again leaves nothing to save", () => {
    expect(reviewMode(undefined)).toBe("auto");
    const set = withReviewMode({}, "ask");
    expect(reviewMode(set)).toBe("ask");
    expect(sameSettings(withReviewMode(set, "auto"), {})).toBe(true);
  });

  it("offers every mode and says what read-only takes away", () => {
    const choices = reviewModeChoices();
    expect(choices.map(({ value }) => value)).toEqual(["read-only", "ask", "accept-edits", "auto", "full"]);
    expect(choices[0]?.detail).toContain("skills and MCP");
  });

  it("goes to the nearest stricter one an agent has", () => {
    expect(fitMode("auto", ["ask", "accept-edits", "full"])).toBe("accept-edits");
    expect(fitMode("auto", ["ask", "full"])).toBe("ask");
    expect(fitMode("read-only", ["ask", "full"])).toBeNull();
  });

  it("is told to the user where it is not the one set", () => {
    expect(questionMode("auto", claude)).toEqual({ mode: "auto", note: null, problem: null });
    expect(questionMode("auto", opencode)).toMatchObject({ mode: "ask", note: expect.stringContaining("opencode has no Auto review") });
    expect(questionMode("read-only", opencode)).toMatchObject({ mode: null, problem: expect.stringContaining("Settings → Reviews") });
    expect(questionMode("read-only", agent("plain"))).toEqual({ mode: null, note: null, problem: null });
    expect(reviewModeNotes("auto", [claude, opencode, cursor, antigravity])).toEqual([
      "opencode, Cursor: no Auto review, so Ask every time is used.",
      "Antigravity: no Auto review, so Accept edits is used.",
    ]);
    expect(reviewModeNotes("read-only", [claude, opencode])).toEqual([
      "opencode: no Read only and nothing stricter, so questions are refused.",
    ]);
  });
});

describe("the prompt of the pre-review", () => {
  it("is qcc's until another is typed, and stays empty while it is typed anew", () => {
    expect(reviewPrompt({}, "standard")).toBe("standard");
    const own = withReviewPrompt(withReviewMode({}, "ask"), "/our-review", "standard");
    expect(reviewPrompt(own, "standard")).toBe("/our-review");
    expect(reviewMode(own)).toBe("ask");
    expect(reviewPrompt(withReviewPrompt(own, "", "standard"), "standard")).toBe("");
    expect(sameSettings(withReviewPrompt(withReviewPrompt({}, "x", "standard"), "standard", "standard"), {})).toBe(true);
  });
});
