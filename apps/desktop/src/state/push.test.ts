import { describe, expect, it } from "vitest";

import { type PushSurroundings, base64Url, isIos, pushObstacle, threadInHash, threadInMessage } from "./push";

const fine: PushSurroundings = { secure: true, ios: false, installed: false, capable: true, permission: "default" };

describe("pushObstacle", () => {
  it("finds none where the user only has to agree", () => {
    expect(pushObstacle(fine)).toBeNull();
    expect(pushObstacle({ ...fine, permission: "granted" })).toBeNull();
    expect(pushObstacle({ ...fine, ios: true, installed: true })).toBeNull();
  });

  it("says why and what to do", () => {
    // Without HTTPS the browser hides all of it, on an iPhone too: that comes first.
    expect(pushObstacle({ ...fine, secure: false, capable: false, ios: true })).toContain("HTTPS");
    expect(pushObstacle({ ...fine, capable: false, ios: true })).toContain("Add to Home Screen");
    expect(pushObstacle({ ...fine, capable: false, ios: true, installed: true })).toContain("cannot receive");
    expect(pushObstacle({ ...fine, capable: false })).toContain("Try another one");
    expect(pushObstacle({ ...fine, permission: "denied" })).toContain("blocked");
  });
});

it("knows an iPad that says it is a Mac", () => {
  const mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Safari/605.1.15";
  expect(isIos({ userAgent: mac, maxTouchPoints: 5 })).toBe(true);
  expect(isIos({ userAgent: mac, maxTouchPoints: 0 })).toBe(false);
  expect(isIos({ userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_4 like Mac OS X)", maxTouchPoints: 5 })).toBe(true);
  expect(isIos({ userAgent: "Mozilla/5.0 (Linux; Android 10; K) Chrome/150.0.0.0 Mobile", maxTouchPoints: 5 })).toBe(false);
});

it("reads the thread of an address and of the service worker's message", () => {
  expect(threadInHash("#thread=thr_01a2")).toBe("thr_01a2");
  for (const other of ["", "#", "#thread=", "#pair=abc", "#thread=a/b", "#thread=a&x=1"]) expect(threadInHash(other)).toBeNull();
  expect(threadInMessage({ type: "open-thread", thread: "thr_1" })).toBe("thr_1");
  for (const other of [null, "open-thread", { type: "open-thread" }, { type: "x", thread: "thr_1" }]) {
    expect(threadInMessage(other)).toBeNull();
  }
});

it("writes bytes as the daemon writes its key", () => {
  expect(base64Url(new Uint8Array([0xfb, 0xff, 0xfe, 0x01]).buffer)).toBe("-__-AQ");
});
