import { backend } from "../../api/backend";

/** Opens a web address in the system browser, never in the app. */
export function openExternal(href: string): void {
  // A refusal (a scope the capability does not grant, no browser) must not pass silently.
  if (backend) backend.openUrl(href).catch((error) => console.error(`cannot open ${href}:`, error));
  else window.open(href, "_blank", "noopener,noreferrer");
}
