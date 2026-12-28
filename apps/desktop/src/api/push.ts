// Web Push in a browser: the service worker (`public/sw.js`), the browser's subscription and
// the daemon's copy of it. That notifications are on is remembered here, as each of the two
// may lose the subscription: the browser replaces it, a push service ends it.

import { type PushSurroundings, base64Url, isIos, threadInMessage } from "../state/push";
import { readText, saveText } from "../util/storage";
import type { ThreadId } from "./protocol.gen";
import type { WebSocketApi } from "./web";

const WANTED_KEY = "qcc.push";
/** As in `public/sw.js`. */
const CACHE = "qcc-push";
const STATE = "/push-state";

export function pushSurroundings(): PushSurroundings {
  const capable = "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;
  return {
    secure: window.isSecureContext,
    ios: isIos(navigator),
    installed: matchMedia("(display-mode: standalone)").matches,
    capable,
    permission: capable ? Notification.permission : "default",
  };
}

export function pushWanted(): boolean {
  return readText(WANTED_KEY) === "on";
}

/** Call it from a press: browsers ask for the permission only then. They stay off if the user refuses. */
export async function turnPushOn(api: WebSocketApi): Promise<void> {
  if ((await Notification.requestPermission()) !== "granted") return;
  saveText(WANTED_KEY, "on");
  try {
    await syncPush(api);
  } catch (error) {
    saveText(WANTED_KEY, "");
    throw error;
  }
}

export async function turnPushOff(api: WebSocketApi): Promise<void> {
  saveText(WANTED_KEY, "");
  if (!pushSurroundings().capable) return;
  await alone(async () => {
    await caches.delete(CACHE);
    const registration = await navigator.serviceWorker.getRegistration();
    await (await registration?.pushManager.getSubscription())?.unsubscribe();
    // One the daemon does not hear of now it drops when the push service refuses the next push.
    if (api.connected) await api.call("push.unsubscribe", {});
  });
}

/** Makes the browser's subscription and the daemon's the same, if notifications are on. */
export async function syncPush(api: WebSocketApi): Promise<void> {
  const { capable, permission } = pushSurroundings();
  if (!pushWanted() || !capable || permission !== "granted") return;
  await alone(async () => {
    await navigator.serviceWorker.register("/sw.js", { updateViaCache: "none" });
    const { pushManager } = await navigator.serviceWorker.ready;
    const { public_key: key, endpoint } = await api.call("push.status", {});
    let subscription = await pushManager.getSubscription();
    const madeWith = subscription?.options.applicationServerKey;
    // Without one at the daemon the browser's own may be the one its push service ended.
    if (subscription && (!endpoint || !madeWith || base64Url(madeWith) !== key)) {
      await subscription.unsubscribe();
      subscription = null;
    }
    subscription ??= await pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key });
    const { keys } = subscription.toJSON();
    if (subscription.endpoint !== endpoint) {
      await api.call("push.subscribe", {
        endpoint: subscription.endpoint,
        p256dh: keys?.p256dh ?? "",
        auth: keys?.auth ?? "",
      });
    }
    const state = new Response(JSON.stringify({ token: api.deviceToken, key }));
    await (await caches.open(CACHE)).put(STATE, state);
  });
}

/** Two tabs at once would end each other's subscriptions. */
function alone(step: () => Promise<void>): Promise<void> {
  return navigator.locks.request("qcc.push", step);
}

/** A thread the user has seen needs no notification any more. */
export async function closeNotifications(thread: ThreadId): Promise<void> {
  if (!pushSurroundings().capable) return;
  const registration = await navigator.serviceWorker.getRegistration();
  for (const notification of (await registration?.getNotifications({ tag: thread })) ?? []) notification.close();
}

/** Returns a function that stops it. */
export function onPushClicked(handler: (thread: ThreadId) => void): () => void {
  const worker = "serviceWorker" in navigator ? navigator.serviceWorker : null;
  const onMessage = (event: MessageEvent<unknown>) => {
    const thread = threadInMessage(event.data);
    if (thread) handler(thread);
  };
  worker?.addEventListener("message", onMessage);
  return () => worker?.removeEventListener("message", onMessage);
}
