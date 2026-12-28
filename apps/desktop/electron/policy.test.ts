import { describe, expect, it } from "vitest";

import {
  APP_CSP,
  browserPartition,
  bundleFile,
  devCsp,
  isAppUrl,
  isBrowserPartition,
  isExternalUrl,
  isPageUrl,
  lockGuestPreferences,
  mayFrameNavigate,
  mayGuestNavigate,
  mayGuestUse,
  MOCKUP_CSP,
  noNetwork,
} from "./policy.cjs";

describe("what the window may do", () => {
  it("lets the page load only its own files", () => {
    expect(APP_CSP).toContain("default-src 'self'; script-src 'self' 'wasm-unsafe-eval';");
    expect(APP_CSP).toContain("connect-src 'self'; frame-src qcc-plugin: qcc-mockup:; object-src 'none'; base-uri 'none'");
    expect(APP_CSP).not.toMatch(/script-src[^;]*unsafe-inline/);
  });

  it("adds only the dev server in development", () => {
    const csp = devCsp("http://localhost:1420");
    expect(csp).toContain("connect-src 'self' ws://localhost:1420;");
    expect(csp).toContain("script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'");
  });

  it("serves only the built frontend", () => {
    expect(bundleFile("/b", "qcc-app://app/")).toBe("/b/index.html");
    expect(bundleFile("/b", "qcc-app://app/assets/a%20b.js")).toBe("/b/assets/a b.js");
    expect(bundleFile("/b", "qcc-app://app/..%2F..%2Fetc/passwd")).toBeNull();
    expect(bundleFile("/b", "qcc-app://app/%E0%A4%A")).toBeNull();
  });

  it("tells the app's addresses from others", () => {
    expect(isAppUrl("qcc-app://app/index.html")).toBe(true);
    expect(isAppUrl("qcc-plugin://echo/index.html")).toBe(false);
    expect(mayFrameNavigate("qcc-plugin://echo/index.html")).toBe(true);
    expect(mayFrameNavigate("about:srcdoc")).toBe(true);
    expect(mayFrameNavigate("https://example.com/")).toBe(false);
    expect(mayFrameNavigate("qcc-mockup://m1/", "")).toBe(true);
    expect(isExternalUrl("https://example.com/")).toBe(true);
    expect(isExternalUrl("file:///etc/passwd")).toBe(false);
    expect(isExternalUrl("javascript:alert(1)")).toBe(false);
  });
});

describe("what a mockup's page may do", () => {
  it("runs its own scripts and loads nothing", () => {
    const directives = new Map(MOCKUP_CSP.split("; ").map((each) => [each.split(" ")[0], each.slice(each.indexOf(" ") + 1)]));
    expect(directives.get("default-src")).toBe("'none'");
    expect(directives.get("script-src")).toBe("'unsafe-inline'");
    expect(directives.get("sandbox")).toBe("allow-scripts");
    for (const [name, value] of directives) {
      if (name === "frame-ancestors") continue;
      expect(value).not.toMatch(/https?:|wss?:|\*|'self'|blob:|allow-same-origin/);
    }
  });

  it("goes nowhere, not even to a plugin's page", () => {
    const from = "qcc-mockup://m1/";
    for (const url of ["https://example.com/?data", "qcc-app://app/index.html", "qcc-plugin://echo/index.html", "mailto:a@b.c"]) {
      expect(mayFrameNavigate(url, from)).toBe(false);
    }
  });

  it("is in a session without a network, but for the dev server", () => {
    expect(noNetwork()).toEqual({ mode: "fixed_servers", proxyRules: "127.0.0.1:0", proxyBypassRules: "<-loopback>" });
    expect(noNetwork("http://localhost:1420/").proxyBypassRules).toBe("<-loopback>;localhost:1420");
  });
});

describe("what a page of the in-app browser may do", () => {
  it("gives every project a session of its own and knows its own sessions", () => {
    const [one, other] = [browserPartition("prj_1"), browserPartition("folder:/home/me/My Work")];
    // The users' sign-ins are there already.
    expect(one).toBe("persist:qcc-browser-prj_1");
    expect(other).toBe("persist:qcc-browser-x-3cdb34e031563c9ec571536ea91c975c");
    expect(other).not.toBe(browserPartition("folder:/home/me/my work"));
    for (const partition of [one, other]) expect(isBrowserPartition(partition)).toBe(true);
    for (const partition of ["", "persist:other", "qcc-browser-prj_1", "persist:qcc-browser-", "persist:qcc-browser-../x", undefined]) {
      expect(isBrowserPartition(partition)).toBe(false);
    }
  });

  it("goes only to web pages", () => {
    for (const url of ["http://localhost:5173/", "https://example.com/a?b", "about:blank"]) {
      expect(isPageUrl(url)).toBe(true);
      expect(mayGuestNavigate(url, true)).toBe(true);
    }
    const others = ["qcc-app://app/index.html", "qcc-plugin://echo/index.html", "file:///etc/passwd", "data:text/html,x", "javascript:1", "chrome://gpu", "about:srcdoc", "http://", ""];
    for (const url of others) expect(mayGuestNavigate(url, true)).toBe(false);
  });

  it("lets a page fill its own frames but not with the app's or the machine's files", () => {
    for (const url of ["about:srcdoc", "blob:http://localhost/1", "data:text/html,x"]) expect(mayGuestNavigate(url, false)).toBe(true);
    for (const url of ["qcc-app://app/index.html", "qcc-plugin://echo/", "file:///etc/passwd"]) {
      expect(mayGuestNavigate(url, false)).toBe(false);
    }
  });

  it("refuses every permission but writing text to the clipboard", () => {
    expect(mayGuestUse("clipboard-sanitized-write")).toBe(true);
    for (const permission of ["media", "geolocation", "notifications", "clipboard-read", "openExternal", "fileSystem", "hid", "unknown"]) {
      expect(mayGuestUse(permission)).toBe(false);
    }
  });

  it("drops what the element asked for", () => {
    const preferences = {
      preload: "/tmp/evil.js",
      nodeIntegration: true,
      contextIsolation: false,
      sandbox: false,
      webSecurity: false,
      webviewTag: true,
      additionalArguments: ["--x"],
      session: {} as never,
      partition: "persist:other",
    };
    lockGuestPreferences(preferences, "persist:qcc-browser-a");
    expect(preferences).toMatchObject({
      partition: "persist:qcc-browser-a",
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      webSecurity: true,
      webviewTag: false,
    });
    for (const key of ["preload", "additionalArguments", "session"]) expect(preferences).not.toHaveProperty(key);
  });
});
