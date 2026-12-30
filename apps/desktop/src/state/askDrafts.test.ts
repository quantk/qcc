import { describe, expect, it } from "vitest";

import type { CodePlace } from "../api/protocol.gen";
import { askDraft, closeAskDraft, forgetUnsaved, moveAskDraft, setAskDraft } from "./askDrafts";

const place = (line: number): CodePlace => ({ path: "a.rs", lines: [{ new: line, text: "x" }] });
const type = (review: string, text: string, to: "agent" | "author" = "author") => setAskDraft(review, { ...askDraft(review)!, to, text });

describe("the field of a change", () => {
  it("speaks to the agent at first, and goes to other lines with its text and whom it is for", () => {
    moveAskDraft("r1", place(1), true);
    expect(askDraft("r1")).toMatchObject({ to: "agent", text: "", place: place(1) });
    type("r1", "Why?");
    moveAskDraft("r1", place(2), true);
    expect(askDraft("r1")).toMatchObject({ to: "author", text: "Why?", place: place(2) });
    moveAskDraft("r1", null, true);
    expect(askDraft("r1")).toMatchObject({ to: "author", text: "Why?", place: null });
  });

  it("keeps how serious the user says it is, to whomever and of whatever lines it is said", () => {
    const rated = (review: string) => askDraft(review)?.severity;
    moveAskDraft("r6", place(1), true);
    expect(rated("r6")).toBeUndefined();
    setAskDraft("r6", { ...askDraft("r6")!, severity: "high" });
    moveAskDraft("r6", place(2), true);
    expect(rated("r6")).toBe("high");
    type("r6", "Why?");
    closeAskDraft("r6");
    moveAskDraft("r6", place(1), true);
    expect(rated("r6")).toBeUndefined();
    moveAskDraft("r6", place(2), true);
    expect(rated("r6")).toBe("high");
  });

  it("has a comment closed unsaved again in the same place, and no question", () => {
    moveAskDraft("r2", place(1), true);
    type("r2", "Why?");
    expect(closeAskDraft("r2")).toBe(true);
    expect(askDraft("r2")).toBeNull();
    moveAskDraft("r2", place(2), true);
    expect(askDraft("r2")).toMatchObject({ to: "agent", text: "" });
    moveAskDraft("r2", place(1), true);
    expect(askDraft("r2")).toMatchObject({ to: "author", text: "Why?" });
    type("r2", "What is it?", "agent");
    expect(closeAskDraft("r2")).toBe(false);
    moveAskDraft("r2", place(1), true);
    expect(askDraft("r2")?.text).toBe("Why?");
  });

  it("forgets a comment that was saved, or emptied by the user", () => {
    const close = (review: string, before: () => void) => {
      moveAskDraft(review, place(1), true);
      type(review, "Why?");
      closeAskDraft(review);
      before();
      moveAskDraft(review, place(1), true);
      return askDraft(review)?.text;
    };
    expect(close("r3", () => forgetUnsaved("r3", place(1)))).toBe("");
    const empty = () => {
      moveAskDraft("r5", place(1), true);
      type("r5", "");
      closeAskDraft("r5");
    };
    expect(close("r5", empty)).toBe("");
  });

  it("stays as it is while what was typed is on its way", () => {
    moveAskDraft("r4", place(1), true);
    setAskDraft("r4", { ...askDraft("r4")!, to: "author", text: "Why?", sending: true });
    expect(closeAskDraft("r4")).toBe(false);
    moveAskDraft("r4", place(2), true);
    expect(askDraft("r4")).toMatchObject({ text: "Why?", place: place(1), sending: true });
  });
});
