// Starting qccd, and the app's own place among the system's processes.

import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, openSync, closeSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";

import { outerEnv } from "./env.cjs";

/** As `paths::default_data_dir` in qcc-protocol. */
export function defaultDataDir(env: NodeJS.ProcessEnv, home = homedir()): string {
  return env.QCC_DATA_DIR || (env.XDG_DATA_HOME ? join(env.XDG_DATA_HOME, "qcc") : join(home, ".local/share/qcc"));
}

/** As `paths::default_socket` in qcc-protocol. */
export function defaultSocket(env: NodeJS.ProcessEnv, home = homedir()): string {
  if (env.QCC_SOCKET) return env.QCC_SOCKET;
  if (env.XDG_RUNTIME_DIR) return join(env.XDG_RUNTIME_DIR, "qcc/qccd.sock");
  return join(defaultDataDir(env, home), "qccd.sock");
}

/** The daemon the app was installed with is next to its own program. */
export function daemonProgram(env: NodeJS.ProcessEnv, app = process.execPath): string {
  if (env.QCC_DAEMON_BIN) return env.QCC_DAEMON_BIN;
  const sibling = join(dirname(app), "qccd");
  return existsSync(sibling) ? sibling : "qccd";
}

/** Resolves once it runs, rejects when it cannot be started. It outlives the app. */
/**
 * The command that starts a program without the files Chromium keeps open, which it would
 * otherwise hold for as long as it runs; the daemon's binary does it
 * (crates/qcc-scope/src/stdio_only.rs).
 */
export function withStdioOnly(
  program: string,
  args: readonly string[],
  daemon = daemonProgram(process.env),
): [string, string[]] {
  return [daemon, ["--exec-stdio-only", program, ...args]];
}

export function launchDaemon(env: NodeJS.ProcessEnv = process.env): Promise<void> {
  return new Promise((resolve, reject) => {
    const data = defaultDataDir(env);
    mkdirSync(data, { recursive: true });
    const log = openSync(join(data, "qccd.log"), "a");
    try {
      const daemon = daemonProgram(env);
      const child = spawn(...withStdioOnly(daemon, [], daemon), {
        // A session of its own: a Ctrl-C aimed at the app does not reach it.
        detached: true,
        stdio: ["ignore", log, log],
        env: outerEnv(env),
      });
      child.once("spawn", resolve);
      child.once("error", reject);
      child.unref();
    } finally {
      closeSync(log);
    }
  });
}

/** This process and all it has started, itself first. */
function processTree(): number[] {
  const pids = [process.pid];
  for (const pid of pids) {
    try {
      const children = readFileSync(`/proc/${pid}/task/${pid}/children`, "utf8");
      pids.push(...children.split(" ").filter(Boolean).map(Number));
    } catch {
      // It ended meanwhile.
    }
  }
  return pids;
}

/**
 * Out of the cgroup of the terminal or the desktop session the app was started from, so that
 * memory running out there does not take the app along. Chromium moves its first process only.
 * What Chromium starts later is born in the new place, so this comes before the window. The
 * name is the one Chromium would give its own scope, which it then does without.
 */
export function leaveLaunchersCgroup(appId: string): void {
  if (process.platform !== "linux") return;
  const name = `app-${appId.replaceAll("-", "\\x2d")}`;
  const moved = spawnSync(daemonProgram(process.env), ["--isolate-app", name, ...processTree().map(String)], {
    encoding: "utf8",
    timeout: 5000,
    env: outerEnv(process.env),
  });
  if (moved.status !== 0) console.error("the app stays in its launcher's cgroup:", moved.error?.message ?? moved.stderr.trim());
}
