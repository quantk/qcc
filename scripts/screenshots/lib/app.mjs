// The desktop app on the sandbox's display, worked with the X pointer so that a
// recording shows it, and pictured as the display has it: the in-app browser is a
// window of its own inside, which the page's own screenshots leave out.
import { spawn } from "node:child_process";
import { cpSync, rmSync } from "node:fs";
import { join } from "node:path";

import { Page } from "./page.mjs";
import { REPO, ROOT, sleep, until } from "./stage.mjs";

const STAGED = join(REPO, "apps/desktop/electron/dist");
const DEBUG_PORT = 9331;

export class App {
  static async start(stage, { width, height, scale }) {
    await stage.startDisplay(width, height);
    rmSync(join(STAGED, "web"), { recursive: true, force: true });
    cpSync(join(REPO, "apps/desktop/dist"), join(STAGED, "web"), { recursive: true });
    const app = new App();
    app.stage = stage;
    app.width = width;
    app.height = height;
    app.scale = scale;
    app.process = stage.start("app", "electron", [
      STAGED,
      `--force-device-scale-factor=${scale}`,
      `--remote-debugging-port=${DEBUG_PORT}`,
      // WebGL for the terminals, which a virtual display has no GPU for.
      "--use-gl=angle",
      "--use-angle=swiftshader",
      "--enable-unsafe-swiftshader",
    ]);
    app.page = await Page.attach(DEBUG_PORT, (target) => target.type === "page" && !target.url.startsWith("devtools:"));
    const window = await until("the window", async () => (await stage.sh("xdotool", ["search", "--onlyvisible", "--name", "^qcc$"])).split("\n")[0]);
    // There is no window manager: the window goes where and as large as it is told.
    await stage.sh("xdotool", ["windowmove", window, "0", "0"]);
    await stage.sh("xdotool", ["windowsize", window, String(width), String(height)]);
    await until("the window to fill the display", () => app.page.eval((w) => Math.abs(innerWidth * devicePixelRatio - w) < 4, width));
    await stage.sh("xsetroot", ["-cursor_name", "left_ptr"]);
    await app.rest();
    return app;
  }

  /** Where the pointer is out of every picture's way. */
  async rest() {
    await this.pointer(this.width - 2, this.height - 2);
  }

  async pointer(x, y) {
    await this.stage.sh("xdotool", ["mousemove", String(Math.round(x)), String(Math.round(y))]);
  }

  /** Moves the pointer there at a pace the eye follows. */
  async glide(x, y) {
    const from = Object.fromEntries(
      (await this.stage.sh("xdotool", ["getmouselocation", "--shell"])).split("\n").map((line) => line.split("=")),
    );
    const steps = 16;
    for (let i = 1; i <= steps; i++) {
      // Eased: a pointer that starts and stops at full speed looks like a jump.
      const part = (1 - Math.cos((Math.PI * i) / steps)) / 2;
      await this.pointer(Number(from.X) + (x - from.X) * part, Number(from.Y) + (y - from.Y) * part);
      await sleep(25);
    }
  }

  async click(what, { glide = false, button = 1, at } = {}) {
    let box = await this.page.locate(what);
    const spot = () => ({ x: (box.left + box.width * (at ?? 0.5)) * this.scale, y: box.y * this.scale });
    if (glide) {
      await this.glide(spot().x, spot().y);
      await sleep(250);
      // What it was after may have moved while the pointer travelled.
      box = await this.page.locate(what);
    }
    await this.pointer(spot().x, spot().y);
    await sleep(60);
    await this.stage.sh("xdotool", ["click", String(button)]);
    await sleep(350);
  }

  async hover(what) {
    const box = await this.page.locate(what);
    await this.pointer(box.x * this.scale, box.y * this.scale);
    await sleep(350);
  }

  async key(...keys) {
    await this.stage.sh("xdotool", ["key", ...keys]);
    await sleep(300);
  }

  async type(text) {
    await this.stage.sh("xdotool", ["type", "--delay", "15", text]);
    await sleep(300);
  }

  async shot(file) {
    await this.rest();
    // Tooltips and hover styles go, spinners and highlighting settle.
    await sleep(900);
    await this.stage.sh("import", ["-window", "root", "-depth", "8", "-strip", "-define", "png:compression-level=9", file]);
  }

  /** Records the display, pointer included, until the returned function is called. */
  record(file) {
    const ffmpeg = spawn(
      "ffmpeg",
      ["-loglevel", "error", "-y", "-f", "x11grab", "-draw_mouse", "1", "-video_size", `${this.width}x${this.height}`,
        "-framerate", "12", "-i", this.stage.env.DISPLAY, "-c:v", "libx264", "-crf", "0", "-preset", "ultrafast", file],
      { env: this.stage.env, cwd: ROOT, stdio: ["ignore", "inherit", "inherit"] },
    );
    this.stage.children.push(ffmpeg);
    return async () => {
      if (ffmpeg.exitCode !== null) throw new Error(`ffmpeg stopped recording with code ${ffmpeg.exitCode}`);
      ffmpeg.kill("SIGINT");
      await until("the recording to end", () => ffmpeg.exitCode !== null || ffmpeg.signalCode !== null);
    };
  }

  async close() {
    this.page.close();
    await this.stage.end(this.process);
  }
}
