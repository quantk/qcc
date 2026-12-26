// Starts a built app as a user would and checks that it works: the window opens, the page is
// drawn, the app starts the qccd it carries and talks to it, and that daemon outlives the window.
//
//   node electron/build/smoke.mjs PROGRAM [--daemon PATH] [--shot FILE.png]
//
// PROGRAM is the app's own executable or a script that ends in it. PATH is where the daemon is
// expected to run from. Everything the app keeps goes to a temporary directory.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

/** Long, for a busy CI runner; an app that ended is not waited for. */
const TIMEOUT_MS = 90_000;
/**
 * What the app itself must not hand on: `OWN` of electron/env.cts, repeated here because this
 * script runs on a bare Node, without the app's build.
 */
const APP_OWN = [
  "CHROME_DESKTOP",
  "CHROME_DEVEL_SANDBOX",
  "CHROME_WRAPPER",
  "ELECTRON_RUN_AS_NODE",
  "ELECTRON_NO_ATTACH_CONSOLE",
  "ORIGINAL_XDG_CURRENT_DESKTOP",
  "MallocNanoZone",
  "APPDIR",
  "APPIMAGE",
  "ARGV0",
  "OWD",
  "QCC_DAEMON_BIN",
  "QCC_DEV_URL",
  "QCC_PROFILE_DIR",
  "QCC_LAUNCHER_SET",
];
const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { daemon: { type: "string" }, shot: { type: "string" } },
});
if (!positionals[0]) throw new Error("usage: smoke.mjs PROGRAM [--daemon PATH] [--shot FILE.png]");
const program = resolve(positionals[0]);

// Short: the path of a unix socket has a limit.
const work = mkdtempSync("/tmp/qcc-smoke-");
const env = { ...process.env, QCC_DATA_DIR: join(work, "data"), QCC_SOCKET: join(work, "s"), QCC_PROFILE_DIR: join(work, "profile") };
for (const name of ["QCC_THREAD_ID", "QCC_DAEMON_BIN", "QCC_BIN"]) delete env[name];
// What an app started from a terminal of an Electron editor gets; none of it may reach the daemon.
Object.assign(env, { ELECTRON_RUN_AS_NODE: "1", CHROME_DESKTOP: "other.desktop" });
mkdirSync(env.QCC_DATA_DIR);

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
async function until(what, test, ms = TIMEOUT_MS) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    if (app.exitCode !== null || app.signalCode !== null) throw new Error(`the app ended with ${app.exitCode ?? app.signalCode}`);
    try {
      const found = await test();
      if (found) return found;
    } catch (error) {
      last = error;
    }
    await sleep(200);
  }
  throw new Error(`waited too long for ${what}${last ? `: ${last.message}` : ""}`);
}

function alive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

function programOf(pid) {
  if (process.platform === "linux") return readlinkSync(`/proc/${pid}/exe`);
  return execFileSync("ps", ["-o", "comm=", "-p", String(pid)], { encoding: "utf8" }).trim();
}

async function connectTo(port) {
  const target = await until("the window", async () => {
    const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
    return targets.find(({ type, url }) => type === "page" && url.startsWith("qcc-app:"));
  });
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((done, fail) => {
    socket.addEventListener("open", done);
    socket.addEventListener("error", () => fail(new Error("the window's debugger refused")));
  });
  const pending = new Map();
  let next = 0;
  socket.addEventListener("message", ({ data }) => {
    const message = JSON.parse(data);
    if (message.id) {
      pending.get(message.id)?.(message);
      pending.delete(message.id);
    }
  });
  const send = (method, params = {}) =>
    new Promise((done, fail) => {
      pending.set(++next, ({ result, error }) => (error ? fail(new Error(error.message)) : done(result)));
      socket.send(JSON.stringify({ id: next, method, params }));
    });
  const evaluate = async (expression) => {
    const { result, exceptionDetails } = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  };
  return { send, evaluate, close: () => socket.close() };
}

let said = "";
let daemonPid = null;
const app = spawn(program, ["--remote-debugging-port=0"], { env, stdio: ["ignore", "pipe", "pipe"] });
for (const stream of [app.stdout, app.stderr]) stream.on("data", (text) => (said += text));
const ended = new Promise((done) => app.on("exit", (code, signal) => done(code ?? signal)));

try {
  const port = await until("the app to start", () => {
    return /DevTools listening on ws:\/\/[^:]+:(\d+)/.exec(said)?.[1];
  });
  const page = await connectTo(port);
  await until("the page to be drawn", () => page.evaluate("document.querySelector('#root button') !== null"));
  const state = await until("the daemon", async () => {
    const { value } = await page.evaluate("window.qccDesktop.invoke('daemon_state', {})");
    if (value.status !== "connected") throw new Error(JSON.stringify(value));
    return value;
  });
  const status = await page.evaluate("window.qccDesktop.invoke('rpc', { method: 'daemon.status', params: {} })");
  if (!status.ok) throw new Error(`daemon.status failed: ${JSON.stringify(status.error)}`);
  daemonPid = status.value.pid;
  // Without Chromium's resources the page still runs, but unstyled: its <head> shows as text and
  // pushes the app down.
  const layout = await page.evaluate(`(() => {
    const { top, height } = document.querySelector("#root").getBoundingClientRect();
    return { head: getComputedStyle(document.head).display, top, height, window: innerHeight };
  })()`);
  // innerHeight is rounded, which shows on a scaled screen.
  if (layout.head !== "none" || layout.top !== 0 || Math.abs(layout.height - layout.window) >= 1) {
    throw new Error(`the page is not laid out as it should be: ${JSON.stringify(layout)}`);
  }
  const { value: version } = await page.evaluate("window.qccDesktop.invoke('version', {})");
  if (version !== status.value.version) throw new Error(`the app is ${version}, its daemon ${status.value.version}`);
  const expected = values.daemon ? realpathSync(values.daemon) : null;
  const running = programOf(daemonPid);
  if (expected && realpathSync(running) !== expected) throw new Error(`the daemon runs from ${running}, not ${expected}`);
  if (process.platform === "linux") {
    const names = readFileSync(`/proc/${daemonPid}/environ`, "utf8").split("\0").map((pair) => pair.split("=")[0]);
    // Other variables of these families may be the machine's own, as CHROME_BIN on GitHub's
    // runners, and the app keeps those: only ones that appeared with the app count.
    const leaked = names.filter(
      (name) => APP_OWN.includes(name) || (/^(ELECTRON_|CHROME_|QCC_LAUNCHER)/.test(name) && !(name in process.env)),
    );
    if (leaked.length > 0) throw new Error(`the daemon was given ${leaked.join(", ")}`);
    const files = readdirSync(`/proc/${daemonPid}/fd`).flatMap((fd) => {
      try {
        return readlinkSync(`/proc/${daemonPid}/fd/${fd}`);
      } catch {
        return []; // Closed meanwhile.
      }
    });
    const held = files.filter((file) => /\.pak$|\.asar$|org\.chromium/.test(file));
    if (held.length > 0) throw new Error(`the daemon holds the window's files: ${held.join(", ")}`);
  }
  if (values.shot) {
    await sleep(1000);
    const { data } = await page.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(values.shot, Buffer.from(data, "base64"));
  }
  console.log(`qcc ${version}: the window is open and connected to ${state.socket}, qccd (pid ${daemonPid}) runs from ${running}`);

  page.close();
  app.kill("SIGTERM");
  const left = await Promise.race([ended, sleep(15_000).then(() => "nothing")]);
  if (left === "nothing") throw new Error("the app does not end");
  await sleep(2000);
  if (!alive(daemonPid)) throw new Error("the daemon ended with the app");
  // It still answers: its program was not taken from under it.
  const cli = join(running, "../qcc");
  if (existsSync(cli)) execFileSync(cli, ["thread", "spawn", "--provider", "echo", "--prompt", "hello", "--cwd", work], { env });
  if (!alive(daemonPid)) throw new Error("the daemon ended after the app");
  console.log("the daemon outlived the window");
} catch (error) {
  console.error(`${error.message}\n--- what the app said:\n${said.slice(-6000)}`);
  const log = join(env.QCC_DATA_DIR, "qccd.log");
  if (existsSync(log)) console.error(`--- qccd.log:\n${readFileSync(log, "utf8").slice(-3000)}`);
  process.exitCode = 1;
} finally {
  if (app.exitCode === null && app.signalCode === null) app.kill("SIGKILL");
  if (daemonPid && alive(daemonPid)) {
    process.kill(daemonPid);
    for (let i = 0; i < 50 && alive(daemonPid); i++) await sleep(200);
    if (alive(daemonPid)) process.kill(daemonPid, "SIGKILL");
  }
  rmSync(work, { recursive: true, force: true, maxRetries: 5 });
}
