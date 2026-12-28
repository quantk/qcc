// Whether this browser can be sent notifications (Web Push), and what to say when it cannot.

import type { ThreadId } from "../api/protocol.gen";

export type PushSurroundings = {
  /** HTTPS, or this computer itself. */
  secure: boolean;
  /** An iPhone or an iPad: every browser there is Safari's engine. */
  ios: boolean;
  /** Opened from the home screen. */
  installed: boolean;
  /** The browser has service workers, push and notifications. */
  capable: boolean;
  permission: NotificationPermission;
};

/** Null: nothing is in the way but the user's word. */
export function pushObstacle({ secure, ios, installed, capable, permission }: PushSurroundings): string | null {
  if (!secure) {
    return "Notifications need HTTPS, and this page came over plain HTTP. Put a reverse proxy with HTTPS in front of qcc and open the app at its address.";
  }
  if (!capable && ios && !installed) {
    return "On an iPhone or iPad only an app on the Home Screen gets notifications: tap Share, then Add to Home Screen, and open qcc from there.";
  }
  if (!capable) return "This browser cannot receive notifications. Try another one, such as Chrome, Firefox or Edge.";
  if (permission === "denied") {
    return "Notifications from this site are blocked. Allow them in the browser's settings for this site, then come back here.";
  }
  return null;
}

/** An iPad says that it is a Mac; no Mac has a touch screen. */
export function isIos({ userAgent, maxTouchPoints }: Pick<Navigator, "userAgent" | "maxTouchPoints">): boolean {
  return /iPhone|iPad|iPod/.test(userAgent) || (userAgent.includes("Macintosh") && maxTouchPoints > 1);
}

/** The thread in the address a notification opens the app at (`public/sw.js`). */
export function threadInHash(hash: string): ThreadId | null {
  return /^#thread=([A-Za-z0-9_-]+)$/.exec(hash)?.[1] ?? null;
}

/** What the service worker tells a page that was already open. */
export function threadInMessage(data: unknown): ThreadId | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, thread } = data as { type?: unknown; thread?: unknown };
  return type === "open-thread" && typeof thread === "string" ? thread : null;
}

/** As the daemon writes its key: unpadded base64url. */
export function base64Url(bytes: ArrayBuffer): string {
  const binary = Array.from(new Uint8Array(bytes), (byte) => String.fromCharCode(byte)).join("");
  return btoa(binary).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}
