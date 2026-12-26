// Scrolls the real app in Electron on a headless 144 Hz Wayland output drawn by the real GPU, and
// prints what Chromium's trace says about it, one JSON line per gesture. See README.md.
import { execFileSync, spawn } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { connect, createServer } from "node:net";
import { join, resolve } from "node:path";

import { summarize } from "./trace.mjs";

const [seedDir, app, ...wanted] = process.argv.slice(2);
const seed = resolve(seedDir ?? "");
if (!seedDir || !app) throw new Error("usage: run.mjs SEED_DIR APP_DIR [SCENARIO…]");
const RUNS = Number(process.env.RUNS ?? 1);
const HZ = Number(process.env.HZ ?? 144);
const OUT = process.env.OUT;
const [WIDTH, HEIGHT] = (process.env.SIZE ?? "1600x1000").split("x");
/** `zoom=125,timeline-text=110`, as `qcc desktop set` takes them. */
const SET = (process.env.SET ?? "").split(",").filter(Boolean).map((pair) => pair.split("="));

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
// Short: a unix socket's path has a limit.
const work = mkdtempSync("/tmp/qs-");
const runtime = join(work, "run");
mkdirSync(runtime, { mode: 0o700 });
const started = [];
const start = (program, args, env, log) => {
  const child = spawn(program, args, { env, stdio: ["ignore", "pipe", "pipe"] });
  const keep = [];
  for (const stream of [child.stdout, child.stderr]) stream.on("data", (text) => keep.push(text));
  child.said = () => Buffer.concat(keep).toString();
  child.on("error", (error) => console.error(`${program}: ${error.message}`));
  child.on("exit", (code) => process.env.VERBOSE && console.error(`${log} ended: ${code}\n${child.said().slice(-3000)}`));
  started.push(child);
  return child;
};

const env = { ...process.env, XDG_RUNTIME_DIR: runtime, QCC_DATA_DIR: join(work, "data"), QCC_SOCKET: join(work, "d.sock") };
for (const name of ["QCC_THREAD_ID", "WAYLAND_DISPLAY", "DISPLAY", "HYPRLAND_INSTANCE_SIGNATURE"]) delete env[name];

async function until(what, test, ms = 6_000) {
  const end = Date.now() + ms;
  for (;;) {
    const found = await Promise.resolve().then(test).catch(() => null);
    if (found) return found;
    if (Date.now() > end) throw new Error(`waited too long for ${what}`);
    await sleep(50);
  }
}

class Page {
  static async open(port, type) {
    const target = await until(`the ${type}`, async () =>
      (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === type),
    );
    const page = new Page();
    page.ws = new WebSocket(target.webSocketDebuggerUrl);
    page.pending = new Map();
    page.events = [];
    page.next = 0;
    await new Promise((done) => page.ws.addEventListener("open", done));
    page.ws.addEventListener("message", ({ data }) => {
      const message = JSON.parse(data);
      if (message.id) {
        const { done, fail } = page.pending.get(message.id);
        page.pending.delete(message.id);
        if (message.error) fail(new Error(message.error.message));
        else done(message.result);
      } else if (message.method === "Tracing.dataCollected") page.events.push(...message.params.value);
      else if (message.method === "Tracing.tracingComplete") page.traced?.();
      else if (message.method === "Runtime.exceptionThrown") console.error("page:", JSON.stringify(message.params.exceptionDetails).slice(0, 600));
    });
    await page.send("Runtime.enable");
    return page;
  }
  send(method, params = {}) {
    return new Promise((done, fail) => {
      this.pending.set(++this.next, { done, fail });
      this.ws.send(JSON.stringify({ id: this.next, method, params }));
    });
  }
  async eval(expression) {
    const { result, exceptionDetails } = await this.send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    if (exceptionDetails) throw new Error(JSON.stringify(exceptionDetails).slice(0, 500));
    return result.value;
  }
  async trace(during, only) {
    this.events = [];
    const categories = only ?? ["devtools.timeline", "disabled-by-default-devtools.timeline", "cc", "benchmark", "blink.user_timing", "toplevel"];
    if (process.env.PROFILE) categories.push("disabled-by-default-v8.cpu_profiler", "v8.execute");
    if (process.env.CATEGORIES) categories.push(...process.env.CATEGORIES.split(","));
    await this.send("Tracing.start", { transferMode: "ReportEvents", traceConfig: { includedCategories: categories, excludedCategories: ["*"] } });
    await this.eval("performance.mark('bench-start')");
    await during();
    await this.eval("performance.mark('bench-end')");
    const complete = new Promise((done) => (this.traced = done));
    await this.send("Tracing.end");
    await complete;
    return this.events;
  }
  async shot(name) {
    const { data } = await this.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(OUT, `${name}.png`), Buffer.from(data, "base64"));
  }
}

// ---- What is scrolled. `area` is the element's selector.

const clickText = (text) => `(() => {
  const all = [...document.querySelectorAll("button, [role=tab], [role=treeitem], a")];
  const found = all.find((e) => (e.getAttribute("aria-label") ?? "").startsWith(${JSON.stringify(text)})) ?? all.find((e) => e.textContent.trim().startsWith(${JSON.stringify(text)}));
  if (!found) return false;
  found.scrollIntoView({ block: "nearest" });
  found.click();
  return true;
})()`;
const click = (page, text) => until(`"${text}"`, () => page.eval(clickText(text)));
const tab = (page, text) => until(`the tab "${text}"`, () => page.eval(`(() => {
  const found = [...document.querySelectorAll("main [role=tab]")].find((e) => e.textContent.trim().startsWith(${JSON.stringify(text)}));
  found?.click();
  return !!found;
})()`));
/** Marks the largest vertical scroller matching `within`. */
const mark = (page, within) =>
  until(`a scroller in ${within}`, () =>
    page.eval(`(() => {
      document.querySelectorAll("[data-bench]").forEach((e) => delete e.dataset.bench);
      const root = document.querySelectorAll(${JSON.stringify(within)});
      const all = [...root].flatMap((e) => [e, ...e.querySelectorAll("*")]);
      const found = all.filter((e) => e.scrollHeight > e.clientHeight + 200 && /auto|scroll/.test(getComputedStyle(e).overflowY))
        .sort((a, b) => b.clientHeight * b.clientWidth - a.clientHeight * a.clientWidth)[0];
      if (!found) return false;
      found.dataset.bench = "";
      return true;
    })()`),
  );
// The echo agent streams word by word and drops line breaks. These stand for the breaks and spaces
// inside a "word", and `relay` puts them back on the way to the window.
const BREAK = "\u23ce";
const SPACE = "\u2423";
const oneWord = (text) => text.replaceAll("\n", BREAK).replaceAll(" ", SPACE);
function relay(path) {
  const server = createServer((window) => {
    const daemon = connect(env.QCC_SOCKET);
    window.pipe(daemon);
    daemon.setEncoding("utf8");
    daemon.on("data", (text) => window.write(text.replaceAll(BREAK, "\\n").replaceAll(SPACE, " ")));
    for (const socket of [window, daemon]) socket.on("error", () => {}).on("close", () => (window.destroy(), daemon.destroy()));
  });
  return new Promise((done) => server.listen(path, done));
}

const cli = (...args) => execFileSync("qcc", args, { env, encoding: "utf8" });
const threadId = (title) => JSON.parse(cli("thread", "list", "--json")).threads?.find((t) => t.title === title)?.id;

/** Clicks each in the tree of files, once it is there. */
async function openInTree(page, ...names) {
  for (const name of names) {
    await until(`${name} in the tree`, () => page.eval(`(() => {
      const found = [...document.querySelectorAll("[aria-label='Side panel'] button")]
        .find((e) => [...e.querySelectorAll("span"), e].some((part) => part.textContent.trim() === ${JSON.stringify(name)}));
      if (found && found.getAttribute("aria-expanded") !== "true") found.click();
      return !!found;
    })()`));
  }
}

const SCENARIOS = {
  metrics: async (page) => {
    await click(page, "Metrics");
    await sleep(1500);
    await mark(page, "main");
  },
  timeline: async (page) => {
    await click(page, "BENCH long");
    await tab(page, "Timeline");
    await sleep(1500);
    await mark(page, "[aria-label=Timeline]");
  },
  sidebar: async (page) => mark(page, "aside, nav"),
  changes: async (page) => {
    await click(page, "BENCH long");
    await tab(page, "Changes");
    await sleep(2500);
    await mark(page, "main");
  },
  file: async (page) => {
    await click(page, "BENCH long");
    await openInTree(page, "src", "big.ts");
    await sleep(2000);
    await mark(page, "main .thread");
  },
  guide: async (page) => {
    await click(page, "BENCH long");
    await openInTree(page, "guide.md");
    await sleep(1500);
    await mark(page, "main .thread");
  },
  tree: async (page) => {
    await click(page, "BENCH long");
    await openInTree(page, "src", ...Array.from({ length: 20 }, (_, i) => `mod${i}`));
    await mark(page, "[aria-label='Side panel']");
  },
  settings: async (page) => {
    await click(page, "Settings");
    await click(page, "Layout");
    await mark(page, "main");
  },
  streaming: async (page) => {
    await click(page, "BENCH streaming");
    await tab(page, "Timeline");
    await sleep(1000);
    await mark(page, "[aria-label=Timeline]");
    const id = threadId("BENCH streaming thread");
    const text = readFileSync(new URL("./reply.md", import.meta.url), "utf8");
    // A long answer already there, and more of it.
    cli("thread", "send", id, `/slow ${oneWord(text)} ${text.replaceAll("\n", BREAK)}`);
    await sleep(800);
  },
};

/** A thread of one kind of content each, as `seed.py` makes them. */
const threadKinds = new Set(["charts", "mermaid", "html", "tables", "lines", "pictures", "attachments", "steps", "subthreads", "notes", "running"]);
for (const kind of threadKinds) {
  SCENARIOS[kind] = async (page) => {
    await click(page, `KIND ${kind}`);
    await tab(page, "Timeline");
    await sleep(1200);
    await mark(page, "[aria-label=Timeline]");
    // Commands that go on printing: spinners, a live output and a ticking clock at the end, and a badge in the sidebar.
    if (kind === "running") {
      cli("thread", "send", threadId("KIND running"), "/run 80 2000 make");
      await sleep(1000);
    }
    // Only pictures the daemon stored itself have a preview, so these are sent, not seeded.
    if (kind === "attachments") {
      const files = Array.from({ length: 8 }, (_, i) => join(seed, "pictures", `shot-${i}.png`));
      for (let i = 0; i < 12; i++) {
        cli("thread", "send", threadId("KIND attachments"), `pictures ${i}`, ...[0, 3, 5].flatMap((k) => ["--attach", files[(i + k) % 8]]));
        await sleep(150);
      }
      await sleep(1000);
    }
    if (kind === "notes") for (let i = 0; i < 6; i++) await note(page, i);
  };
}

/** Leaves a note on a passage of a reply in view, which paints the passage with a highlight. */
async function note(page, nth) {
  const box = await page.eval(`(() => {
    const view = document.querySelector("[data-bench]").getBoundingClientRect();
    const passages = [...document.querySelectorAll("[data-bench] [data-index] p")].filter((p) => { const b = p.getBoundingClientRect(); return b.top > view.top + 60 && b.bottom < view.bottom - 60 && b.width > 300; });
    const text = passages[${nth % 4}]?.firstChild;
    if (!text) return null;
    const range = document.createRange();
    range.setStart(text, 0);
    range.setEnd(text, Math.min(60, text.length));
    getSelection().removeAllRanges();
    getSelection().addRange(range);
    passages[${nth % 4}].dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
    return true;
  })()`);
  if (!box) return;
  // The button is always there, and does nothing until the selection is offered to it.
  await until("the offer of a note", () => page.eval(`!!document.querySelector("[aria-label^='Leave a note on the selection'][aria-hidden=false]")`));
  await click(page, "Leave a note on the selection");
  await until("the note's field", () => page.eval(`document.activeElement?.getAttribute("aria-label") === "Note"`));
  await page.send("Input.insertText", { text: `note ${nth}` });
  await page.eval(`document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }))`);
  await sleep(300);
}

/**
 * At a constant speed, how far content strayed from where that speed takes it between two frames:
 * a jump the reader sees, though every frame was on time.
 */
function watched({ blank, max: blankPx, moves }, gesture) {
  if (gesture.startsWith("wheel")) return { blank, blankPx };
  const speeds = moves.filter(([, dy]) => dy !== 0).map(([ms, dy]) => dy / ms).sort((a, b) => a - b);
  const speed = speeds[speeds.length >> 1] ?? 0;
  const moving = moves.slice(moves.findIndex(([, dy]) => dy !== 0) + 5, moves.findLastIndex(([, dy]) => dy !== 0) - 5);
  const off = moving.map(([ms, dy]) => Math.abs(dy - speed * ms)).sort((a, b) => a - b);
  return { blank, blankPx, jumps: off.filter((px) => px > 24).length, jumpPx: Math.round(off.at(-1) ?? 0) };
}

const at = (page) => page.eval(`(() => {
  const e = document.querySelector("[data-bench]"), b = e.getBoundingClientRect();
  // Off the middle: in a narrow window the side panel lies over the right part.
  return { x: b.x + b.width / 4, y: b.y + b.height / 2, top: e.scrollTop, height: e.scrollHeight, view: e.clientHeight };
})()`);

/**
 * Notches of a mouse wheel, which Chromium animates. Sent by the main process: a wheel event of the
 * DevTools protocol counts as a touchpad's and jumps. Negative `dy` is up.
 */
async function wheel(page, dy, everyMs, ms) {
  const { x, y } = await at(page);
  const end = Date.now() + ms;
  let due = Date.now();
  while (Date.now() < end) {
    void shell.eval(`electronWindow.webContents.sendInputEvent({ type: "mouseWheel", x: ${Math.round(x)}, y: ${Math.round(y)}, deltaX: 0, deltaY: ${-dy}, wheelTicksX: 0, wheelTicksY: ${-Math.sign(dy)}, hasPreciseScrollingDeltas: false, canScroll: true })`);
    due += everyMs;
    await sleep(Math.max(0, due - Date.now()));
  }
  await sleep(250);
}
/** A touchpad's: small precise steps at a constant speed, px/s. */
async function glide(page, speed, ms) {
  const { x, y } = await at(page);
  await page.send("Input.synthesizeScrollGesture", { x, y, yDistance: (-speed * ms) / 1000, speed: Math.abs(speed), gestureSourceType: "mouse", preventFling: true });
}

/**
 * How the marked area is scrolled: a layer moved by the compositor (`composited`), or one drawn again
 * for each frame, and why. Of a trace of its own, as the dump of the layers is slow to make.
 */
async function layerOf(page) {
  const events = await page.trace(async () => {
    await page.eval(`(async () => { const e = document.querySelector("[data-bench]"); for (const by of [-40, 40, -40, 40]) { e.scrollTop += by; await new Promise(requestAnimationFrame); } })()`);
    await sleep(100);
  }, ["blink.user_timing", "disabled-by-default-cc.debug"]);
  const { width, height, bounds } = await page.eval(`(() => { const e = document.querySelector("[data-bench]"), d = devicePixelRatio; return { width: e.clientWidth * d, height: e.clientHeight * d, bounds: e.scrollHeight * d }; })()`);
  const trees = events.filter((event) => event.name.endsWith("ReceivedPropertyTrees")).at(-1)?.args.property_trees;
  const node = trees?.scroll_tree.nodes.find(({ container_bounds: box, bounds: all }) =>
    Math.abs(box.height - height) < 3 && Math.abs(box.width - width) < 40 && Math.abs(all.height - bounds) < 0.02 * bounds + 40);
  return node ? { composited: node.is_composited, reasons: node.main_thread_scrolling_reasons ?? node.main_thread_repaint_reasons } : { composited: null };
}

const MS = 1500;
const GESTURES = {
  // Rows not drawn before, upwards from the end; then the same rows again.
  "wheel up": (page) => wheel(page, -120, 60, MS),
  "wheel down": (page) => wheel(page, 120, 60, MS),
  "glide up": (page) => glide(page, -1500, MS),
  "glide down": (page) => glide(page, 1500, MS),
  "fast up": (page) => glide(page, -8000, MS),
  "fast down": (page) => glide(page, 8000, MS),
};

/**
 * How much of the view had no rows yet, sampled as the main thread hears of each scroll, before the app
 * does: what the compositor showed until now, having scrolled past what was drawn. For lists whose rows are
 * absolutely placed. With WATCH=blank or WATCH=moves only, as looking
 * takes up to 5 ms of each frame.
 */
const WATCH = `(() => {
  const MOVES = ${process.env.WATCH === "moves"};
  const e = document.querySelector("[data-bench]");
  const seen = (window.benchBlank = { frames: 0, blank: 0, max: 0, moves: [] });
  const look = () => {
    const rows = [...e.querySelectorAll("[data-index], [data-source-line]")];
    if (rows.length > 0) {
      const view = e.getBoundingClientRect();
      let top = Infinity, bottom = -Infinity;
      for (const row of rows) {
        const box = row.getBoundingClientRect();
        top = Math.min(top, box.top);
        bottom = Math.max(bottom, box.bottom);
      }
      const above = e.scrollTop < 40 ? 0 : top - view.top;
      const below = e.scrollHeight - e.scrollTop - e.clientHeight < 60 ? 0 : view.bottom - bottom;
      const blank = Math.round(Math.max(0, above) + Math.max(0, below));
      seen.frames++;
      if (blank > 12) seen.blank++;
      seen.max = Math.max(seen.max, Math.min(blank, e.clientHeight));
    }
  };
  // How far what is in view went in each frame: the same row, before and after.
  let on = true, row = null, y = 0, last = 0;
  const follow = (now) => {
    if (!on) return;
    const view = e.getBoundingClientRect();
    if (row?.isConnected) seen.moves.push([now - last, row.getBoundingClientRect().top - y]);
    row = document.elementFromPoint(view.x + view.width / 2, view.y + view.height / 2)?.closest("[data-source-line], [data-index], [data-thread-id], tr") ?? null;
    if (row) y = row.getBoundingClientRect().top;
    last = now;
    requestAnimationFrame(follow);
  };
  if (MOVES) requestAnimationFrame(follow);
  window.addEventListener("scroll", look, { capture: true, passive: true });
  seen.stop = () => (on = false) || window.removeEventListener("scroll", look, { capture: true });
})()`;

/**
 * WATCH=steps: where the row in the middle of the view is after each frame, and every write of the
 * scroll position by the app. Read when the frame's layout is done, so it costs little.
 */
const STEPS = `(() => {
  const e = document.querySelector("[data-bench]");
  const seen = (window.benchSteps = { steps: [], writes: 0 });
  const own = Object.getOwnPropertyDescriptor(Element.prototype, "scrollTop");
  Object.defineProperty(e, "scrollTop", { configurable: true, get() { return own.get.call(this); }, set(top) { seen.writes++; own.set.call(this, top); } });
  const to = e.scrollTo;
  e.scrollTo = (...args) => { seen.writes++; to.apply(e, args); };
  const { port1, port2 } = new MessageChannel();
  let on = true, row = null, y = 0, at = 0, last = 0;
  const pick = () => {
    const view = e.getBoundingClientRect();
    row = document.elementFromPoint(view.x + view.width / 4, view.y + view.height / 2)?.closest("[data-index], tr, section, .grid, .settings-row") ?? e.firstElementChild;
    y = row.getBoundingClientRect().top;
  };
  port1.onmessage = () => {
    const now = row?.isConnected ? row.getBoundingClientRect().top : null;
    if (now !== null) seen.steps.push([at - last, now - y]);
    last = at;
    // Another row only when this one is far: the change of row must not hide a jump.
    if (now === null || now < -300 || now > innerHeight + 300) pick();
    else y = now;
  };
  const frame = (time) => { if (on) { at = time; port2.postMessage(0); requestAnimationFrame(frame); } };
  pick();
  requestAnimationFrame((time) => { last = time; requestAnimationFrame(frame); });
  seen.stop = () => { on = false; delete e.scrollTop; delete e.scrollTo; };
})()`;

/** How even the movement was: px a frame, and the change of it from one frame to the next. */
function evenness({ steps, writes }) {
  if (OUT) writeFileSync(join(OUT, `steps-${(evenness.count = (evenness.count ?? 0) + 1)}.json`), JSON.stringify(steps));
  const first = steps.findIndex(([, dy]) => dy !== 0);
  const moving = steps.slice(first, steps.findLastIndex(([, dy]) => dy !== 0) + 1).map(([ms, dy]) => (dy / ms) * 6.944);
  const way = Math.sign(moving.reduce((sum, dy) => sum + dy, 0));
  const jerk = moving.slice(1).map((dy, i) => Math.abs(dy - moving[i])).sort((a, b) => a - b);
  const px = (q) => Math.round((jerk[Math.min(jerk.length - 1, Math.floor(q * jerk.length))] ?? 0) * 10) / 10;
  return {
    // The longest wait for a frame that then moved the content, ms.
    freeze: Math.round(Math.max(0, ...steps.slice(first + 1).filter(([, dy]) => dy !== 0).map(([ms]) => ms))),
    writes, jerk50: px(0.5), jerk95: px(0.95), jerkMax: px(1),
    // Frames that stood still or went the other way in the middle of a movement.
    still: moving.filter((dy) => dy === 0).length,
    back: moving.filter((dy) => dy * way < -0.5).length,
  };
}

let code = 0;
let page;
/** The main process, over Node's inspector. */
let shell;
if (OUT) mkdirSync(OUT, { recursive: true });
try {
  cpSync(join(seed, "data"), env.QCC_DATA_DIR, { recursive: true });
  // A home of its own: the daemon asks installed agents for their usage limits, and must not here.
  start("qccd", [], { ...env, HOME: work }, "qccd");
  // Weston, as wlroots' headless output does not tell its clients its rate and they draw at 60 Hz.
  start("weston", [
    "--backend=headless", "--renderer=gl", "--socket=wayland-1", "--no-config", "--shell=kiosk-shell.so", "--idle-time=0",
    `--width=${WIDTH}`, `--height=${HEIGHT}`, `--refresh-rate=${HZ * 1000}`,
  ], env, "weston");
  await until("weston", () => readFileSync("/proc/net/unix", "utf8").includes(join(runtime, "wayland-1")));
  await until("qccd", () => cli("daemon", "status"));
  for (const [key, value] of SET) cli("desktop", "set", key, value);
  const port = 9300 + Math.floor(Math.random() * 600);
  await relay(join(work, "relay.sock"));
  cpSync(join(app, "electron/dist"), join(work, "app"), { recursive: true });
  cpSync(join(app, "dist"), join(work, "app/web"), { recursive: true });
  start("electron", [
    "--ozone-platform=wayland", `--remote-debugging-port=${port}`, `--inspect=127.0.0.1:${port + 1}`, join(work, "app"),
  ], { ...env, QCC_PROFILE_DIR: process.env.USER_DATA ?? join(work, "profile"), QCC_SOCKET: join(work, "relay.sock"), WAYLAND_DISPLAY: "wayland-1" }, "electron");
  page = await Page.open(port, "page");
  shell = await Page.open(port + 1, "node");
  await until("the window", () => shell.eval("globalThis.electronWindow = process.mainModule.require('electron').BrowserWindow.getAllWindows()[0]; !!electronWindow"));
  await until("the threads", () => page.eval("document.querySelectorAll('[data-thread-id]').length > 5"));
  console.error("gpu_compositing:", await shell.eval("process.mainModule.require('electron').app.getGPUFeatureStatus().gpu_compositing"));

  for (const [name, prepare] of Object.entries(SCENARIOS)) {
    if (wanted.length > 0 && !wanted.includes(name)) continue;
    await prepare(page);
    if (process.env.PANEL) {
      const toggle = { open: "Show the side panel", closed: "Hide the side panel" }[process.env.PANEL];
      await page.eval(`document.querySelector("header button[title^='${toggle}']")?.click()`);
    }
    await sleep(500);
    if (process.env.LAYER) {
      const { dpr, view } = await page.eval(`(() => { const e = document.querySelector("[data-bench]"); return { dpr: devicePixelRatio, view: [e.clientWidth, e.clientHeight] }; })()`);
      console.log(JSON.stringify({ layer: name, set: process.env.SET, panel: process.env.PANEL, dpr, view, ...(await layerOf(page)) }));
    }
    if (process.env.EVAL) console.log(await page.eval(readFileSync(process.env.EVAL, "utf8")));
    const top = ["timeline", "streaming"].includes(name) || threadKinds.has(name) ? "e.scrollHeight" : "0";
    if (OUT) await page.shot(`${name}-start`);
    for (let run = 0; run < RUNS; run++) {
      await page.eval(`(() => { const e = document.querySelector("[data-bench]"); e.scrollTop = ${top}; })()`);
      await sleep(600);
      const order = Object.keys(GESTURES);
      if (top === "0") order.sort((a, b) => a.split(" ")[0] === b.split(" ")[0] ? (a.endsWith("down") ? -1 : 1) : order.indexOf(a) - order.indexOf(b));
      for (const gesture of order) {
        if (process.env.GESTURES && !process.env.GESTURES.split(",").includes(gesture)) continue;
        const before = await at(page);
        if (process.env.WATCH) await page.eval(process.env.WATCH === "steps" ? STEPS : WATCH);
        const events = await page.trace(() => GESTURES[gesture](page));
        const seen = process.env.WATCH === "steps" ? evenness(await page.eval("benchSteps.stop(), { ...benchSteps, stop: null }")) : process.env.WATCH ? watched(await page.eval("benchBlank.stop(), { ...benchBlank, stop: null }"), gesture) : {};
        const after = await at(page);
        if (OUT && process.env.TRACES) writeFileSync(join(OUT, `${name}-${gesture.replace(" ", "-")}-${run}.json`), JSON.stringify(events));
        console.log(JSON.stringify({ name, gesture, run, ...(SET.length || process.env.PANEL ? { set: process.env.SET, panel: process.env.PANEL, size: process.env.SIZE } : {}), moved: Math.round(after.top - before.top), ...seen, ...summarize(events, HZ) }));
      }
    }
    if (OUT) {
      await sleep(400);
      await page.shot(`${name}-end`);
      await page.send("Emulation.setDeviceMetricsOverride", { width: 420, height: 860, deviceScaleFactor: 2, mobile: false });
      await sleep(600);
      await page.shot(`${name}-narrow`);
      await page.send("Emulation.clearDeviceMetricsOverride");
      await sleep(300);
    }
  }
} catch (error) {
  console.error(error);
  code = 1;
  if (OUT && page) await page.shot("failed").catch(() => {});
  if (process.env.VERBOSE) for (const child of started) console.error(child.spawnfile, child.said().slice(-2000));
} finally {
  for (const child of started.reverse()) child.kill("SIGTERM");
  await sleep(500);
  for (const child of started) if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
  // Twice: Electron's helpers outlive it for a moment, and write their caches again.
  for (let i = 0; i < 2; i++) {
    rmSync(work, { recursive: true, force: true, maxRetries: 5 });
    await sleep(700);
  }
}
process.exit(code);
