import { describe, expect, it } from "vitest";

import type { Thread } from "../api/protocol.gen";
import {
  NEW_PAGE,
  fitPage,
  isLoopback,
  opensBeside,
  projectKey,
  keptPages,
  loopbackAddresses,
  mentionedPages,
  servedOrigin,
  servedPages,
  pageId,
  pageNames,
  pageRef,
  pageTransform,
  parsePages,
  placeNote,
  shortAddress,
  sizeLabel,
  toAddress,
} from "./browser";
import type { Timeline } from "./timeline";

describe("toAddress", () => {
  it("adds the scheme: plain http only for this machine", () => {
    expect(toAddress(" localhost:5173/a?b=1#c ")).toBe("http://localhost:5173/a?b=1#c");
    expect(toAddress(":3000")).toBe("http://localhost:3000/");
    expect(toAddress("127.0.0.1:80")).toBe("http://127.0.0.1/");
    expect(toAddress("[::1]:8080")).toBe("http://[::1]:8080/");
    expect(toAddress("app.localhost:3000")).toBe("http://app.localhost:3000/");
    expect(toAddress("example.com/a")).toBe("https://example.com/a");
    expect(toAddress("192.168.1.2:8080")).toBe("https://192.168.1.2:8080/");
    expect(toAddress("http://example.com")).toBe("http://example.com/");
    expect(toAddress("about:blank")).toBe("about:blank");
  });

  it("takes nothing that is not a web page", () => {
    const wrong = ["", "  ", "two words", "word", "javascript:alert(1)", "file:///etc/passwd", "qcc-app://app/", "data:text/html,x", "http://", "mailto:a@b.c"];
    for (const typed of wrong) expect(toAddress(typed), typed).toBeNull();
  });
});

it("tells this machine's addresses", () => {
  expect(isLoopback("http://localhost:5173/")).toBe(true);
  expect(isLoopback("https://a.localhost/")).toBe(true);
  expect(isLoopback("http://localhost.example.com/")).toBe(false);
  expect(isLoopback("http://localhost@example.com/")).toBe(false);
  expect(isLoopback("file://localhost/etc")).toBe(false);
  expect(isLoopback("./readme.md")).toBe(false);
});

it("opens links beside the thread as the user has set it", () => {
  const links = ["http://localhost:5173/a", "https://example.com/", "mailto:a@b.c", "./readme.md"];
  const opened = (rule: "local" | "all" | "none") => links.filter((url) => opensBeside(url, rule));
  expect(opened("local")).toEqual(links.slice(0, 1));
  expect(opened("all")).toEqual(links.slice(0, 2));
  expect(opened("none")).toEqual([]);
});

it("shows an address without what goes without saying", () => {
  expect(shortAddress("http://localhost:5173/")).toBe("localhost:5173");
  expect(shortAddress("https://example.com/a/?q=http://b/")).toBe("example.com/a/?q=http://b/");
  expect(shortAddress("about:blank")).toBe("");
});

it("names tabs by the host, and by more where that is the same", () => {
  const names = (...pages: [url: string, title?: string][]) => [...pageNames(pages.map(([url, title = ""], index) => ({ page: String(index), url, title }))).values()];
  expect(names(["http://localhost:5173/a"], ["http://localhost:5174/a"], [""], ["about:blank"])).toEqual(["localhost:5173", "localhost:5174", "New page", "New page"]);
  expect(names(["http://localhost:5173/"], ["http://localhost:5173/invoices?q=1"], ["http://localhost:5173/#/login"])).toEqual([
    "localhost:5173/", "localhost:5173/invoices", "localhost:5173/#/login",
  ]);
  expect(names(["http://a.test/x?id=1", "One"], ["http://a.test/x?id=2", "Two"])).toEqual(["One", "Two"]);
  expect(names(["http://a.test/x?id=1", "Same"], ["http://a.test/x?id=2", "Same"])).toEqual(["a.test/x?id=1", "a.test/x?id=2"]);
  expect(names(["http://a.test/"], ["http://a.test/x", "Same"], ["http://a.test/x", "Same"])).toEqual(["a.test/", "a.test/x (1)", "a.test/x (2)"]);
  const [long] = names(["http://localhost:5173/projects/alpha/settings/members"], ["http://localhost:5173/"]);
  expect(long).toMatch(/^….*settings\/members$/);
});

it("tells a page from others and its thread from its id", () => {
  const ref = { thread: "thr_1", page: "12" };
  expect(pageRef(pageId(ref))).toEqual(ref);
});

describe("parsePages", () => {
  it("brings back what was saved", () => {
    const page = { url: "http://localhost:5173/", chosenSize: "phone", expandedSize: "desktop", scheme: "dark", own: true, apart: false, served: null };
    const saved = { t1: { pages: { "2": page, "5": NEW_PAGE }, next: 9, last: "5" } };
    expect(parsePages(saved)).toEqual(saved);
  });

  it("makes the one page a thread had its first tab, as it was", () => {
    const page = { url: "http://localhost:5173/a", chosenSize: "phone", expandedSize: "desktop", scheme: "dark" };
    expect(parsePages({ t1: page })).toEqual({ t1: { pages: { "1": { ...page, own: false, apart: false, served: null } }, next: 2, last: "1" } });
  });

  it("keeps which file a tab is served from, and nothing that names another kind of server", () => {
    const served = (value: unknown) => parsePages({ t: { pages: { "1": { served: value } } } }).t!.pages["1"]!.served;
    const kept = { file: "site/index.html", origin: "http://127.0.0.1:4000" };
    expect(served(kept)).toEqual(kept);
    for (const bad of [null, "x", { file: "", origin: kept.origin }, { file: "a", origin: "https://example.com" }, { file: "a", origin: `${kept.origin}/x` }]) {
      expect(served(bad)).toBeNull();
    }
    expect(servedOrigin("http://127.0.0.1:4000/a?b")).toBe("http://127.0.0.1:4000");
    expect(servedOrigin("http://127.0.0.1:4000.evil.example/")).toBeNull();
    expect(servedOrigin("http://localhost:4000/")).toBeNull();
  });

  it("gives no number twice, whatever is written there", () => {
    const next = (value: unknown) => parsePages({ t: { pages: { "3": {}, "7": {}, x: {}, "-1": {} }, next: value, last: "4" } }).t;
    expect(next(2)).toEqual({ pages: { "3": NEW_PAGE, "7": NEW_PAGE }, next: 8, last: "3" });
    expect(next("many")!.next).toBe(8);
  });

  it("reads what was kept before a size could be set for all", () => {
    const old = (size: string) => parsePages({ t: { url: "", size, expandedSize: "fit", scheme: "system" } }).t!.pages["1"]!.chosenSize;
    expect([old("phone"), old("desktop")]).toEqual(["phone", null]);
  });

  it("does not trust what it cannot read", () => {
    expect(parsePages(null)).toEqual({});
    expect(parsePages([1])).toEqual({});
    expect(parsePages({ a: 1, b: { url: "file:///etc/passwd", size: "huge", scheme: 3 } })).toEqual({ b: { pages: { "1": NEW_PAGE }, next: 2, last: "1" } });
  });
});

describe("fitPage", () => {
  it("draws a desktop scaled down to the panel, filling its height", () => {
    const fitted = fitPage("desktop", { width: 640, height: 500 });
    expect(fitted).toEqual({ width: 1280, height: 1000, scale: 0.5, left: 0, top: 0, framed: false });
    expect(sizeLabel("desktop", fitted.scale)).toBe("1280 · 50%");
  });

  it("never enlarges, and centres what is narrower", () => {
    expect(fitPage("phone", { width: 790, height: 624 })).toEqual({ width: 390, height: 600, scale: 1, left: 200, top: 12, framed: true });
    expect(fitPage("desktop", { width: 1480, height: 500 })).toMatchObject({ scale: 1, left: 100 });
  });

  it("is the room itself when fitted", () => {
    expect(fitPage("fit", { width: 321, height: 200 })).toEqual({ width: 321, height: 200, scale: 1, left: 0, top: 0, framed: false });
    expect(sizeLabel("fit", 1)).toBe("Fit · 100%");
  });

  it("has a size in no room at all", () => {
    for (const size of ["fit", "desktop", "phone"] as const) {
      const { width, height, scale } = fitPage(size, { width: 0, height: 0 });
      expect(Math.min(width, height)).toBeGreaterThan(0);
      expect(scale).toBeGreaterThan(0);
    }
  });
});

it("keeps the pages shown last, and those never shown go first", () => {
  expect(keptPages(["a", "b", "c", "d"], ["d", "a", "b"], new Set(), 2)).toEqual(new Set(["d", "a", "b"]));
  expect(keptPages(["a", "b"], [], new Set(), 4)).toEqual(new Set(["a", "b"]));
  // However many agents are at work, none loses its page.
  expect(keptPages(["a", "b", "c"], ["c"], new Set(["a", "b"]), 0)).toEqual(new Set(["a", "b", "c"]));
});

it("shares cookies inside a project only", () => {
  const thread = (id: string, patch: Partial<Thread>) => ({ id, parent: null, project: null, cwd: `/w/${id}`, environment: null, ...patch }) as Thread;
  const all = [thread("a", { project: "prj_1" }), thread("b", { project: "prj_1" }), thread("c", { project: "prj_2" }), thread("d", {}), thread("child", { parent: "a" })];
  const threads = Object.fromEntries(all.map((each) => [each.id, each]));
  const [a, b, c, d, child] = all.map((each) => projectKey(each, threads));
  expect(a).toBe(b);
  expect(child).toBe(a);
  expect(new Set([a, c, d]).size).toBe(3);
});

describe("the pages a thread mentioned", () => {
  it("finds this machine's addresses in prose and in a server's output", () => {
    expect(loopbackAddresses("Open http://localhost:5173/invoices. Also (http://127.0.0.1:8080), `localhost:3000`!")).toEqual([
      "http://localhost:5173/invoices",
      "http://127.0.0.1:8080/",
      "http://localhost:3000/",
    ]);
    expect(loopbackAddresses("  \u001b[32m➜\u001b[39m  Local:   \u001b[36mhttp://localhost:\u001b[1m5173\u001b[22m/\u001b[39m")).toEqual(["http://localhost:5173/"]);
    expect(loopbackAddresses("Listening on 0.0.0.0:8000")).toEqual(["http://localhost:8000/"]);
  });

  it("leaves other addresses and mere words alone", () => {
    expect(loopbackAddresses("runs on localhost, see https://example.com/localhost:80 and me@localhost:22")).toEqual([]);
  });

  it("lists each once, the latest first", () => {
    const user = (text: string) => ({ kind: "user", text });
    const entries = [user("http://localhost:1111/"), user("http://localhost:2222/ then http://localhost:3333/"), user("http://localhost:1111/")];
    expect(mentionedPages({ entries } as unknown as Timeline)).toEqual(["http://localhost:1111/", "http://localhost:3333/", "http://localhost:2222/"]);
    expect(mentionedPages(undefined)).toEqual([]);
  });
});

it("the pages that commands running now serve are of this machine", () => {
  const text = "  VITE v7 ready\n  Local: http://localhost:5173/\n  Network: http://192.168.1.2:5173/\n  docs https://vite.dev/";
  expect(servedPages({ c1: { text } } as unknown as Parameters<typeof servedPages>[0])).toEqual(["http://localhost:5173/"]);
  expect(servedPages(undefined)).toEqual([]);
});

describe("placeNote", () => {
  const note = { width: 200, height: 100 };
  const room = { width: 600, height: 400 };

  it("stands under the element, or over it near the bottom", () => {
    expect(placeNote({ left: 300, top: 50, width: 100, height: 20 }, note, room)).toEqual({ left: 200, top: 78 });
    expect(placeNote({ left: 300, top: 350, width: 100, height: 20 }, note, room)).toEqual({ left: 200, top: 242 });
  });

  it("stays in the room whatever the element", () => {
    expect(placeNote({ left: -50, top: -10, width: 5000, height: 5000 }, note, room)).toEqual({ left: 392, top: 292 });
    expect(placeNote({ left: 0, top: 0, width: 10, height: 10 }, note, { width: 210, height: 60 })).toEqual({ left: 8, top: 8 });
  });
});

describe("pageTransform", () => {
  it("shows a page drawn in full just as the scaled one", () => {
    expect(pageTransform(1, true)).toBeUndefined();
    expect(pageTransform(0.45, false)).toBe("scale(0.45)");
    const cells = /^matrix3d\((.*)\)$/.exec(pageTransform(0.45, true)!)![1]!.split(", ").map(Number);
    const [x, y] = [cells.slice(0, 4), cells.slice(4, 8)];
    expect([x[0], x[1], y[0], y[1]]).toEqual([0.45, 0, 0, 0.45]);
    // The lengths of the axes are what the page is drawn at.
    expect(Math.hypot(...x)).toBeCloseTo(1);
    expect(Math.hypot(...y)).toBeCloseTo(1);
  });
});
