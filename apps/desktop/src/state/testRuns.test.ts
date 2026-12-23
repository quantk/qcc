import { describe, expect, it } from "vitest";

import type { ItemStatus } from "../api/protocol.gen";
import { testOutcome } from "./testRuns";

const run = (command: string, extra: { status?: ItemStatus; output?: string; exit_code?: number } = {}) =>
  testOutcome({ command, status: "completed", ...extra });

const CARGO_OK = "running 2 tests\ntest result: ok. 2 passed; 0 failed; 0 ignored\n";
const CARGO_BAD = "test result: FAILED. 1 passed; 1 failed;\nerror: test failed, to rerun pass `--lib`\n";

describe("testOutcome", () => {
  it("knows the runners and their wrappers", () => {
    for (const command of [
      "cargo test",
      "cargo +nightly test -p qcc-cli -- --nocapture",
      "cargo nextest run",
      "pytest -q tests",
      "python3 -m pytest",
      "uv run pytest",
      "go test ./...",
      "npm test",
      "npm run test:unit",
      "pnpm -C apps/desktop test",
      "pnpm --filter web run test",
      "pnpm vitest run",
      "pnpm exec vitest run",
      "npx -y jest",
      "vitest run src/state",
      "./gradlew :app:test",
      "gradle clean test",
      "mvn -q test",
      "make test",
      "cd a && nix develop .#desktop -c pnpm test",
      "nix develop -c bash -c 'cargo fmt && cargo test'",
      "/bin/zsh -lc 'cargo test'",
      "RUST_LOG=debug timeout 600 cargo test 2>&1",
    ]) {
      expect(run(command, { exit_code: 0 }), command).toBe("passed");
    }
  });

  it("ignores what only mentions or builds tests", () => {
    for (const command of [
      "grep -rn 'cargo test' .",
      "echo cargo test",
      "cargo build",
      "cargo test --no-run",
      "cargo test -- --list",
      "pytest --collect-only",
      "pytest --version",
      "gradle build -x test",
      "vitest list",
      "git commit -m 'make cargo test pass'",
      "git commit -m \"$(cat <<'EOF'\nRun cargo test (all)\nEOF\n)\"",
      "cat > run.sh <<EOF\ncargo test\nEOF",
      "npm install jest",
    ]) {
      expect(run(command, { exit_code: 0 }), command).toBeNull();
    }
  });

  it("never claims a pass through a pipe or a following command", () => {
    for (const command of [
      "cargo test | tail -5",
      "cargo test 2>&1 | grep result",
      "cargo test; echo done",
      "cargo test\necho $?",
      "cargo test || true",
      "true || cargo test",
      "cargo test &",
      "cargo test && ls | wc",
      "bash -c 'cargo test' | tail",
      "bash -c 'cargo test; true'",
      "for p in a b; do cargo test -p $p; done",
      "(cargo test) && ls",
    ]) {
      expect(run(command, { exit_code: 0, output: CARGO_OK }), command).toBe("unknown");
    }
  });

  it("reads a failure the output shows even when the exit code is hidden", () => {
    expect(run("cargo test | tail -5", { exit_code: 0, output: CARGO_BAD })).toBe("failed");
    expect(run("pytest; echo", { output: "=== 1 failed, 3 passed in 0.2s ===" })).toBe("failed");
    expect(run("pnpm test | tail", { output: " Test Files  1 failed | 3 passed (4)\n" })).toBe("failed");
  });

  it("needs the output to show success when there is no exit code", () => {
    expect(run("cargo test", { output: CARGO_OK })).toBe("passed");
    expect(run("pnpm test", { output: "\u001b[32m      Tests  \u001b[1m12 passed\u001b[0m (12)\n" })).toBe("passed");
    expect(run("go test ./...", { output: "ok  \texample.com/a\t0.3s\n" })).toBe("passed");
    expect(run("./gradlew test", { output: "BUILD SUCCESSFUL in 4s\n" })).toBe("passed");
    expect(run("python -m pytest -q", { output: "5 passed in 0.10s\n" })).toBe("passed");
    expect(run("cargo test", { output: "Command running in background with ID: b1." })).toBe("unknown");
    expect(run("cargo test")).toBe("unknown");
  });

  it("does not trust a zero exit code over a printed failure", () => {
    expect(run("cargo test", { exit_code: 0, output: CARGO_BAD })).toBe("unknown");
  });

  it("claims a failure only when it is the tests'", () => {
    const failed = { status: "failed" as const };
    expect(run("cargo test", { ...failed, exit_code: 101 })).toBe("failed");
    expect(run("cd a && cargo test", { exit_code: 101 })).toBe("failed");
    expect(run("cargo test", { ...failed, output: "Exit code 101\n" })).toBe("failed");
    expect(run("cargo build && cargo test", { ...failed, exit_code: 101 })).toBe("unknown");
    expect(run("cargo build && cargo test", { ...failed, output: CARGO_BAD })).toBe("failed");
    expect(run("cargo test | tail", { ...failed, exit_code: 1 })).toBe("unknown");
    expect(run("cargo test && git push", { ...failed, exit_code: 1 })).toBe("unknown");
    // Timed out, not found, nothing collected, or no code at all.
    for (const exit_code of [124, 127, 137]) expect(run("cargo test", { ...failed, exit_code })).toBe("unknown");
    expect(run("pytest", { ...failed, exit_code: 5 })).toBe("unknown");
    expect(run("cargo test", { ...failed, output: "Command timed out after 2m" })).toBe("unknown");
  });

  it("knows nothing of a run that did not finish, and skips a refused one", () => {
    expect(run("cargo test", { status: "interrupted" })).toBe("unknown");
    expect(run("cargo test", { status: "pending" })).toBe("unknown");
    expect(run("cargo test", { status: "declined" })).toBeNull();
  });
});
