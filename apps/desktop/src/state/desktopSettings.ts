// What the user chose for the app lives in the daemon (`desktop.get`, `desktop.set`), so the CLI
// and agents can change it and every window follows. Earlier versions kept it in this window's
// local storage: a value found there is moved to the daemon once, when the daemon has none, and
// then the key is dropped. A copy of the daemon's settings is cached locally only to draw the
// window as it was before the daemon answers, or while it is away.

import type { BlockScope, DesktopBlock, DesktopCatalog, DesktopSettings, DesktopSlot } from "../api/protocol.gen";
import { fits, parseLayout } from "./blocks";
import { SIDEBAR, SIDE_PANEL_WIDTH, clampWidth } from "./layout";
import { parseViewPrefs } from "./children";

export type DesktopKey = keyof DesktopSettings;

export const KEYS: readonly DesktopKey[] = [
  "layout",
  "sidebar_width",
  "side_panel_width",
  "zoom",
  "timeline_text",
  "vim_mode",
  "editor",
  "show_example_plugins",
  "show_ignored_files",
  "expand_steps",
  "delivery",
  "agents_archived",
  "agents_depth",
  "agents_sort",
];

/** A field that is absent, null or (for the layout) empty is the app's default. */
export function isUnset(settings: DesktopSettings, key: DesktopKey): boolean {
  const value = settings[key];
  if (value === undefined || value === null) return true;
  return key === "layout" && Object.keys(value as object).length === 0;
}

/** `null` or `undefined` in `patch` goes back to the default. */
export function withChanges(settings: DesktopSettings, patch: Partial<DesktopSettings>): DesktopSettings {
  const next: Record<string, unknown> = { ...settings };
  for (const [key, value] of Object.entries(patch)) {
    if (value === undefined || value === null) delete next[key];
    else next[key] = value;
  }
  for (const key of KEYS) if (isUnset(next as DesktopSettings, key)) delete next[key];
  return next as DesktopSettings;
}

export function sameValue(a: DesktopSettings, b: DesktopSettings, key: DesktopKey): boolean {
  if (isUnset(a, key) && isUnset(b, key)) return true;
  return JSON.stringify(a[key]) === JSON.stringify(b[key]);
}

/** The keys of local storage earlier versions kept these settings under. */
export const LEGACY = {
  layout: "qcc.block-layout",
  sidebarWidth: "qcc.sidebar-width",
  sidePanel: "qcc.side-panel",
  zoom: "qcc.zoom",
  timelineText: "qcc.timeline-text",
  editor: "qcc.editor",
  showExamples: "qcc.show-example-plugins",
  showIgnored: "qcc.files.showIgnored",
  delivery: "qcc.composer.delivery",
  agentsView: "qcc.agents-view",
} as const;

export type Storage = Pick<globalThis.Storage, "getItem" | "setItem" | "removeItem">;

function json(text: string | null): unknown {
  if (!text) return null;
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return null;
  }
}

function percent(text: string | null): number | null {
  const value = Number(text);
  if (!text || !Number.isFinite(value) || value <= 0) return null;
  const rounded = Math.round(value * 100);
  return rounded === 100 ? null : rounded;
}

/** The side panel's width in the versions that saved it though the user had not changed it. */
const OLD_PANEL_WIDTH = 300;

function width(value: unknown, bounds: { min: number; max: number; initial: number }): number | null {
  if (typeof value !== "number" || !Number.isFinite(value)) return null;
  return clampWidth(value, bounds);
}

/** What the old keys hold, as settings; values equal to the defaults are left out. */
export function readLegacy(storage: Pick<Storage, "getItem">): DesktopSettings {
  const get = (key: string) => {
    try {
      return storage.getItem(key);
    } catch {
      return null;
    }
  };
  const saved = json(get(LEGACY.sidePanel));
  const panel = saved && typeof saved === "object" ? (saved as Record<string, unknown>).width : null;
  const editor = get(LEGACY.editor)?.trim();
  const showExamples = get(LEGACY.showExamples);
  const showIgnored = json(get(LEGACY.showIgnored));
  const delivery = get(LEGACY.delivery);
  const agents = json(get(LEGACY.agentsView));
  const view = agents && typeof agents === "object" ? parseViewPrefs(agents) : null;
  return withChanges(
    {},
    {
      layout: parseLayout(json(get(LEGACY.layout))),
      sidebar_width: width(json(get(LEGACY.sidebarWidth)), SIDEBAR),
      side_panel_width: panel === OLD_PANEL_WIDTH ? null : width(panel, SIDE_PANEL_WIDTH),
      zoom: percent(get(LEGACY.zoom)),
      timeline_text: percent(get(LEGACY.timelineText)),
      editor: editor || null,
      show_example_plugins: showExamples === "1" ? true : null,
      show_ignored_files: showIgnored === true ? true : null,
      delivery: delivery === "steer" ? "steer" : null,
      agents_archived: view?.archived ? true : null,
      agents_depth: view && view.depth !== "all" ? view.depth : null,
      agents_sort: view && view.sort !== "started" ? view.sort : null,
    },
  );
}

/** Once the daemon has the settings, the old keys are let go. The side panel's key keeps what
 *  is not a setting: whether it is open. */
export function dropLegacy(storage: Storage): void {
  try {
    const panel = json(storage.getItem(LEGACY.sidePanel));
    for (const key of Object.values(LEGACY)) if (key !== LEGACY.sidePanel) storage.removeItem(key);
    if (panel && typeof panel === "object" && "width" in panel) {
      const { width: _, ...rest } = panel as Record<string, unknown>;
      storage.setItem(LEGACY.sidePanel, JSON.stringify(rest));
    }
  } catch {
    // Left for the next start.
  }
}

/**
 * What the window shows once the daemon answered, and whether the daemon must be told. A
 * change made here while the daemon was away (`pending`) wins over the daemon's value; a
 * setting the daemon lacks takes the old local value.
 */
export function reconcile(
  daemon: DesktopSettings,
  local: DesktopSettings,
  pending: ReadonlySet<DesktopKey>,
  legacy: DesktopSettings,
): { settings: DesktopSettings; push: boolean } {
  const patch: Partial<Record<DesktopKey, unknown>> = {};
  for (const key of KEYS) {
    if (pending.has(key)) patch[key] = local[key] ?? null;
    else if (isUnset(daemon, key) && !isUnset(legacy, key)) patch[key] = legacy[key];
  }
  const settings = withChanges(daemon, patch as Partial<DesktopSettings>);
  return { settings, push: KEYS.some((key) => !sameValue(settings, daemon, key)) };
}

const CACHE = "qcc.desktop-settings";

export type Cached = { settings: DesktopSettings; pending: DesktopKey[] };

export function readCache(storage: Pick<Storage, "getItem">): Cached {
  let saved: unknown = null;
  try {
    saved = json(storage.getItem(CACHE));
  } catch {
    // Nothing cached.
  }
  if (!saved || typeof saved !== "object") return { settings: {}, pending: [] };
  const { settings, pending } = saved as Record<string, unknown>;
  return {
    settings: settings && typeof settings === "object" ? (settings as DesktopSettings) : {},
    pending: Array.isArray(pending) ? pending.filter((key): key is DesktopKey => KEYS.includes(key as DesktopKey)) : [],
  };
}

export function saveCache(storage: Pick<Storage, "setItem">, cached: Cached): void {
  try {
    storage.setItem(CACHE, JSON.stringify(cached));
  } catch {
    // Drawn with the defaults until the daemon answers.
  }
}

/** Places the app would ignore anyway (a thread's block in an app slot), which the daemon
 *  refuses. */
export function fittingLayout(layout: NonNullable<DesktopSettings["layout"]>, catalog: DesktopCatalog): NonNullable<DesktopSettings["layout"]> {
  const kept: NonNullable<DesktopSettings["layout"]> = {};
  for (const [id, placement] of Object.entries(layout)) {
    const block = catalog.blocks.find((candidate) => candidate.id === id);
    if (block && placement.slot !== null && !fits(block.scope, placement.slot)) continue;
    kept[id] = placement;
  }
  return kept;
}

/** The blocks as the daemon's catalog lists them, for the CLI. */
export type CatalogBlock = {
  id: string;
  title: string;
  scope: BlockScope;
  placement: { slot: DesktopSlot | null; order: number };
  hint?: string;
};

export function catalogOf(blocks: readonly CatalogBlock[]): DesktopCatalog {
  const entries: DesktopBlock[] = blocks.map((block) => {
    const entry: DesktopBlock = { id: block.id, title: block.title, scope: block.scope, placement: { ...block.placement } };
    if (block.hint) entry.hint = block.hint;
    // Plugins' blocks are named `<plugin>/<view>`.
    const slash = block.id.indexOf("/");
    if (slash > 0) entry.plugin = block.id.slice(0, slash);
    return entry;
  });
  entries.sort((a, b) => a.id.localeCompare(b.id));
  return { blocks: entries };
}
