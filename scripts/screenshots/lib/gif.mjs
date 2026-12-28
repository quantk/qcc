// The recording: a lead hands out three tasks, one child asks for permission, it is
// allowed from the Agents tab, and the lead reports back.
import { statSync } from "node:fs";
import { join } from "node:path";

import { idle, openInPanel, pace, panel, question, select, spawnLead, thread } from "./scene.mjs";
import { ROOT, sleep, until } from "./stage.mjs";

const LIMIT = 2 * 1024 * 1024;

export async function gif(stage, app, file) {
  pace(1);
  await stage.qcc("desktop", "set", "side-panel-width", "460");
  const lead = await spawnLead(stage);
  await select(app, "Prepare release");
  await panel(app, false);
  await app.pointer(app.width * 0.62, app.height * 0.72);
  const film = join(ROOT, "demo.mkv");
  const stop = app.record(film);
  const due = await thread(stage, "Due date filter");
  await question(stage, due.id);
  await sleep(2500);
  await app.click({ label: "Show the side panel (Ctrl+B)" }, { glide: true });
  await sleep(700);
  await app.click({ css: "button", text: "Agents", partial: true }, { glide: true });
  await sleep(2500);
  await app.click({ css: "button", text: "Allow" }, { glide: true });
  await idle(stage, lead);
  await app.glide(app.width * 0.62, app.height * 0.72);
  await sleep(3500);
  await stop();
  await encode(stage, film, file);
}

async function encode(stage, film, file) {
  const palette = join(ROOT, "palette.png");
  const raw = join(ROOT, "raw.gif");
  // The last frame stays long enough to be read before the loop starts again.
  const frames = "fps=10,tpad=stop_mode=clone:stop_duration=3";
  await stage.sh("ffmpeg", ["-loglevel", "error", "-y", "-i", film, "-vf", `${frames},palettegen=stats_mode=diff`, palette]);
  await stage.sh("ffmpeg", ["-loglevel", "error", "-y", "-i", film, "-i", palette, "-lavfi",
    `${frames}[x];[x][1:v]paletteuse=dither=none:diff_mode=rectangle`, raw]);
  // As little loss as the size allows: it shows first around the letters.
  for (const lossy of [0, 30, 60, 90]) {
    await stage.sh("gifsicle", ["-O3", ...(lossy ? [`--lossy=${lossy}`] : []), raw, "-o", file]);
    if (statSync(file).size <= LIMIT) return;
  }
  console.warn(`${file} is larger than ${LIMIT} bytes`);
}
