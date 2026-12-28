// The service worker of the app in a browser: it shows what the daemon pushes while no page
// is open. It has no `fetch` handler and keeps nothing of the app, so a page is always the one
// the daemon serves now. Plain JavaScript, as it is served as it is: the build does not see it.

/** What `src/api/push.ts` leaves for the time no page is open: `{ token, key }`. */
const CACHE = "qcc-push";
const STATE = "/push-state";
const ANSWER_WITHIN_MS = 20_000;

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => event.waitUntil(self.clients.claim()));

self.addEventListener("push", (event) => {
  let message = {};
  try {
    message = event.data?.json() ?? {};
  } catch {
    // Browsers take away the permission of a site that shows nothing for a push.
  }
  event.waitUntil(show(message));
});

function show({ title, body, thread }) {
  return self.registration.showNotification(title || "qcc", {
    body: body ?? "",
    icon: "/icon-192.png",
    badge: "/badge-96.png",
    timestamp: Date.now(),
    data: { thread: thread ?? null },
    // Takes the place of the thread's earlier one, and is heard like a new one.
    ...(thread && { tag: thread, renotify: true }),
  });
}

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(open(event.notification.data?.thread ?? null));
});

async function open(thread) {
  const pages = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  const page = pages.find((each) => each.visibilityState === "visible") ?? pages[0];
  if (page) {
    try {
      const focused = await page.focus();
      if (thread) focused.postMessage({ type: "open-thread", thread });
      return;
    } catch {
      // The page is on its way out.
    }
  }
  await self.clients.openWindow(thread ? `/#thread=${encodeURIComponent(thread)}` : "/");
}

self.addEventListener("pushsubscriptionchange", (event) => {
  event.waitUntil(renew(event.newSubscription ?? null));
});

/** The browser replaced the subscription, or ended it: the daemon has to hear of the new one. */
async function renew(given) {
  const saved = await (await (await caches.open(CACHE)).match(STATE))?.json();
  if (!saved) return;
  const manager = self.registration.pushManager;
  const subscription =
    given ??
    (await manager.getSubscription()) ??
    (await manager.subscribe({ userVisibleOnly: true, applicationServerKey: saved.key }));
  await tell(saved.token, subscription.toJSON());
}

/** One request over the gateway's WebSocket, as `src/api/web.ts` makes them. */
function tell(token, { endpoint, keys }) {
  return new Promise((resolve, reject) => {
    const socket = new WebSocket(`${self.location.origin.replace(/^http/, "ws")}/ws`);
    const timer = setTimeout(() => socket.close(), ANSWER_WITHIN_MS);
    socket.onopen = () => socket.send(JSON.stringify({ auth: token }));
    socket.onmessage = (event) => {
      const answer = JSON.parse(event.data);
      if (answer.auth === "ok") {
        const params = { endpoint, p256dh: keys.p256dh, auth: keys.auth };
        socket.send(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "push.subscribe", params }));
      } else if (answer.id === 1) {
        if (answer.error) reject(new Error(answer.error.message));
        else resolve();
        socket.close();
      }
    };
    socket.onclose = () => {
      clearTimeout(timer);
      reject(new Error("the daemon did not take the new subscription"));
    };
  });
}
