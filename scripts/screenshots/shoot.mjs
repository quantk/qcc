// Takes the pictures of docs/images/: see README.md next to this file.
//
//   node shoot.mjs [all | gif | FRAME...]
//
// The stand-in agent (agent/) plays its scenes in a sandbox, the daemon and the app are
// real, and so is what the scenes do: commands, edits, commits, worktrees, child
// threads, terminals and pages.
import { join } from "node:path";

import { App } from "./lib/app.mjs";
import { story } from "./lib/frames.mjs";
import { gif } from "./lib/gif.mjs";
import { phone } from "./lib/phone.mjs";
import { PROJECT, REPO, Stage } from "./lib/stage.mjs";

const IMAGES = process.env.QCC_SHOTS_OUT || join(REPO, "docs/images");
/** 1280×800 CSS pixels, at a density that keeps text sharp when a picture is zoomed into. */
const GALLERY = { width: 1920, height: 1200, scale: 1.5 };
/** The same window at the size of the recording. */
const FILM = { width: 1440, height: 900, scale: 1.125 };

/** In the order the story reaches them. */
const FRAMES = ["agents", "orchestration", "timeline", "changes", "browser", "terminal", "mcp", "skills", "remote"];

const asked = process.argv.slice(2);
const wanted = !asked.length || asked.includes("all") ? [...FRAMES, "gif"] : asked;
const unknown = wanted.filter((name) => name !== "gif" && !FRAMES.includes(name));
if (unknown.length) {
  console.error(`no such picture: ${unknown.join(", ")}\nusage: shoot.sh [all | gif | ${FRAMES.join(" | ")}]...`);
  process.exit(2);
}

let stage;
const stop = async (code) => {
  const closing = stage;
  stage = null;
  await closing?.close();
  process.exit(code);
};
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) process.on(signal, () => void stop(1));

/** A sandbox with the daemon and the demo project, and the app on a display of its own. */
async function withApp(screen, work) {
  stage = await Stage.open();
  try {
    await stage.startDaemon("--web-dir", join(REPO, "apps/desktop/dist"));
    await stage.qcc("project", "create", "invoicer", "--folder", PROJECT);
    await stage.qcc("desktop", "set", "sidebar-width", "300");
    const app = await App.start(stage, screen);
    try {
      // The window hears of servers added under it, once it has loaded the project.
      await app.page.waitText("invoicer");
      await stage.qcc("mcp", "add", "docs", "--url", "https://docs.example.com/mcp");
      await stage.qcc("mcp", "add", "postgres", "--env", "DATABASE_URL=postgres://localhost/invoicer", "--", "npx", "-y", "@example/postgres-mcp");
      await stage.qcc("mcp", "add", "sentry", "--url", "https://mcp.sentry.example/mcp", "--header", "Authorization=Bearer ${SENTRY_TOKEN}");
      await stage.qcc("mcp", "add", "jira", "--url", "https://jira.example.com/mcp");
      await stage.qcc("mcp", "disable", "jira");
      await work(app);
    } finally {
      await app.close();
    }
  } finally {
    await stage.close();
    stage = null;
  }
}

const took = (file) => console.log(`took ${file}`);

try {
  const frames = wanted.filter((name) => name !== "gif");
  if (frames.length) {
    const last = Math.max(...frames.map((name) => FRAMES.indexOf(name)));
    await withApp(GALLERY, async (app) => {
      for (const [name, scene] of story(stage, app).slice(0, last + 1)) {
        const file = join(IMAGES, `${name}.png`);
        const take = frames.includes(name);
        if (name === "remote") {
          if (take) await phone(stage, file);
        } else {
          await scene(take ? () => app.shot(file) : null);
        }
        if (take) took(file);
      }
    });
  }
  if (wanted.includes("gif")) {
    await withApp(FILM, async (app) => {
      const file = join(IMAGES, "demo.gif");
      await gif(stage, app, file);
      took(file);
    });
  }
} catch (error) {
  console.error(error);
  if (stage) console.error("the logs are in the sandbox; set QCC_SHOTS_KEEP=1 to keep it");
  await stop(1);
}
