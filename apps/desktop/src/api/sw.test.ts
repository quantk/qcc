// The service worker is plain JavaScript in `public/`: it is run here as the browser would.

import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

import { beforeEach, expect, it, vi } from "vitest";

const source = readFileSync(new URL("../../public/sw.js", import.meta.url), "utf8");

type Page = { visibilityState: string; focus: () => Promise<Page>; postMessage: (message: unknown) => void };

let handlers: Map<string, (event: unknown) => void>;
let pages: Page[];
let shown: [string, NotificationOptions & { renotify?: boolean }][];
let opened: string[];
let sent: string[];
let saved: unknown;
const subscribe = vi.fn(async () => replaced);

const replaced = { toJSON: () => ({ endpoint: "https://push.example/new", keys: { p256dh: "p", auth: "a" } }) };

/** The gateway: takes the token, then answers the one request. */
class Socket {
  onopen = () => {};
  onclose = () => {};
  onmessage = (_: { data: string }) => {};
  constructor(readonly url: string) {
    queueMicrotask(() => this.onopen());
  }
  send(text: string) {
    sent.push(text);
    const message = JSON.parse(text) as { auth?: string; id?: number };
    const reply = message.auth ? { auth: "ok" } : { jsonrpc: "2.0", id: message.id, result: {} };
    queueMicrotask(() => this.onmessage({ data: JSON.stringify(reply) }));
  }
  close() {
    this.onclose();
  }
}

async function fire(type: string, event: object) {
  let work: Promise<unknown> = Promise.resolve();
  handlers.get(type)!({ ...event, waitUntil: (promise: Promise<unknown>) => (work = promise) });
  await work;
}

function page(visibilityState: string) {
  const messages: unknown[] = [];
  const self: Page = { visibilityState, focus: async () => self, postMessage: (message) => messages.push(message) };
  pages.push(self);
  return messages;
}

const click = (thread: string | null) => fire("notificationclick", { notification: { close: () => {}, data: { thread } } });

beforeEach(() => {
  handlers = new Map();
  [pages, shown, opened, sent] = [[], [], [], []];
  saved = { token: "token", key: "KEY" };
  subscribe.mockClear();
  const self = {
    location: { origin: "https://qcc.example" },
    addEventListener: (type: string, handler: (event: unknown) => void) => handlers.set(type, handler),
    skipWaiting: async () => {},
    clients: { claim: async () => {}, matchAll: async () => pages, openWindow: async (url: string) => opened.push(url) },
    registration: {
      showNotification: async (title: string, options: NotificationOptions) => void shown.push([title, options]),
      pushManager: { getSubscription: async () => null, subscribe },
    },
  };
  const caches = { open: async () => ({ match: async () => (saved ? { json: async () => saved } : undefined) }) };
  runInNewContext(source, { self, caches, WebSocket: Socket, setTimeout, clearTimeout, encodeURIComponent });
});

it("has no hand in what the page loads", () => {
  expect(handlers.has("fetch")).toBe(false);
});

it("shows what it is pushed, a thread's newer one in place of its older", async () => {
  await fire("push", { data: { json: () => ({ title: "Fix it", body: "Finished: done", thread: "thr_1" }) } });
  expect(shown[0]![0]).toBe("Fix it");
  expect(shown[0]![1]).toMatchObject({ body: "Finished: done", tag: "thr_1", renotify: true, data: { thread: "thr_1" } });
  // A tag is required with `renotify`, so neither is there without a thread.
  await fire("push", { data: { json: () => ({ title: "News", body: "" }) } });
  expect(shown[1]![1]).not.toHaveProperty("renotify");
  await fire("push", { data: null });
  expect(shown[2]![0]).toBe("qcc");
});

it("goes to the page the user sees, else to any, else opens one", async () => {
  await click("thr_1");
  await click(null);
  expect(opened).toEqual(["/#thread=thr_1", "/"]);
  const hidden = page("hidden");
  await click("thr_1");
  const visible = page("visible");
  await click("thr_2");
  expect(hidden).toEqual([{ type: "open-thread", thread: "thr_1" }]);
  expect(visible).toEqual([{ type: "open-thread", thread: "thr_2" }]);
  expect(opened).toHaveLength(2);
});

it("opens a page when the one there cannot be focused", async () => {
  page("hidden");
  pages[0]!.focus = async () => {
    throw new Error("gone");
  };
  await click("thr_1");
  expect(opened).toEqual(["/#thread=thr_1"]);
});

it("tells the daemon of the browser's new subscription, or makes one", async () => {
  await fire("pushsubscriptionchange", { newSubscription: replaced });
  expect(subscribe).not.toHaveBeenCalled();
  expect(sent.map((text) => JSON.parse(text))).toEqual([
    { auth: "token" },
    { jsonrpc: "2.0", id: 1, method: "push.subscribe", params: { endpoint: "https://push.example/new", p256dh: "p", auth: "a" } },
  ]);
  await fire("pushsubscriptionchange", {});
  expect(subscribe).toHaveBeenCalledWith({ userVisibleOnly: true, applicationServerKey: "KEY" });
  expect(sent).toHaveLength(4);
  saved = null;
  await fire("pushsubscriptionchange", {});
  expect(sent).toHaveLength(4);
});
