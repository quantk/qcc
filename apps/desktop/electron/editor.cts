// An app started from a desktop menu lacks the PATH of the user's shell, so editors are looked
// up in the login shell's and the usual places too, and get all of them in their PATH, since
// editors' launchers are often scripts.

import { execFile, spawn } from "node:child_process";
import { accessSync, constants, statSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import { basename, delimiter, dirname, isAbsolute, join } from "node:path";

import { outerEnv } from "./env.cjs";
import { withStdioOnly } from "./launch.cjs";

/** Terminal editors are left out: without a terminal they would have nowhere to show. */
const CANDIDATES = [
  "code",
  "cursor",
  "zed",
  // Zed's program on NixOS and some other distributions.
  "zeditor",
  "windsurf",
  "codium",
  "subl",
  "idea",
  "idea-ultimate",
  "idea-community",
];
const PLACEHOLDER = "{path}";
/** A login shell may wait for input forever. */
const SHELL_TIMEOUT_MS = 3000;
/** An editor that fails at once does it within this; one still running then has started. */
const EARLY_EXIT_MS = 1500;
const STDERR_TAIL = 600;
const MARK = "__qcc_path__";

/** Shell-like splitting: quotes keep words together, a backslash outside single quotes takes the next character. */
export function splitCommand(command: string): string[] {
  const words: string[] = [];
  let word: string | null = null;
  let quote = "";
  for (let i = 0; i < command.length; i++) {
    const c = command[i]!;
    if (c === quote) quote = "";
    else if (c === "\\" && quote !== "'") {
      const next = command[++i];
      if (next === undefined) throw new Error("the editor command ends with a backslash");
      word = (word ?? "") + next;
    } else if (quote) word = (word ?? "") + c;
    else if (c === '"' || c === "'") {
      quote = c;
      word ??= "";
    } else if (/\s/.test(c)) {
      if (word !== null) words.push(word);
      word = null;
    } else word = (word ?? "") + c;
  }
  if (quote) throw new Error("the editor command has an unclosed quote");
  if (word !== null) words.push(word);
  return words;
}

/** `{path}` in a word stands for what is opened; a command without it gets the path last. */
export function editorArguments(words: readonly string[], path: string): string[] {
  if (!words.some((word) => word.includes(PLACEHOLDER))) return [...words, path];
  return words.map((word) => word.split(PLACEHOLDER).join(path));
}

let searched: Promise<string[]> | null = null;

function loginShellPath(): Promise<string[]> {
  return new Promise((resolve) => {
    const shell = process.env.SHELL || "/bin/sh";
    const child = execFile(shell, ["-l", "-c", `printf '${MARK}%s${MARK}' "$PATH"`], { timeout: SHELL_TIMEOUT_MS, env: outerEnv(process.env) }, (_, stdout) => {
      resolve(stdout.split(MARK)[1]?.split(delimiter) ?? []);
    });
    child.stdin?.end();
  });
}

function searchPath(): Promise<string[]> {
  searched ??= loginShellPath().then((login) => {
    const home = homedir();
    const usual = [
      join(home, ".local/bin"),
      join(home, ".nix-profile/bin"),
      join(home, "bin"),
      join("/etc/profiles/per-user", userInfo().username, "bin"),
      "/run/current-system/sw/bin",
      "/nix/var/nix/profiles/default/bin",
      "/opt/homebrew/bin",
      "/usr/local/bin",
      "/usr/bin",
      "/snap/bin",
      "/var/lib/flatpak/exports/bin",
      join(home, ".local/share/flatpak/exports/bin"),
    ];
    return [...new Set([...(process.env.PATH?.split(delimiter) ?? []), ...login, ...usual])].filter(Boolean);
  });
  return searched;
}

function isExecutable(path: string): boolean {
  try {
    accessSync(path, constants.X_OK);
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

export function findProgram(name: string, dirs: readonly string[]): string | null {
  if (isAbsolute(name) || name.includes("/")) return isExecutable(name) ? name : null;
  return dirs.map((dir) => join(dir, name)).find(isExecutable) ?? null;
}

function detectIn(dirs: readonly string[]): string | null {
  for (const name of CANDIDATES) {
    const found = findProgram(name, dirs);
    if (found) return found;
  }
  return null;
}

export async function detectEditor(): Promise<string | null> {
  return detectIn(await searchPath());
}

/** Rejects for an editor that fails at once; one still running after a moment has started. */
function start(program: string, args: readonly string[], cwd: string, dirs: readonly string[]): Promise<void> {
  return new Promise((resolve, reject) => {
    // Detached: its own process group, so the editor outlives the window and its signals.
    const child = spawn(...withStdioOnly(program, args), {
      cwd,
      detached: true,
      stdio: ["ignore", "ignore", "pipe"],
      env: { ...outerEnv(process.env), PATH: dirs.join(delimiter) },
    });
    let tail = "";
    child.stderr.on("data", (chunk) => {
      tail = (tail + String(chunk)).slice(-STDERR_TAIL);
    });
    const running = setTimeout(resolve, EARLY_EXIT_MS);
    child.on("error", (error) => {
      clearTimeout(running);
      reject(`cannot start ${program}: ${error.message}`);
    });
    child.on("exit", (code) => {
      clearTimeout(running);
      if (code === 0 || code === null) resolve();
      else reject(`${program} exited with status ${code}${tail.trim() ? `: ${tail.trim()}` : ""}`);
    });
  });
}

/**
 * Opens a file, a directory or an address with what the desktop has for it. Not through
 * Electron's `shell`: its `openPath` never settles on Linux, and what it starts inherits the
 * environment of this app.
 */
export async function openWithDefaultApp(target: string): Promise<void> {
  const opener = process.platform === "darwin" ? "open" : "xdg-open";
  const dirs = await searchPath();
  const found = findProgram(opener, dirs);
  if (!found) throw `cannot find \`${opener}\`, which opens files and links`;
  await start(found, [target], homedir(), dirs);
}

/** Resolves to what opened it; an empty `command` uses a found editor. */
export async function openInEditor(path: string, command: string | null): Promise<string> {
  let directory: boolean;
  try {
    directory = statSync(path).isDirectory();
  } catch {
    throw `${path} does not exist`;
  }
  const dirs = await searchPath();
  let program: string;
  let words: string[] = [];
  if (command?.trim()) {
    const [name, ...rest] = splitCommand(command);
    if (name === undefined) throw "the editor command is empty";
    const found = findProgram(name, dirs);
    if (!found) throw `cannot find \`${name}\`: it is not in PATH nor in the usual places`;
    program = found;
    words = rest;
  } else {
    const found = detectIn(dirs);
    if (!found) {
      await openWithDefaultApp(path);
      return "the system's default app";
    }
    program = found;
  }
  await start(program, editorArguments(words, path), directory ? path : dirname(path), dirs);
  return basename(program);
}
