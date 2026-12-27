import { expect, it } from "vitest";

import type { Item } from "../api/protocol.gen";
import { blockText } from "./blockText";
import type { Entry, ItemEntry } from "./timeline";
import { groupSteps } from "./traceGroups";

const item = (shape: Record<string, unknown>, key = "1"): ItemEntry => ({
  kind: "item",
  key,
  ts: 0,
  item: { id: key, status: "completed", ...shape } as Item,
});

it("copies what was written as it came", () => {
  expect(blockText({ kind: "user", key: "1", ts: 0, text: "Fix **it**", notes: ["x"], attachments: [], steered: false, queued: false })).toBe("Fix **it**");
  expect(blockText(item({ type: "agentMessage", text: "# Done\n\n- a" }))).toBe("# Done\n\n- a");
});

it("copies a step with what it said, without empty parts", () => {
  expect(blockText(item({ type: "command", command: "ls", output: "a\nb" }))).toBe("ls\na\nb");
  expect(blockText(item({ type: "command", command: "true", output: "" }))).toBe("true");
  expect(blockText(item({ type: "tool", name: "grep", input: { q: 1 } }))).toBe('grep\n{\n  "q": 1\n}');
  expect(blockText(item({ type: "todos", todos: [{ text: "a", status: "completed" }, { text: "b", status: "pending" }] }))).toBe("- [x] a\n- [ ] b");
});

it("copies a group as a list of what was done", () => {
  const steps = [
    item({ type: "command", command: "ls", output: "a lot" }, "1"),
    item({ type: "fileRead", path: "a.rs" }, "2"),
    item({ type: "search", query: "todo" }, "3"),
  ];
  expect(blockText(groupSteps(steps, { live: false })[0]!)).toBe("ls\na.rs\ntodo");
});

it("leaves the rest to what is drawn", () => {
  expect(blockText({ kind: "conversation", key: "1", ts: 0 } as Entry)).toBeNull();
  expect(blockText(item({ type: "extension", kind: "echo/canvas" }))).toBeNull();
});
