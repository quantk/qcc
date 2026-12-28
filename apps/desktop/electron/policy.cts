// What the window and the pages in it may do.

import { createHash } from "node:crypto";
import { resolve, sep } from "node:path";

import type { WebPreferences } from "electron";

export const APP_SCHEME = "qcc-app";
export const APP_URL = `${APP_SCHEME}://app/index.html`;
export const PLUGIN_SCHEME = "qcc-plugin";
export const MOCKUP_SCHEME = "qcc-mockup";
/** Videos and sounds of threads (`media.cts`). */
export const MEDIA_SCHEME = "qcc-media";

/** Of a plugin's page: only the plugin's own files, nothing from the network. */
export const BUNDLE_CSP = "default-src 'self' 'unsafe-inline' data: blob:; frame-src 'none'; form-action 'none'";

/**
 * Of a mockup's page, whose scripts an agent wrote: they run, in an origin that is nobody's, and
 * reach nothing. The remote gateway has the same (`MOCKUP_CSP` in `gateway.rs`, where a test
 * compares the two).
 */
export const MOCKUP_CSP = [
  "default-src 'none'",
  "script-src 'unsafe-inline'",
  "style-src 'unsafe-inline'",
  "img-src data:",
  "font-src data:",
  "media-src data:",
  "form-action 'none'",
  "base-uri 'none'",
  "sandbox allow-scripts",
  `frame-ancestors ${APP_SCHEME}:`,
].join("; ");

/**
 * Of the window's own session, which needs no network. A content security policy says nothing of
 * WebRTC; behind a proxy that is not there, and with `WEBRTC_POLICY`, it reaches nothing either.
 */
export function noNetwork(devUrl?: string): { mode: "fixed_servers"; proxyRules: string; proxyBypassRules: string } {
  const dev = devUrl ? `;${new URL(devUrl).host}` : "";
  return { mode: "fixed_servers", proxyRules: "127.0.0.1:0", proxyBypassRules: `<-loopback>${dev}` };
}
export const WEBRTC_POLICY = "disable_non_proxied_udp";

/** Of the app's page. WebAssembly is for the tree-sitter grammars. */
export const APP_CSP = [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data: blob:",
  `media-src 'self' ${MEDIA_SCHEME}:`,
  "connect-src 'self'",
  `frame-src ${PLUGIN_SCHEME}: ${MOCKUP_SCHEME}:`,
  "object-src 'none'",
  "base-uri 'none'",
].join("; ");

/** The same for Vite's dev server, which puts scripts into the page and pushes changes to it. */
export function devCsp(devUrl: string): string {
  const { host } = new URL(devUrl);
  return APP_CSP.replace("script-src 'self'", "script-src 'self' 'unsafe-inline'").replace(
    "connect-src 'self'",
    `connect-src 'self' ws://${host}`,
  );
}

export function isAppUrl(url: string): boolean {
  return url.startsWith(`${APP_SCHEME}://app/`);
}

/**
 * What a frame inside the window may go to: plugins' views, mockups and previews written in place.
 * `from` is what it shows; a mockup's page has no business at a plugin's.
 */
export function mayFrameNavigate(url: string, from = ""): boolean {
  if (url.startsWith(`${MOCKUP_SCHEME}://`) || url.startsWith("about:")) return true;
  return url.startsWith(`${PLUGIN_SCHEME}://`) && !from.startsWith(`${MOCKUP_SCHEME}://`);
}

export function isExternalUrl(url: string): boolean {
  return /^(https?|mailto|tel):/i.test(url);
}

/** The file of the built frontend a URL names; null for one outside it. */
export function bundleFile(root: string, url: string): string | null {
  let path: string;
  try {
    path = decodeURIComponent(new URL(url).pathname);
  } catch {
    return null;
  }
  const file = resolve(root, `.${path === "/" ? "/index.html" : path}`);
  return file.startsWith(resolve(root) + sep) ? file : null;
}

// The pages of the in-app browser. They are strangers to the app: whatever they are, they get a
// session of their own, no script of ours and no way to it.

const BROWSER_PARTITION = "persist:qcc-browser-";

/**
 * Where a jar of cookies is kept (`cookieJar` in `shared.mts`). Cookies do not tell ports of
 * localhost apart, so every project has one of its own. A project's name must go on giving the same
 * partition: the user's sign-ins are in it.
 */
export function browserPartition(jar: string): string {
  const name = /^[a-z0-9_]{1,64}$/.test(jar) ? jar : `x-${createHash("sha256").update(jar).digest("hex").slice(0, 32)}`;
  return BROWSER_PARTITION + name;
}

export function isBrowserPartition(partition: unknown): partition is string {
  return typeof partition === "string" && /^persist:qcc-browser-[a-z0-9_-]{1,64}$/.test(partition);
}

/** What the browser may show as its page. */
export function isPageUrl(url: string): boolean {
  if (url === "about:blank") return true;
  return /^https?:\/\//i.test(url) && URL.canParse(url);
}

/** Frames of a page may also be written in place, which gives them no more than the page has. */
export function mayGuestNavigate(url: string, mainFrame: boolean): boolean {
  return isPageUrl(url) || (!mainFrame && /^(about|blob|data):/i.test(url));
}

/** Electron grants a page everything unless told otherwise. */
export function mayGuestUse(permission: string): boolean {
  return permission === "clipboard-sanitized-write";
}

/**
 * Whatever the element asked for is dropped, so its attributes cannot loosen anything. Popups are
 * "allowed" only for the window's open handler to hear of them; it opens none.
 */
export function lockGuestPreferences(preferences: WebPreferences & { disablePopups?: boolean }, partition: string): void {
  for (const key of Object.keys(preferences)) delete (preferences as Record<string, unknown>)[key];
  Object.assign(preferences, {
    partition,
    sandbox: true,
    contextIsolation: true,
    nodeIntegration: false,
    nodeIntegrationInSubFrames: false,
    nodeIntegrationInWorker: false,
    webSecurity: true,
    allowRunningInsecureContent: false,
    experimentalFeatures: false,
    plugins: false,
    webviewTag: false,
    navigateOnDragDrop: false,
    spellcheck: false,
    safeDialogs: true,
    disableHtmlFullscreenWindowResize: true,
    devTools: true,
    disablePopups: false,
  });
}
