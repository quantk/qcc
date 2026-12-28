// What the pictures and the recording share: the threads of the story and the moves of
// the window.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { PROJECT, ROOT, sleep, until } from "./stage.mjs";

const LEAD = `Prepare release 1.4

Left to do: some totals are a cent off, we need a CSV export, and \`invoicer list\` should filter by due date. Give each to a child agent and tell me where things stand.`;

/** How fast the scripted agent goes: 1 is the pace of the recording. */
export function pace(value) {
  writeFileSync(join(ROOT, "pace"), String(value));
}

export async function threads(stage) {
  return JSON.parse(await stage.qcc("thread", "list", "--json")).threads;
}

export async function thread(stage, title) {
  return until(`the thread "${title}"`, async () => (await threads(stage)).find((t) => t.title.startsWith(title)));
}

export async function idle(stage, id) {
  await until(`${id} to be done`, async () => (await threads(stage)).find((t) => t.id === id)?.status === "idle");
}

export async function events(stage, id) {
  return JSON.parse(await stage.qcc("thread", "show", id, "--json")).events;
}

/** The request of the thread's that waits for an answer. */
export async function question(stage, id) {
  return until(`a question of ${id}`, async () => {
    const all = await events(stage, id);
    const resolved = new Set(all.filter((e) => e.type === "interaction/resolved").map((e) => e.interaction_id));
    return all.find((e) => e.type === "interaction/requested" && !resolved.has(e.interaction_id))?.interaction_id;
  });
}

export function spawn(stage, prompt, ...options) {
  return stage.qcc("thread", "spawn", "--provider", "claude-code", "--cwd", PROJECT, ...options, "--prompt", prompt);
}

export const spawnLead = (stage) => spawn(stage, LEAD, "--model", "opus");

export async function select(app, title) {
  await app.click({ css: ".thread-row", text: title, partial: true });
  await sleep(500);
}

const SHOW_PANEL = { label: "Show the side panel (Ctrl+B)" };
const HIDE_PANEL = { label: "Hide the side panel (Ctrl+B)" };

export async function panel(app, open, options) {
  const button = open ? SHOW_PANEL : HIDE_PANEL;
  if (await app.page.find(button)) await app.click(button, options);
}

export async function openInPanel(app, name) {
  await panel(app, true);
  await app.click({ label: "Open in the side panel" });
  await app.click({ css: "[role=menuitem]", text: name, partial: true });
}
