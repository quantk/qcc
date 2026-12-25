import { describe, expect, it } from "vitest";

import { editorArguments, findProgram, splitCommand } from "./editor.cjs";

describe("starting an editor", () => {
  it("splits a command as a shell does", () => {
    expect(splitCommand("  idea  --new-window ")).toEqual(["idea", "--new-window"]);
    expect(splitCommand('"/opt/My Editor/bin/ed" -n')).toEqual(["/opt/My Editor/bin/ed", "-n"]);
    expect(splitCommand(String.raw`my\ editor 'a\b' ""`)).toEqual(["my editor", String.raw`a\b`, ""]);
    expect(() => splitCommand("code 'open")).toThrow("unclosed");
    expect(() => splitCommand("code \\")).toThrow("backslash");
  });

  it("passes the path last or in place of the placeholder", () => {
    expect(editorArguments(["-n"], "/w")).toEqual(["-n", "/w"]);
    expect(editorArguments(["--folder={path}", "-n"], "/w")).toEqual(["--folder=/w", "-n"]);
  });

  it("finds only programs that can run", () => {
    expect(findProgram("sh", ["/nonexistent", "/bin"])).toBe("/bin/sh");
    expect(findProgram("passwd", ["/etc"])).toBeNull();
  });
});
