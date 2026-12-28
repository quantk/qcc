// The sandbox of a shoot: a scratch HOME, a daemon with the demo project, a virtual
// display and the programs on it. Everything lives under one directory and is ended
// with it; nothing of the user's is read or touched.
import { execFile, spawn } from "node:child_process";
import { chmodSync, cpSync, existsSync, mkdirSync, openSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { delimiter, join } from "node:path";
import { promisify } from "node:util";

const run = promisify(execFile);

export const KIT = join(import.meta.dirname, "..");
export const REPO = join(KIT, "../..");
/** Short and fixed: paths below it are on screen, and a unix socket's path has a limit. */
export const ROOT = process.env.QCC_SHOTS_ROOT || "/tmp/qcc-demo";
export const PROJECT = join(ROOT, "invoicer");
const MARKER = join(ROOT, ".qcc-screenshots");

export const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

export async function until(what, test, ms = 60_000) {
  const end = Date.now() + ms;
  let failure;
  while (Date.now() < end) {
    try {
      const found = await test();
      if (found) return found;
    } catch (error) {
      failure = error;
    }
    await sleep(150);
  }
  throw new Error(`waited too long for ${what}${failure ? `: ${failure.message}` : ""}`);
}

function alive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

async function freePort(preferred) {
  const listen = (port) =>
    new Promise((done) => {
      const server = createServer();
      server.once("error", () => done(null));
      server.listen(port, "127.0.0.1", () => {
        const found = server.address().port;
        server.close(() => done(found));
      });
    });
  return (preferred && (await listen(preferred))) ?? (await listen(0));
}

export class Stage {
  children = [];

  static async open() {
    if (existsSync(ROOT)) {
      if (!existsSync(MARKER)) throw new Error(`${ROOT} exists and is not a shoot's: remove it or set QCC_SHOTS_ROOT`);
      const owner = Number(readFileSync(MARKER, "utf8"));
      if (owner && owner !== process.pid && alive(owner)) throw new Error(`another shoot (pid ${owner}) is using ${ROOT}`);
      rmSync(ROOT, { recursive: true, force: true });
    }
    mkdirSync(ROOT, { recursive: true });
    writeFileSync(MARKER, String(process.pid));
    const stage = new Stage();
    await stage.prepare();
    return stage;
  }

  async prepare() {
    const home = join(ROOT, "home");
    for (const dir of ["home/.config", "home/.local/share", "home/.cache", "home/.local/state", "data", "profile", "run", "hold", "tmp"]) {
      mkdirSync(join(ROOT, dir), { recursive: true });
    }
    chmodSync(join(ROOT, "run"), 0o700);
    // Only what the Nix shell brought: none of the user's programs, other agents included.
    const tools = process.env.PATH.split(delimiter).filter((dir) => dir.startsWith("/nix/store/"));
    this.path = [join(KIT, "agent"), join(REPO, "target/debug"), ...tools].join(delimiter);
    const bash = tools.map((dir) => join(dir, "bash")).find(existsSync);
    this.env = {
      HOME: home,
      USER: "sam",
      LOGNAME: "sam",
      SHELL: bash,
      PATH: this.path,
      LANG: "C.UTF-8",
      TERM: "xterm-256color",
      TMPDIR: join(ROOT, "tmp"),
      XDG_CONFIG_HOME: join(home, ".config"),
      XDG_DATA_HOME: join(home, ".local/share"),
      XDG_CACHE_HOME: join(home, ".cache"),
      XDG_STATE_HOME: join(home, ".local/state"),
      XDG_RUNTIME_DIR: join(ROOT, "run"),
      // Neither the user's notifications, keyring nor colour scheme.
      DBUS_SESSION_BUS_ADDRESS: "unix:path=/nonexistent",
      // The app follows the system, and the pictures are dark.
      GTK_THEME: "Adwaita:dark",
      QCC_DATA_DIR: join(ROOT, "data"),
      QCC_SOCKET: join(ROOT, "qccd.sock"),
      QCC_PROFILE_DIR: join(ROOT, "profile"),
      FONTCONFIG_FILE: join(ROOT, "fonts.conf"),
      PYTHONDONTWRITEBYTECODE: "1",
    };
    this.writeFonts();
    this.writeHome(home);
    await this.sh(join(KIT, "demo/make-project.sh"), [PROJECT]);
    this.port = await freePort(8000);
    writeFileSync(join(ROOT, "port"), String(this.port));
  }

  writeFonts() {
    const dirs = (process.env.QCC_SHOTS_FONTS ?? "").split(delimiter).filter(Boolean);
    const prefer = (family, ...fonts) =>
      `<alias binding="strong"><family>${family}</family><prefer>${fonts.map((f) => `<family>${f}</family>`).join("")}</prefer></alias>`;
    writeFileSync(
      this.env.FONTCONFIG_FILE,
      `<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "fonts.dtd">
<fontconfig>
${dirs.map((dir) => `<dir>${dir}/share/fonts</dir>`).join("\n")}
<cachedir>${join(ROOT, "home/.cache/fontconfig")}</cachedir>
${prefer("sans-serif", "Inter", "DejaVu Sans")}
${prefer("system-ui", "Inter", "DejaVu Sans")}
${prefer("monospace", "JetBrains Mono", "DejaVu Sans Mono")}
${prefer("ui-monospace", "JetBrains Mono", "DejaVu Sans Mono")}
</fontconfig>
`,
    );
  }

  writeHome(home) {
    // The terminals run the user's login shell, the one of /etc/passwd whatever SHELL says,
    // and its default prompt names the user and the machine. Each shell is given ours.
    const bash = `export PATH='${this.path}'\nPS1='\\[\\e[32m\\]invoicer\\[\\e[0m\\] $ '\nPS0=\n`;
    writeFileSync(join(home, ".bashrc"), bash);
    writeFileSync(join(home, ".bash_profile"), bash);
    writeFileSync(join(home, ".zshrc"), `export PATH='${this.path}'\nPROMPT='%F{green}invoicer%f $ '\nRPROMPT=\nunsetopt PROMPT_SP\n`);
    mkdirSync(join(home, ".config/fish"), { recursive: true });
    writeFileSync(
      join(home, ".config/fish/config.fish"),
      `set -gx PATH ${this.path.split(delimiter).map((dir) => `'${dir}'`).join(" ")}\nset -g fish_greeting\n` +
        "function fish_prompt; set_color green; echo -n invoicer; set_color normal; echo -n ' $ '; end\n" +
        "function fish_right_prompt; end\nfunction fish_title; end\n",
    );
    cpSync(join(KIT, "demo/home"), home, { recursive: true });
  }

  /** Runs a program in the sandbox to its end and returns what it printed. */
  async sh(program, args, options = {}) {
    const { stdout } = await run(program, args, { env: this.env, cwd: ROOT, ...options });
    return stdout.trim();
  }

  qcc(...args) {
    return this.sh(join(REPO, "target/debug/qcc"), args);
  }

  async threads() {
    return JSON.parse(await this.qcc("thread", "list", "--json"));
  }

  /** Starts a program that lasts as long as the shoot, its output in `<name>.log`. */
  start(name, program, args, options = {}) {
    const log = openSync(join(ROOT, `${name}.log`), "a");
    const child = spawn(program, args, { env: this.env, cwd: ROOT, stdio: ["ignore", log, log], ...options });
    this.children.push(child);
    return child;
  }

  async startDaemon(...args) {
    this.daemon = this.start("qccd", join(REPO, "target/debug/qccd"), args);
    await until("the daemon", () => this.qcc("daemon", "status"));
  }

  async startDisplay(width, height) {
    let number = 130;
    while (existsSync(`/tmp/.X11-unix/X${number}`) || existsSync(`/tmp/.X${number}-lock`)) number++;
    this.env.DISPLAY = `:${number}`;
    this.display = this.start("xvfb", "Xvfb", [`:${number}`, "-screen", "0", `${width}x${height}x24`, "-nolisten", "tcp"]);
    await until("the display", () => this.sh("xdotool", ["getmouselocation"]));
  }

  hold(name) {
    writeFileSync(join(ROOT, "hold", name), "");
  }

  release(name) {
    rmSync(join(ROOT, "hold", name), { force: true });
  }

  async end(child) {
    if (!child || child.exitCode !== null || child.signalCode !== null) return;
    child.kill("SIGTERM");
    await until("a program to end", () => child.exitCode !== null || child.signalCode !== null, 10_000).catch(() => child.kill("SIGKILL"));
  }

  /** What the daemon and the agents started: they have the sandbox's HOME and nothing else does. */
  strays() {
    const mark = `HOME=${join(ROOT, "home")}`;
    return readdirSync("/proc")
      .filter((name) => /^\d+$/.test(name) && Number(name) !== process.pid)
      .filter((pid) => {
        try {
          return readFileSync(`/proc/${pid}/environ`, "utf8").split("\0").includes(mark);
        } catch {
          return false;
        }
      })
      .map(Number);
  }

  async close() {
    // The display last: the others draw on it. The app before the daemon, or it starts another.
    for (const child of [...this.children].reverse()) {
      if (child !== this.display) await this.end(child);
    }
    for (const signal of ["SIGTERM", "SIGKILL"]) {
      for (const pid of this.strays()) if (alive(pid)) process.kill(pid, signal);
      await sleep(500);
    }
    await this.end(this.display);
    if (!process.env.QCC_SHOTS_KEEP) rmSync(ROOT, { recursive: true, force: true });
  }
}
