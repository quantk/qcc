import { describe, expect, it } from "vitest";

import { commandLabel, parseShell, shellSteps, startedPrograms, unwrap } from "./shell";

const commands = (text: string) => parseShell(text).commands.map((command) => [command.words, command.next]);

describe("parseShell", () => {
  it("splits on operators and keeps quoted ones in their words", () => {
    expect(commands(`cd "a b" && echo 'x | y; z' || true; ls | wc -l`)).toEqual([
      [["cd", "a b"], "&&"],
      [["echo", "x | y; z"], "||"],
      [["true"], ";"],
      [["ls"], "|"],
      [["wc", "-l"], ""],
    ]);
  });

  it("drops redirections and comments", () => {
    expect(commands("cargo test > out.log 2>&1 # run | all\n")).toEqual([[["cargo", "test"], ""]]);
    expect(commands("make &> log")).toEqual([[["make"], ""]]);
  });

  it("reads a heredoc inside a substitution as one word, whatever it holds", () => {
    const message = `git commit -m "$(cat <<'EOF'\nIt's done) | fully; && "quoted\nEOF\n)" && git log`;
    const found = commands(message);
    expect(found.map(([words]) => (words as string[]).slice(0, 3))).toEqual([
      ["git", "commit", "-m"],
      ["git", "log"],
    ]);
  });

  it("skips the body of a heredoc", () => {
    expect(commands("cat > f <<EOF\ncargo test\nEOF\nls")).toEqual([
      [["cat"], ";"],
      [["ls"], ""],
    ]);
  });

  it("marks what it cannot follow", () => {
    for (const text of ["for x in a b; do cargo test; done", "(cd a && ls)", "set +e; ls", "! ls", "ls; exit 0"]) {
      expect(parseShell(text).opaque, text).toBe(true);
    }
    expect(parseShell("set -e; ls").opaque).toBe(false);
  });
});

describe("a command's label", () => {
  it("is what an agent's own shell was given, on one line", () => {
    expect(commandLabel("/run/current-system/sw/bin/zsh -lc 'npm run dev'")).toBe("npm run dev");
    expect(commandLabel(`bash -lc "for i in 1 2; do echo $i; done"`)).toBe("for i in 1 2; do echo $i; done");
    expect(commandLabel("cd web && npm run dev\n# more")).toBe("cd web && npm run dev");
    expect(commandLabel("bash ./check.sh")).toBe("bash ./check.sh");
    expect(commandLabel("")).toBe("");
  });
});

describe("unwrap", () => {
  it("gets past wrappers to the program", () => {
    for (const words of [
      ["FOO=1", "cargo", "test"],
      ["timeout", "-k", "5", "600", "cargo", "test"],
      ["env", "-i", "A=b", "cargo", "test"],
      ["nix", "develop", ".#desktop", "-c", "cargo", "test"],
      ["nix", "develop", "--command", "time", "cargo", "test"],
      ["direnv", "exec", ".", "cargo", "test"],
    ]) {
      expect(unwrap(words), words.join(" ")).toEqual({ words: ["cargo", "test"] });
    }
    expect(unwrap(["/usr/bin/zsh", "-lc", "cargo test"])).toEqual({ script: "cargo test" });
    expect(unwrap(["bash", "./check.sh"])).toEqual({ words: ["bash", "./check.sh"] });
  });
});

describe("shellSteps", () => {
  const proven = (text: string) => shellSteps(text).steps.map((step) => step.provenBySuccess);

  it("trusts success only along a chain of &&", () => {
    expect(proven("cd a && x && y")).toEqual([true, true, true]);
    expect(proven("x; y")).toEqual([false, true]);
    expect(proven("x | y")).toEqual([false, true]);
    expect(proven("x && y || z")).toEqual([false, false, false]);
    expect(proven("x || y && z")).toEqual([false, false, false]);
    expect(proven("x & y")).toEqual([false, true]);
    expect(proven("x;\n")).toEqual([true]);
  });

  it("carries the doubt into and out of nested shells", () => {
    expect(proven(`bash -c 'x && y' | tail`)).toEqual([false, false, true]);
    expect(proven(`bash -c 'x | y' && z`)).toEqual([false, true, true]);
    expect(shellSteps(`bash -c 'for a in b; do x; done'`).opaque).toBe(true);
  });
});

describe("startedPrograms", () => {
  const started = (text: string) => startedPrograms(text).map((words) => words.join(" "));

  it("looks into loops, functions, substitutions and nested shells", () => {
    expect(started("for x in a; do make $x; done")).toContain("make $x");
    expect(started("if ! make; then ls; fi")).toEqual(["make", "ls"]);
    expect(started("build() { make; }; build")).toEqual(["make", "build"]);
    expect(started("(cd a && make)")).toEqual(["cd a", "make"]);
    expect(started('at=$(date) && echo "on `hostname`"')).toEqual(["date", "hostname", "echo on `hostname`"]);
    expect(started("sh -c 'x=$(ls) make'")).toEqual(["ls", "make"]);
  });

  it("leaves out what is only text", () => {
    expect(started("echo 'a $(b)' \"\\$(c)\" # d")).toEqual(["echo a $(b) $(c)"]);
    expect(started("cat <<EOF\nmake\nEOF")).toEqual(["cat"]);
  });
});
