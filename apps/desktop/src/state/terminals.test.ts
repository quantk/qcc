import { describe, expect, test } from "vitest";

import type { Terminal } from "../api/protocol.gen";
import { exitText, quotedOutput, runningIn, terminalTitle, terminalsOf, wishText } from "./terminals";

const terminal = (id: string, over: Partial<Terminal> = {}): Terminal => ({
  id,
  thread_id: "a",
  number: 1,
  opened_by: "user",
  shell: "bash",
  cwd: "/w",
  title: "",
  agent_active: false,
  shared: false,
  ...over,
});

const all = {
  two: terminal("two", { number: 2, running: "npm" }),
  one: terminal("one", { name: "dev", running: "vite" }),
  idle: terminal("idle", { number: 3 }),
  other: terminal("other", { thread_id: "b" }),
};

test("terminals of a thread are in the order of their numbers, with what runs in them", () => {
  expect(terminalsOf(all, "a").map(terminalTitle)).toEqual(["dev: vite", "Terminal 2: npm", "Terminal 3"]);
  expect(runningIn(all, ["a", "b", "c"])).toEqual([{ thread: "a", programs: ["vite", "npm"] }]);
});

test("how a shell ended is told", () => {
  expect(exitText({ code: 0 })).toBe("The shell has ended");
  expect(exitText({ code: 3 })).toBe("The shell ended with code 3");
  expect(exitText({ signal: 9 })).toBe("The shell was ended by signal 9");
});

test("a question shows exactly what would be typed", () => {
  expect(wishText({ to: "run", command: "sudo ls" })).toEqual({ asks: "wants to run a command in", types: "sudo ls" });
  expect(wishText({ to: "send", input: [{ text: "y" }, { key: "Enter" }] }).types).toBe("y⟨Enter⟩");
  expect(wishText({ to: "close" }).types).toBeNull();
});

describe("a selection in a message", () => {
  test("is fenced, without the blank lines around it", () => {
    expect(quotedOutput("Terminal 2", "\r\n$ ls  \r\na\n\n")).toBe("Terminal 2:\n```\n$ ls\na\n```\n");
    expect(quotedOutput("Terminal 2", " \n")).toBe("");
  });
  test("cannot leave its fence", () => {
    expect(quotedOutput("t", "```\nnot code")).toBe("t:\n````\n```\nnot code\n````\n");
  });
});
