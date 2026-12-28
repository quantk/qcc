import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { syncPush, turnPushOff, turnPushOn } from "./push";
import type { WebSocketApi } from "./web";

const KEY = "BAEC";
const keyBytes = new Uint8Array([4, 1, 2]).buffer;

type Subscription = { endpoint: string; options: { applicationServerKey: ArrayBuffer }; toJSON: () => unknown; unsubscribe: () => Promise<boolean> };

let browser: Subscription | null;
let daemon: string | undefined;
let made: number;
let answer: NotificationPermission;
let kept: Map<string, string>;
let refuse: Error | null;

function subscription(endpoint: string, key: ArrayBuffer = keyBytes): Subscription {
  return {
    endpoint,
    options: { applicationServerKey: key },
    toJSON: () => ({ endpoint, keys: { p256dh: "p", auth: "a" } }),
    unsubscribe: async () => ((browser = null), true),
  };
}

const api = {
  connected: true,
  deviceToken: "token",
  call: vi.fn(async (method: string, params: { endpoint?: string }) => {
    if (method === "push.subscribe") daemon = params.endpoint;
    if (method === "push.unsubscribe") daemon = undefined;
    return { public_key: KEY, endpoint: daemon };
  }),
} as unknown as WebSocketApi;

beforeEach(() => {
  browser = null;
  daemon = undefined;
  made = 0;
  answer = "granted";
  refuse = null;
  kept = new Map();
  const stored = new Map<string, string>();
  const pushManager = {
    getSubscription: async () => browser,
    subscribe: async () => {
      if (refuse) throw refuse;
      return (browser = subscription(`https://push.example/${++made}`));
    },
  };
  const registration = { pushManager };
  const notification = { permission: "default", requestPermission: async () => (notification.permission = answer) };
  const cache = { put: async (path: string, response: Response) => void kept.set(path, await response.text()) };
  vi.stubGlobal("localStorage", { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value) });
  vi.stubGlobal("window", { isSecureContext: true, PushManager: {}, Notification: {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  vi.stubGlobal("Notification", notification);
  vi.stubGlobal("caches", { open: async () => cache, delete: async () => kept.delete("/push-state") });
  vi.stubGlobal("navigator", {
    userAgent: "",
    maxTouchPoints: 0,
    locks: { request: (_: string, step: () => Promise<void>) => step() },
    serviceWorker: { register: async () => registration, ready: Promise.resolve(registration), getRegistration: async () => registration },
  });
});

afterEach(() => vi.unstubAllGlobals());

it("subscribes, tells the daemon and leaves the worker what it needs", async () => {
  await turnPushOn(api);
  expect(daemon).toBe("https://push.example/1");
  expect(JSON.parse(kept.get("/push-state")!)).toEqual({ token: "token", key: KEY });
  await syncPush(api);
  expect(made).toBe(1);
});

it("does nothing until it is turned on, nor when the user refuses", async () => {
  await syncPush(api);
  answer = "denied";
  await turnPushOn(api);
  await syncPush(api);
  expect(made).toBe(0);
});

it("follows a subscription the browser replaced", async () => {
  await turnPushOn(api);
  browser = subscription("https://push.example/replaced");
  await syncPush(api);
  expect(daemon).toBe("https://push.example/replaced");
});

it("subscribes afresh when the push service ended it or the daemon has another key", async () => {
  await turnPushOn(api);
  daemon = undefined;
  await syncPush(api);
  expect(daemon).toBe("https://push.example/2");
  browser = subscription(daemon!, new Uint8Array([4, 9, 9]).buffer);
  await syncPush(api);
  expect(daemon).toBe("https://push.example/3");
});

it("ends both sides when it is turned off", async () => {
  await turnPushOn(api);
  await turnPushOff(api);
  expect([browser, daemon, kept.size]).toEqual([null, undefined, 0]);
  await syncPush(api);
  expect(made).toBe(1);
});

it("stays off when the browser cannot subscribe", async () => {
  refuse = new Error("push service error");
  await expect(turnPushOn(api)).rejects.toThrow("push service error");
  refuse = null;
  await syncPush(api);
  expect(made).toBe(0);
});
