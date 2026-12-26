// Completes `electron/dist`, where tsc has put the main process, into an app Electron can run:
// its package.json with the product's version, and its icon. The frontend is added by
// `package.mjs`; in development it comes from Vite.
import { copyFileSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const ELECTRON = join(import.meta.dirname, "..");
export const STAGE = join(ELECTRON, "dist");

/** The one version of the product is the workspace's, in Cargo.toml. */
export function productVersion() {
  const cargo = readFileSync(join(ELECTRON, "../../../Cargo.toml"), "utf8");
  const version = /^\[workspace\.package\]\s*^version = "([^"]+)"/m.exec(cargo)?.[1];
  if (!version) throw new Error("Cargo.toml names no version of the workspace");
  return version;
}

const manifest = JSON.parse(readFileSync(join(ELECTRON, "package.json"), "utf8"));
writeFileSync(join(STAGE, "package.json"), JSON.stringify({ ...manifest, version: productVersion() }, null, 2));
copyFileSync(join(ELECTRON, "icons/128x128@2x.png"), join(STAGE, "icon.png"));
