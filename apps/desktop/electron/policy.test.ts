import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { appCsp, bundleFile, isAppUrl, isExternalUrl, mayFrameNavigate } from "./policy.cjs";

describe("what the window may do", () => {
  it("keeps the Tauri window's policy, without Tauri's IPC", () => {
    const tauri = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8")) as {
      app: { security: { csp: string } };
    };
    const csp = appCsp(tauri.app.security.csp);
    expect(csp).not.toContain("ipc");
    expect(csp).toContain("default-src 'self'; script-src 'self' 'wasm-unsafe-eval';");
    expect(csp).toContain("connect-src 'self'; frame-src qcc-plugin:; object-src 'none'; base-uri 'none'");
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
    expect(isExternalUrl("https://example.com/")).toBe(true);
    expect(isExternalUrl("file:///etc/passwd")).toBe(false);
    expect(isExternalUrl("javascript:alert(1)")).toBe(false);
  });
});
