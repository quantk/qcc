// Asked by the backend: the webview's CSP keeps it off the network.

import { invoke } from "./invoke";

/** GitHub's answer for qcc's latest release, unread. Rejects when GitHub cannot be asked. */
export function latestRelease(): Promise<unknown> {
  return invoke("latest_release");
}
