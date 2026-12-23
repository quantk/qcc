import { openUrl } from "@tauri-apps/plugin-opener";

import { native } from "../../api/platform";

/** Opens a web address in the system browser, never in the app. */
export function openExternal(href: string): void {
  // A refusal (a scope the capability does not grant, no browser) must not pass silently.
  if (native) openUrl(href).catch((error) => console.error(`cannot open ${href}:`, error));
  else window.open(href, "_blank", "noopener,noreferrer");
}
