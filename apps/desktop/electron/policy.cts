// What the window and the pages in it may do.

import { resolve, sep } from "node:path";

export const APP_SCHEME = "qcc-app";
export const APP_URL = `${APP_SCHEME}://app/index.html`;
export const PLUGIN_SCHEME = "qcc-plugin";

/** As `BUNDLE_CSP` in src-tauri/src/main.rs: only the plugin's own files, nothing from the network. */
export const BUNDLE_CSP = "default-src 'self' 'unsafe-inline' data: blob:; frame-src 'none'; form-action 'none'";

/** The Tauri window's policy, so there is one to keep, without the sources of Tauri's IPC. */
export function appCsp(tauriCsp: string): string {
  const kept = tauriCsp.replace(/ (ipc:|http:\/\/ipc\.localhost)(?=[ ;]|$)/g, "");
  return `${kept}; object-src 'none'; base-uri 'none'`;
}

export function isAppUrl(url: string): boolean {
  return url.startsWith(`${APP_SCHEME}://app/`);
}

/** What a frame inside the window may go to: plugins' views and previews written in place. */
export function mayFrameNavigate(url: string): boolean {
  return url.startsWith(`${PLUGIN_SCHEME}://`) || url.startsWith("about:");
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
