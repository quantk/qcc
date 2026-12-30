// Whether a command ran tests, and how they ended. A wrong "passed" is worse than saying
// nothing, so every doubt comes out as "unknown".

import type { ItemStatus } from "../api/protocol.gen";
import { type Step, programName, shellSteps } from "./shell";

export type TestOutcome = "passed" | "failed" | "unknown";

export type CommandRun = {
  command: string;
  status: ItemStatus;
  output?: string | null;
  exit_code?: number | null;
};

const PACKAGE_MANAGERS = new Set(["npm", "pnpm", "yarn", "bun"]);
/** Their options that take a value, which is not the script's name. */
const PACKAGE_VALUES = new Set(["-C", "--dir", "--prefix", "--filter", "-F", "-w", "--workspace", "--cwd"]);
const CARGO_VALUES = new Set(["-C", "--manifest-path", "--config", "--color", "-Z"]);
/** Options with which a runner only lists, builds or describes its tests. */
const NOT_A_RUN = new Set([
  "--help", "-h", "-help", "--version", "-V", "--no-run", "--list", "--collect-only", "--co", "--listTests",
  "--fixtures", "--dry-run",
]);

/** The first argument that is neither an option nor an option's value. */
function subcommand(args: readonly string[], values: ReadonlySet<string>): { name: string; rest: readonly string[] } | null {
  for (let at = 0; at < args.length; at++) {
    const arg = args[at]!;
    if (values.has(arg)) at++;
    else if (!arg.startsWith("-") && !arg.startsWith("+")) return { name: arg, rest: args.slice(at + 1) };
  }
  return null;
}

function isRunner(words: readonly string[]): boolean {
  const [first, ...args] = words;
  if (first === undefined) return false;
  const name = programName(first);
  if (name === "pytest" || name === "py.test" || name === "jest" || name === "phpunit" || name === "rspec" || name === "ctest") {
    return true;
  }
  if (name === "vitest") return args[0] !== "list" && args[0] !== "bench" && args[0] !== "init";
  if (/^python[\d.]*$/.test(name)) return args[0] === "-m" && (args[1] === "pytest" || args[1] === "unittest");
  if (name === "uv" || name === "poetry") return args[0] === "run" && isRunner(args.slice(1));
  if (name === "npx" || name === "bunx") return isRunner(args.filter((arg) => arg !== "-y" && arg !== "--yes"));
  if (name === "cargo") {
    const found = subcommand(args, CARGO_VALUES);
    return found?.name === "test" || (found?.name === "nextest" && found.rest[0] === "run");
  }
  if (name === "go" || name === "dotnet" || name === "deno" || name === "swift" || name === "mix") {
    return args[0] === "test";
  }
  if (PACKAGE_MANAGERS.has(name)) {
    const found = subcommand(args, PACKAGE_VALUES);
    if (!found) return false;
    const script = found.name === "run" ? found.rest[0] : found.name;
    if (script !== undefined && (script === "t" || script === "test" || script.startsWith("test:"))) return true;
    if (found.name === "exec" || found.name === "dlx") return isRunner(found.rest.filter((arg) => arg !== "--"));
    return found.name === "vitest" || found.name === "jest" ? isRunner([found.name, ...found.rest]) : false;
  }
  if (name === "gradle" || name === "gradlew") {
    return args.some((arg, at) => /^(?:.*:)?(?:test|\w+Test)$/.test(arg) && args[at - 1] !== "-x" && !arg.startsWith("-")) && !args.includes("-m");
  }
  if (name === "mvn" || name === "mvnw") return args.includes("test") || args.includes("verify");
  if (name === "make" || name === "just") return args.includes("test");
  return false;
}

export function isTestStep(words: readonly string[]): boolean {
  return isRunner(words) && !words.some((word) => NOT_A_RUN.has(word));
}

/** For lines that cannot be taken apart: they may still have run tests. */
const MENTION =
  /\b(?:cargo\s+(?:test|nextest\s+run)|pytest|go\s+test|vitest|jest|(?:npm|pnpm|yarn|bun)\s+(?:run\s+)?test|gradlew?\s[^\n;|&]*\btest)\b/;

const FAILURE = [
  /^test result: FAILED/m,
  /^error: test failed/m,
  /^\s*Summary \[.*\b[1-9]\d* failed/m,
  /^=+ .*\b[1-9]\d* (?:failed|errors?)\b.*=+\s*$/m,
  /^[1-9]\d* failed\b.* in [\d.]+s/m,
  /^\s*(?:Test Files|Test Suites:|Tests:?)\s+.*\b[1-9]\d* failed/m,
  /^--- FAIL:/m,
  /^FAIL(?:\s|$)/m,
  /^FAILED(?:\s|$)/m,
  /^BUILD FAIL(?:ED|URE)/m,
  /^# fail [1-9]/m,
];

const SUCCESS = [
  /^test result: ok\./m,
  /^\s*Summary \[.*\btests? run: \d+ passed/m,
  /^=+ .*\b[1-9]\d* passed\b.*=+\s*$/m,
  /^[1-9]\d* passed\b.* in [\d.]+s/m,
  /^\s*(?:Tests:?)\s+[1-9]\d* passed/m,
  /^ok\s+\S+\s+(?:[\d.]+s|\(cached\))/m,
  /^BUILD SUCCESS(?:FUL)?\b/m,
  /^OK(?: \(.*\))?\s*$/m,
];

/** The lines of an output its outcome is read off. */
export const VERDICT_LINES: readonly RegExp[] = [...FAILURE, ...SUCCESS];

/** Exit codes that say the run was cut short or never began. */
const NO_VERDICT = new Set([124, 126, 127, 130, 137, 143]);
/** Commands whose failure would be unusual, so a failure of the line is the tests'. */
const SETUP = new Set(["cd", "export", "set", "source", "."]);

const ANSI = /\x1b\[[0-9;?]*[A-Za-z]/g;

function exitCode(run: CommandRun, output: string): number | undefined {
  if (run.exit_code != null) return run.exit_code;
  // Some agents only write it at the top of a failed command's output.
  const written = run.status === "failed" ? /^Exit code (\d+)\b/.exec(output) : null;
  return written ? Number(written[1]) : undefined;
}

function onlyTestsCanFail(steps: readonly Step[]): boolean {
  return (
    steps.length > 0 &&
    isTestStep(steps.at(-1)!.words) &&
    steps.every((step) => isTestStep(step.words) || SETUP.has(step.words[0] ?? ""))
  );
}

/** Null when the command ran no tests. */
export function testOutcome(run: CommandRun): TestOutcome | null {
  // The user refused it: it never ran.
  if (run.status === "declined") return null;
  const { steps, opaque } = shellSteps(run.command);
  const tests = steps.filter((step) => isTestStep(step.words));
  if (tests.length === 0) return opaque && MENTION.test(run.command) ? "unknown" : null;
  if (run.status === "pending" || run.status === "interrupted") return "unknown";

  const output = (run.output ?? "").replace(ANSI, "").replace(/\r\n?/g, "\n");
  const code = exitCode(run, output);
  const failures = FAILURE.some((pattern) => pattern.test(output));
  const proven = tests.every((step) => step.provenBySuccess);
  const succeeded = run.status === "completed" && (code === undefined || code === 0);
  if (succeeded) {
    if (failures) return proven ? "unknown" : "failed";
    if (!proven) return "unknown";
    // Without an exit code a command sent to the background looks just like a finished one.
    return code === 0 || SUCCESS.some((pattern) => pattern.test(output)) ? "passed" : "unknown";
  }
  if (failures) return "failed";
  if (code === undefined || code === 0 || NO_VERDICT.has(code) || opaque) return "unknown";
  if (tests.some((step) => step.words.some((word) => programName(word) === "pytest")) && (code === 4 || code === 5)) {
    return "unknown";
  }
  const piped = steps.length > 1 && !proven;
  return !piped && onlyTestsCanFail(steps) ? "failed" : "unknown";
}
