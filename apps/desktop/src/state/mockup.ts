// Pages of ```html interactive blocks: their scripts run in a frame of their own origin
// (`public/mockup.html`), and all that comes back is what `readMockupMessage` lets through.

import { plain } from "./notes";
import { quotedOutput } from "./terminals";

/** `allow-same-origin` must never join it: the page would get the origin its shell is served from. */
export const MOCKUP_SANDBOX = "allow-scripts";

/** The first Chromium where `Connection-Allowlist` holds WebRTC and DNS lookups, which no CSP does. */
const CONTAINED_SINCE = 152;

/**
 * Whether scripts of a page may run here. `ask`: they would share a thread with the app, so an
 * endless loop would hang it, and the user decides. `never`: they could reach the network.
 */
export type MockupScripts = "auto" | "ask" | "never";

export function mockupScripts(desktop: boolean, userAgent: string): MockupScripts {
  if (desktop) return "auto";
  const version = Number(/\bChrome\/(\d+)/.exec(userAgent)?.[1] ?? 0);
  if (version < CONTAINED_SINCE) return "never";
  // Chrome on a phone keeps frames in the page's process when memory is short.
  return /\b(Android|Mobile)\b/.test(userAgent) ? "ask" : "auto";
}

let frames = 0;

/** In the window each frame has a host, and so a process, of its own. */
export function mockupAddress(desktop: boolean): string {
  return desktop ? `qcc-mockup://m${++frames}/` : "/mockup.html";
}

export type MockupValue = string | number | boolean;
export type MockupValues = Readonly<Record<string, MockupValue>>;

const MAX_VALUES = 40;
const MAX_NAME = 60;
const MAX_TEXT = 500;

function isValue(value: unknown): value is MockupValue {
  if (typeof value === "string") return value.length <= MAX_TEXT;
  return typeof value === "boolean" || (typeof value === "number" && Number.isFinite(value));
}

function readValues(data: unknown): MockupValues | null {
  if (typeof data !== "object" || data === null || Array.isArray(data)) return null;
  const entries = Object.entries(data);
  if (entries.length === 0 || entries.length > MAX_VALUES) return null;
  const fits = entries.every(([name, value]) => plain(name, MAX_NAME) !== "" && name.length <= MAX_NAME && isValue(value));
  return fits ? Object.fromEntries(entries) : null;
}

export const MAX_PAGE_HEIGHT = 10_000;

/** `values` is null when what the page reported cannot be passed on: the last ones no longer hold. */
export type MockupMessage =
  | { kind: "ready" }
  | { kind: "escape" }
  | { kind: "height"; height: number }
  | { kind: "values"; values: MockupValues | null };

export function readMockupMessage(data: unknown): MockupMessage | null {
  if (typeof data !== "object" || data === null) return null;
  const { qcc, height, values } = data as Record<string, unknown>;
  if (qcc === "ready" || qcc === "escape") return { kind: qcc };
  if (qcc === "values") return { kind: "values", values: readValues(values) };
  if (qcc !== "height" || typeof height !== "number" || !(height >= 0)) return null;
  return { kind: "height", height: Math.min(Math.ceil(height), MAX_PAGE_HEIGHT) };
}

const FLOOD_WINDOW_MS = 1000;
/** A slider on a fast screen tells its value some 240 times a second. */
const FLOOD_MESSAGES = 1000;

/** Counts a page's messages: true once they come faster than any use of its controls. */
export function floodGuard(): (now: number) => boolean {
  let since = -Infinity;
  let count = 0;
  return (now) => {
    if (now - since > FLOOD_WINDOW_MS) {
      since = now;
      count = 0;
    }
    return ++count > FLOOD_MESSAGES;
  };
}

/** The values as the user sees them under the page and the agent gets them. */
export function valueLines(values: MockupValues): string[] {
  return Object.entries(values).map(([name, value]) => `${plain(name, MAX_NAME)}: ${plain(String(value), MAX_TEXT)}`);
}

/** The page's own title, which tells one mockup of a reply from another. */
export function mockupTitle(html: string): string {
  return plain(new DOMParser().parseFromString(html, "text/html").title, MAX_NAME);
}

export function valuesMessage(title: string, values: MockupValues): string {
  return quotedOutput(title === "" ? "Values from the mockup" : `Values from the mockup “${title}”`, valueLines(values).join("\n"));
}

/** As it is written to the frame: without a doctype it would be laid out by the rules of old pages. */
export function mockupPage(html: string): string {
  return /^\s*(<!--[\s\S]*?-->\s*)*<!doctype/i.test(html) ? html : `<!doctype html>${html}`;
}
