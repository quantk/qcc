// @vitest-environment jsdom
import { describe, expect, it } from "vitest";

import { PREVIEW_SANDBOX, htmlBlockOpensAsPreview, isHtmlBlock, isInteractiveBlock, leftOutOfPreview, previewScale, throttleWait } from "./htmlPreview";

describe("PREVIEW_SANDBOX", () => {
  it("never lets the page run scripts, submit forms, open windows or navigate the app", () => {
    const tokens = PREVIEW_SANDBOX.split(/\s+/);
    for (const forbidden of ["allow-scripts", "allow-forms", "allow-popups", "allow-top-navigation", "allow-modals"]) {
      expect(tokens).not.toContain(forbidden);
    }
  });
});

describe("throttleWait", () => {
  it("shows the first text at once and the rest at most once an interval", () => {
    expect(throttleWait(null, 1000, 100)).toBe(0);
    expect(throttleWait(1000, 1030, 100)).toBe(70);
    expect(throttleWait(1000, 1100, 100)).toBe(0);
    expect(throttleWait(1000, 1500, 100)).toBe(0);
  });
});

describe("html blocks", () => {
  it("knows an html block by its language", () => {
    expect(isHtmlBlock(["language-html"])).toBe(true);
    expect(isHtmlBlock("language-html")).toBe(true);
    expect(isHtmlBlock(["language-xml"])).toBe(false);
    expect(isHtmlBlock(undefined)).toBe(false);
  });

  it("opens a whole page or a marked block drawn and a snippet as code", () => {
    expect(htmlBlockOpensAsPreview("<!doctype html>\n<html></html>", undefined)).toBe(true);
    expect(htmlBlockOpensAsPreview("<!-- mockup -->\n<html lang=en>", undefined)).toBe(true);
    expect(htmlBlockOpensAsPreview('<div class="card">x</div>', "preview")).toBe(true);
    expect(htmlBlockOpensAsPreview('<div class="card">x</div>', undefined)).toBe(false);
    expect(htmlBlockOpensAsPreview("<header>x</header>", undefined)).toBe(false);
  });

  it("runs scripts only of a block marked so", () => {
    expect(isInteractiveBlock("interactive")).toBe(true);
    expect(htmlBlockOpensAsPreview("<p>x</p>", "interactive")).toBe(true);
    for (const meta of [undefined, null, "", "preview", "noninteractive", "title=interactive"]) expect(isInteractiveBlock(meta)).toBe(false);
  });
});

describe("previewScale", () => {
  it("shrinks only a page wider than the column", () => {
    expect(previewScale(null, 500)).toBe(1);
    expect(previewScale(375, 500)).toBe(1);
    expect(previewScale(1000, 500)).toBe(0.5);
  });
});

describe("leftOutOfPreview", () => {
  it("tells of scripts and of the stylesheets that stand beside the page", () => {
    expect(leftOutOfPreview('<link rel="stylesheet" href="style.css"><script src="app.js"></script>')).toEqual({ scripts: true, styles: true });
    expect(leftOutOfPreview('<script type="module">go()</script>')).toEqual({ scripts: true, styles: false });
    expect(leftOutOfPreview('<link rel="preload stylesheet" href="/css/a.css">')).toEqual({ scripts: false, styles: true });
  });

  it("says nothing of a page that shows whole", () => {
    const whole = [
      "<style>p { color: red }</style><p onclick='x()'>hi</p>",
      '<script type="application/ld+json">{}</script>',
      '<link rel="stylesheet" href="https://example.com/a.css"><link rel="stylesheet" href="//example.com/b.css">',
      '<link rel="stylesheet" href="data:text/css,p{}"><link rel="icon" href="icon.png"><a href="style.css">css</a>',
      "<!-- <script></script> -->",
    ];
    for (const page of whole) expect(leftOutOfPreview(page)).toEqual({ scripts: false, styles: false });
  });
});
