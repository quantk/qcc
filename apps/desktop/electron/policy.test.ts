import { describe, expect, it } from "vitest";

import { APP_CSP, bundleFile, devCsp, isAppUrl, isExternalUrl, mayFrameNavigate } from "./policy.cjs";

describe("what the window may do", () => {
  it("lets the page load only its own files", () => {
    expect(APP_CSP).toContain("default-src 'self'; script-src 'self' 'wasm-unsafe-eval';");
    expect(APP_CSP).toContain("connect-src 'self'; frame-src qcc-plugin:; object-src 'none'; base-uri 'none'");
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
    expect(isExternalUrl("https://example.com/")).toBe(true);
    expect(isExternalUrl("file:///etc/passwd")).toBe(false);
    expect(isExternalUrl("javascript:alert(1)")).toBe(false);
  });
});
