import { EventEmitter } from "node:events";

import type { HandlerDetails, WebPreferences, WindowOpenHandlerResponse } from "electron";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Holder } from "./agent.cjs";
import { MAX_WINDOWS } from "./openings.cjs";

const made = vi.hoisted(() => ({ windows: [] as { options: Record<string, unknown>; shown: number; webContents: unknown }[], contents: new Map<number, unknown>() }));

vi.mock("electron", async () => {
  const { EventEmitter: Emitter } = await import("node:events");
  const sessions = new Map<string, object>();
  const session = {
    fromPartition: (partition: string) => {
      const known = sessions.get(partition);
      if (known) return known;
      const fresh = Object.assign(new Emitter(), {
        setPermissionRequestHandler: () => {}, setPermissionCheckHandler: () => {}, setDevicePermissionHandler: () => {},
        setDisplayMediaRequestHandler: () => {}, setUserAgent: () => {}, getUserAgent: () => "Chrome",
        webRequest: {
          onCompleted: () => {},
          onErrorOccurred: () => {},
          onBeforeSendHeaders(this: { adds?: unknown }, filter: { urls: string[] }, handler: unknown) {
            (fresh as { adds?: unknown }).adds = { filter, handler };
          },
        },
      });
      sessions.set(partition, fresh);
      return fresh;
    },
  };
  class BrowserWindow extends Emitter {
    static fromWebContents = () => null;
    shown = 0;
    webContents: unknown;
    constructor(readonly options: Record<string, unknown>) {
      super();
      this.webContents = options.webContents;
      made.windows.push(this as never);
    }
    getBounds(): object {
      return {};
    }
    setMenu(): void {}
    setTitle(): void {}
    show(): void {
      this.shown++;
    }
    destroy(): void {
      (this.webContents as EventEmitter).emit("destroyed");
    }
  }
  const display = () => ({ workAreaSize: { width: 1000, height: 800 } });
  const screen = { getPrimaryDisplay: display, getDisplayMatching: display };
  return { app: {}, session, screen, BrowserWindow, webContents: { fromId: (id: number) => made.contents.get(id) } };
});

const { Guests } = await import("./guests.cjs");
const { session } = await import("electron");

/** Of a page, as far as the rules go. */
class Contents extends EventEmitter {
  handler!: (asked: HandlerDetails) => WindowOpenHandlerResponse;
  debugger = Object.assign(new EventEmitter(), { isAttached: () => false, attach: () => {}, sendCommand: () => Promise.resolve({}) });
  navigationHistory = { canGoBack: () => false, canGoForward: () => false };
  hostWebContents: unknown = host;
  constructor(readonly id: number, readonly session: unknown) {
    super();
    made.contents.set(id, this);
  }
  setWindowOpenHandler = (handler: Contents["handler"]) => void (this.handler = handler);
  isDestroyed = () => false;
  getURL = () => "http://localhost:5173/";
  getTitle = () => "";
  isLoadingMainFrame = () => false;
  isDevToolsOpened = () => false;
  setBackgroundThrottling = () => {};
  press = () => this.emit("input-event", {}, { type: "mouseDown" });
  /** Whether a page or a redirect gets where it goes. */
  goes(url: string, event = "will-frame-navigate"): boolean {
    let stopped = false;
    this.emit(event, { url, isMainFrame: true, preventDefault: () => (stopped = true) });
    return !stopped;
  }
}

let host: never;
const send = vi.fn();
const adopt = vi.fn((_thread: string, _id: number) => Promise.resolve("2"));
/** As the app's file servers answer. */
const headers = (url: string): Record<string, string> => (url.startsWith("http://127.0.0.1:4000/") ? { "x-qcc-files-token": "secret" } : {});
const closed = vi.fn();
const throttle = vi.fn();
let guests: InstanceType<typeof Guests>;
let page: Contents;
let partition: string;

const asked = (url: string, more: Partial<HandlerDetails> = {}) => ({ url, frameName: "", features: "", disposition: "foreground-tab", ...more }) as HandlerDetails;
const LOGIN = asked("https://id.example/login", { frameName: "login", features: "width=420,height=500", disposition: "new-window" });
const opened = () => send.mock.calls.filter(([event]) => event === "browser-open").map(([, what]) => what);

/** The window Electron would make: its contents are there before anything is loaded into them. */
function openWindow(from: Contents, details = LOGIN): Contents | null {
  const answer = from.handler(details);
  if (answer.action !== "allow") return null;
  const contents = new Contents(100 + made.windows.length, from.session);
  contents.hostWebContents = null;
  answer.createWindow!({ width: 420, height: 500, frame: false, kiosk: true, webContents: contents, webPreferences: answer.overrideBrowserWindowOptions!.webPreferences } as never);
  return contents;
}

beforeEach(() => {
  vi.clearAllMocks();
  made.windows.length = 0;
  host = Object.assign(new EventEmitter(), { isDestroyed: () => false, setBackgroundThrottling: throttle }) as never;
  guests = new Guests({ send, adopt, closed, headers });
  partition = guests.prepare("prj_1");
  guests.watch(host);
  page = new Contents(1, session.fromPartition(partition));
  (host as EventEmitter).emit("did-attach-webview", {}, page);
  guests.bind(host, { thread: "t1", page: "1" }, 1);
});

describe("the app's file servers", () => {
  it("hear their token from the browser's sessions, and nobody else does", () => {
    const { adds } = session.fromPartition(partition) as unknown as {
      adds: { filter: { urls: string[] }; handler: (details: object, send: (answer: object) => void) => void };
    };
    expect(adds.filter.urls).toEqual(["http://127.0.0.1/*"]);
    const sent = (url: string) => {
      let answer: object = {};
      adds.handler({ url, requestHeaders: { Accept: "*/*" } }, (said) => (answer = said));
      return answer;
    };
    expect(sent("http://127.0.0.1:4000/a.js")).toEqual({ requestHeaders: { Accept: "*/*", "x-qcc-files-token": "secret" } });
    expect(sent("http://127.0.0.1:5173/a.js")).toEqual({ requestHeaders: { Accept: "*/*" } });
  });
});

describe("what a page of the user's opens", () => {
  it("is a tab, once for each press, and nothing without one", () => {
    expect(page.handler(asked("http://localhost/a"))).toEqual({ action: "deny" });
    expect(opened()).toEqual([]);
    page.press();
    page.handler(asked("https://example.com/a"));
    page.handler(asked("https://example.com/b", { disposition: "background-tab" }));
    page.press();
    page.handler(asked("https://example.com/c", { disposition: "background-tab" }));
    expect(opened()).toEqual([
      { thread: "t1", url: "https://example.com/a", background: false },
      { thread: "t1", url: "https://example.com/c", background: true },
    ]);
  });

  it("is only of the web", () => {
    for (const url of ["file:///etc/passwd", "qcc-app://app/index.html", "javascript:alert(1)", "data:text/html,x"]) {
      page.press();
      expect(page.handler(asked(url)), url).toEqual({ action: "deny" });
      page.press();
      expect(openWindow(page, { ...LOGIN, url }), url).toBeNull();
    }
    expect(opened()).toEqual([]);
  });

  it("is a window as shut in as the page, with nothing of what was asked but its size", () => {
    expect(openWindow(page)).toBeNull();
    page.press();
    const window = openWindow(page)!;
    const [{ options, shown }] = made.windows as [(typeof made.windows)[0]];
    expect(shown).toBe(1);
    expect(options).toMatchObject({ width: 420, height: 500 });
    for (const key of ["frame", "kiosk"]) expect(options).not.toHaveProperty(key);
    const preferences = options.webPreferences as WebPreferences;
    expect(preferences).toMatchObject({ partition, sandbox: true, contextIsolation: true, nodeIntegration: false, webSecurity: true, webviewTag: false });
    expect(preferences).not.toHaveProperty("preload");
    expect(adopt).toHaveBeenCalledWith("t1", window.id);
    // It goes only where any page may.
    expect(window.goes("https://id.example/next")).toBe(true);
    expect(window.goes("https://id.example/next", "will-redirect")).toBe(true);
    for (const url of ["file:///etc/passwd", "qcc-app://app/index.html"]) {
      expect(window.goes(url)).toBe(false);
      expect(window.goes(url, "will-redirect")).toBe(false);
    }
    const attach = { preventDefault: vi.fn() };
    window.emit("will-attach-webview", attach);
    expect(attach.preventDefault).toHaveBeenCalled();
  });

  it("is no more than a few windows, also from one another", () => {
    let from = page;
    for (let count = 0; count < MAX_WINDOWS; count++) {
      from.press();
      from = openWindow(from)!;
      expect(from).not.toBeNull();
    }
    from.press();
    expect(openWindow(from)).toBeNull();
    page.press();
    expect(openWindow(page)).toBeNull();
    (from as EventEmitter).emit("destroyed");
    page.press();
    expect(openWindow(page)).not.toBeNull();
  });
});

describe("a page the agent has", () => {
  const LOCAL = /^http:\/\/localhost/;
  const holder = (): Holder & { stopped: ReturnType<typeof vi.fn>; opens: ReturnType<typeof vi.fn> } => ({
    mayGo: (url) => LOCAL.test(url),
    stopped: vi.fn(),
    dialog: () => false,
    opens: vi.fn(),
  });

  it("goes nowhere it may not, whoever leads it there, and by a redirect neither", async () => {
    const by = holder();
    await guests.of({ thread: "t1", page: "1" }).hold(by);
    expect(page.goes("http://localhost:5174/")).toBe(true);
    expect(page.goes("https://id.example/")).toBe(false);
    expect(page.goes("https://id.example/", "will-redirect")).toBe(false);
    expect(by.stopped).toHaveBeenCalledTimes(2);
  });

  it("opens for the agent, out of the user's sight and watched from the first page on", async () => {
    const [by, watcher] = [holder(), holder()];
    by.opens.mockReturnValue(watcher);
    await guests.of({ thread: "t1", page: "1" }).hold(by);
    page.press();
    page.handler(asked("https://example.com/a"));
    expect(by.opens).toHaveBeenCalledWith("https://example.com/a", null);
    expect(opened()).toEqual([]);

    page.press();
    const window = openWindow(page)!;
    expect(made.windows[0]!.shown).toBe(0);
    expect(adopt).not.toHaveBeenCalled();
    expect(window.goes("https://id.example/login")).toBe(false);
    expect(watcher.stopped).toHaveBeenCalledWith("https://id.example/login");
    // What the user does there themselves is up to them.
    window.press();
    expect(window.goes("https://id.example/login")).toBe(true);
  });
});

it("says which page is gone, and gives no page to a tab of another thread", () => {
  page.press();
  const window = openWindow(page)!;
  expect(() => guests.bind(host, { thread: "t2", page: "1" }, window.id)).toThrow();
  guests.bind(host, { thread: "t1", page: "2" }, window.id);
  window.emit("destroyed");
  expect(closed).toHaveBeenCalledWith({ thread: "t1", page: "2" }, window.id, true);
  expect(send).toHaveBeenCalledWith("browser-gone", { thread: "t1", page: "2" });
  page.emit("destroyed");
  expect(closed).toHaveBeenLastCalledWith({ thread: "t1", page: "1" }, 1, false);
});

it("lets the window rest once the last page an agent had drawn is gone", () => {
  guests.keepDrawing({ thread: "t1", page: "1" }, true);
  expect(throttle).toHaveBeenLastCalledWith(false);
  page.emit("destroyed");
  expect(throttle).toHaveBeenLastCalledWith(true);
});
