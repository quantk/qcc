// What the window and the pages in it may do.

import { resolve, sep } from "node:path";

export const APP_SCHEME = "qcc-app";
export const APP_URL = `${APP_SCHEME}://app/index.html`;
export const PLUGIN_SCHEME = "qcc-plugin";

/** Of a plugin's page: only the plugin's own files, nothing from the network. */
export const BUNDLE_CSP = "default-src 'self' 'unsafe-inline' data: blob:; frame-src 'none'; form-action 'none'";

/** Of the app's page. WebAssembly is for the tree-sitter grammars. */
export const APP_CSP = [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data: blob:",
  "connect-src 'self'",
  `frame-src ${PLUGIN_SCHEME}:`,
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
