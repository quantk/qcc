// Shown by the backend: the webview's own notifications do not reach the desktop.

import { invoke, subscribe } from "./invoke";
import type { ThreadId } from "./protocol.gen";

/** A click on it, where the system reports clicks, opens `thread`. */
export function showNotification(title: string, body: string, thread: ThreadId | null): Promise<void> {
  return invoke("show_notification", { title, body, thread });
}

/** Returns a function that stops it. */
export function onNotificationClicked(handler: (thread: ThreadId) => void): () => void {
  return subscribe<ThreadId>("notification-clicked", handler);
}
