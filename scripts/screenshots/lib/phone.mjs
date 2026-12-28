// The app in a phone's browser, through remote access: three screens side by side on a
// canvas of the gallery's size.
import { join } from "node:path";

import { Page } from "./page.mjs";
import { question, spawn } from "./scene.mjs";
import { PROJECT, ROOT, sleep, until } from "./stage.mjs";

const VIEWPORT = { width: 390, height: 844, deviceScaleFactor: 1.3, mobile: true };
const DEBUG_PORT = 9332;

export async function phone(stage, file) {
  const asking = await spawn(stage, "Due date filter\n\nAdd `--due-before YYYY-MM-DD` to `invoicer list`.",
    "--model", "sonnet", "--env", "git-worktree", "--env-dir", join(ROOT, "wt/phone"), "--branch", "due-filter");
  await question(stage, asking);
  const listen = `127.0.0.1:${8800 + (process.pid % 100)}`;
  await stage.qcc("remote", "enable", "--listen", listen);
  const { url } = JSON.parse(await stage.qcc("remote", "pair", "--json"));
  const browser = stage.start("chromium", "chromium", [
    "--headless=new",
    `--remote-debugging-port=${DEBUG_PORT}`,
    `--user-data-dir=${join(ROOT, "chromium")}`,
    "--hide-scrollbars",
    "--blink-settings=preferredColorScheme=0",
    "about:blank",
  ]);
  const page = await Page.attach(DEBUG_PORT, (target) => target.type === "page");
  await page.send("Emulation.setDeviceMetricsOverride", VIEWPORT);
  await page.send("Emulation.setTouchEmulationEnabled", { enabled: true });
  await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
  await page.send("Page.navigate", { url });

  const screens = [];
  const take = async (name) => {
    await sleep(1200);
    // The composer takes focus when a thread opens; a phone would not show the ring.
    await page.eval(() => document.activeElement?.blur());
    await sleep(500);
    const screen = join(ROOT, `phone-${name}.png`);
    await page.picture(screen);
    screens.push(screen);
  };
  await page.waitText("Prepare release 1.4");
  await take("list");
  await page.tap({ css: ".thread-row", text: "Due date filter", partial: true, nth: 0 });
  await page.waitText("Allow Bash?");
  await take("question");
  await page.send("Page.navigate", { url: url.replace(/[#?].*$/, "") });
  await page.waitText("Prepare release 1.4");
  await page.tap({ css: ".thread-row", text: "Prepare release 1.4", partial: true });
  await page.waitText("Shall I merge");
  await take("lead");
  page.close();
  await stage.end(browser);
  await compose(stage, screens, file);
  await until("the screens to be put together", () => stage.sh("identify", [file]));
}

async function compose(stage, screens, file) {
  const radius = 36;
  const framed = [];
  for (const [index, screen] of screens.entries()) {
    const out = join(ROOT, `framed-${index}.png`);
    const [width, height] = (await stage.sh("identify", ["-format", "%w %h", screen])).split(" ").map(Number);
    const corner = `roundrectangle 0,0 ${width - 1},${height - 1} ${radius},${radius}`;
    await stage.sh("magick", [screen, "-alpha", "set",
      "(", "-size", `${width}x${height}`, "xc:none", "-fill", "white", "-draw", corner, ")",
      "-compose", "DstIn", "-composite",
      "-compose", "Over", "-fill", "none", "-stroke", "#3a4150", "-strokewidth", "3", "-draw", corner,
      "-bordercolor", "none", "-border", "34x0", out]);
    framed.push(out);
  }
  await stage.sh("magick", [...framed, "-background", "none", "+append",
    "-background", "#0c0e12", "-gravity", "center", "-extent", "1920x1200", "-alpha", "remove", "-alpha", "off",
    "-depth", "8", "-strip", "-define", "png:compression-level=9", file]);
}
