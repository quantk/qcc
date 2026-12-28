// The desktop shell: a window for the frontend in ../src and a thin proxy between it and qccd.
// It passes JSON through and never interprets what the daemon knows about threads.

import {
  app,
  BrowserWindow,
  dialog,
  ipcMain,
  Menu,
  Notification,
  protocol,
  session,
  systemPreferences,
  type IpcMainInvokeEvent,
  type WebFrameMain,
} from "electron";
import { readFile, stat } from "node:fs/promises";
import { extname, isAbsolute, join } from "node:path";

import { Agents } from "./agent.cjs";
import type { Reply, WindowRequest } from "./bridge.cjs";
import { closedText, profileCommands } from "./browser.cjs";
import type { Request as BrowserRequest } from "./commands.cjs";
import { Daemon } from "./daemon.cjs";
import { detectEditor, openInEditor, openWithDefaultApp } from "./editor.cjs";
import { FileServers, type Listing } from "./fileServers.cjs";
import { browserCommands, Guests } from "./guests.cjs";
import { defaultSocket, launchDaemon, leaveLaunchersCgroup } from "./launch.cjs";
import { MediaFiles, type Part } from "./media.cjs";
import { applicationMenu, showTextMenu } from "./menu.cjs";
import { Permissions } from "./permissions.cjs";
import {
  APP_CSP,
  APP_SCHEME,
  APP_URL,
  BUNDLE_CSP,
  bundleFile,
  devCsp,
  isAppUrl,
  isExternalUrl,
  mayFrameNavigate,
  MEDIA_SCHEME,
  MOCKUP_CSP,
  MOCKUP_SCHEME,
  noNetwork,
  PLUGIN_SCHEME,
  WEBRTC_POLICY,
} from "./policy.cjs";
import { Profiles } from "./profiles.cjs";
import { latestRelease } from "./releases.cjs";
import { cookieJar } from "./shared.mjs";
import { tauriStorage } from "./tauriStorage.cjs";

/** The window's app id on Wayland and class on X11: `StartupWMClass` of the menu entries. */
const WINDOW_ID = "qcc-desktop";
/** Beside this file in the app `electron/build/stage.mjs` puts together. */
const BUNDLE = join(__dirname, "web");
const ICON = join(__dirname, "icon.png");
/** Vite's dev server, only for the unpackaged app of `./dev desktop`. */
const DEV_URL = app.isPackaged ? undefined : process.env.QCC_DEV_URL;
const RELOAD_EVERY_MS = 10_000;
const PREVIEW_LIMIT = 20 * 1024 * 1024;
const PREVIEWED = [".png", ".jpg", ".jpeg", ".gif", ".webp"];
const CONTENT_TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".wasm": "application/wasm",
  ".woff2": "font/woff2",
};

/** For what this process itself asks of the network: the window's session has none. */
const outside = () => session.fromPartition("qcc-outside");

let window: BrowserWindow | null = null;
let quitting = false;

function send(event: string, payload: unknown): void {
  if (window && !window.isDestroyed()) window.webContents.send(event, payload);
}

function showWindow(): void {
  if (!window) return openWindow();
  if (window.isMinimized()) window.restore();
  window.show();
  window.focus();
}

const daemon = new Daemon(defaultSocket(process.env), launchDaemon, {
  state: (state) => {
    if (state.status === "connected") {
      daemon.call("browser.host", {}).catch((error) => console.error("agents cannot use the browser:", error));
    } else {
      agents?.reset();
    }
    send("daemon-state", state);
  },
  notification: (notification) => {
    if (notification.method === "thread.updated") {
      const { thread } = notification.params as { thread: { id: string; archived?: boolean } };
      if (thread.archived) agents?.archived(thread.id);
    }
    if (!browserNotification(notification.method, notification.params)) send("daemon-notification", notification);
  },
});

/** The folders of threads as the in-app browser reaches them. */
const fileServers = new FileServers({
  folder: async (id) => {
    const { thread } = (await daemon.call("thread.get", { thread_id: id })) as { thread: { cwd: string; archived?: boolean } };
    if (thread.archived) throw "the thread is archived";
    return thread.cwd;
  },
  list: (id, path) => daemon.call("thread.list_dir", { thread_id: id, path, include_ignored: true }) as Promise<Listing>,
});

const media = new MediaFiles(
  (thread, path, offset, length) =>
    daemon.call("thread.read_file_range", { thread_id: thread, path, offset, length }) as Promise<Part>,
);

const guests = new Guests({
  send,
  headers: (url) => fileServers.headers(url),
  closed: ({ thread, page }, id, apart) => agents?.gone(thread, page, id, apart),
  adopt: (thread, contents) => askWindow({ ask: "adopt", thread, contents, own: false }),
});
/** Made once the profile's folder is known. */
let agents: Agents | null = null;

/** What the daemon asks of the browser is dealt with here; the window only draws it. */
function browserNotification(method: string, params: unknown): boolean {
  if (method === "browser.request") agents?.request(params as BrowserRequest);
  else if (method === "browser.cancelled") agents?.cancelled((params as { request: number }).request);
  else if (method === "browser.done") agents?.done((params as { thread_id: string }).thread_id);
  else return false;
  return true;
}

const WINDOW_ANSWER_MS = 8000;
const asked = new Map<number, { done: (value: unknown) => void; fail: (error: string) => void }>();
let lastAsked = 0;

function askWindow(request: WindowRequest): Promise<unknown> {
  if (!window || window.isDestroyed()) return Promise.reject("the qcc window is closed. Ask the user to open it");
  if (request.ask === "wake" || request.ask === "sleep") guests.keepDrawing(request, request.ask === "wake");
  const id = ++lastAsked;
  return new Promise((done, fail) => {
    const late = setTimeout(() => {
      asked.delete(id);
      fail("the qcc window does not answer");
    }, WINDOW_ANSWER_MS);
    const settle = <T,>(by: (value: T) => void) => (value: T) => {
      clearTimeout(late);
      asked.delete(id);
      by(value);
    };
    asked.set(id, { done: settle(done), fail: settle(fail) });
    send("browser-ask", { id, request });
  });
}

/** Of a removed profile: Electron keeps a partition in a folder of its name. */
function folderOf(partition: string): string | null {
  const [, name] = /^persist:(qcc-browser-x-[0-9a-f]{32})$/.exec(partition) ?? [];
  return name ? join(app.getPath("userData"), "Partitions", name) : null;
}

function makeAgents(): Agents {
  const permissions = new Permissions(join(app.getPath("userData"), "browser-permissions.json"));
  const profiles: Profiles = new Profiles(join(app.getPath("userData"), "browser-profiles.json"), () => {
    // The agents first: none may go on with cookies the user has just taken away.
    made.profilesChanged();
    send("browser-profiles", profiles.all);
  });
  profiles.sweep(folderOf);
  const made: Agents = new Agents({
    profileOf: (thread, project) => profiles.of(thread, project),
    closed: (profile) => closedText(profiles, profile),
    page: ({ thread, project, profile }, page) => guests.at({ thread, page }, cookieJar(profile, project)),
    permissions,
    hasCookies: ({ project, profile }, site) => guests.hasCookies(cookieJar(profile, project), site),
    ask: askWindow,
    tell: (agent) => send("browser-agent", agent),
    send: (thread, text) => daemon.call("thread.send", { thread_id: thread, text, delivery: "steer" }),
    answer: (request, outcome) => {
      // Refused when the daemon has given up on it meanwhile.
      daemon.call("browser.answer", { request, outcome }).catch(() => {});
    },
  });
  const computer = { platform: process.platform, env: process.env };
  Object.assign(commands, browserCommands(guests, made, () => window?.webContents), profileCommands(profiles, permissions, guests, computer), {
    browser_answered: (args: Args) => {
      const waiting = typeof args.id === "number" ? asked.get(args.id) : undefined;
      if (typeof args.error === "string") waiting?.fail(args.error);
      else waiting?.done(args.value);
    },
  });
  return made;
}

/** Kept until they go away, or their clicks are lost with them. */
const notifications = new Set<Notification>();
const MAX_NOTIFICATIONS = 16;

/** The body is markup to most Linux servers: what the agent wrote must stay text. */
function escapeMarkup(text: string): string {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

function showNotification(title: string, body: string, thread: string | null): void {
  if (!Notification.isSupported()) throw "this system shows no notifications";
  const text = process.platform === "linux" ? escapeMarkup(body) : body;
  const notification = new Notification({ title, body: text });
  notifications.add(notification);
  if (notifications.size > MAX_NOTIFICATIONS) notifications.delete(notifications.values().next().value!);
  notification.on("click", () => {
    showWindow();
    if (thread) send("notification-clicked", thread);
  });
  notification.on("close", () => notifications.delete(notification));
  notification.show();
}

/** The page cannot read files, so the composer's thumbnails of what the user picked come from here. */
async function attachmentPreview(path: string): Promise<string | null> {
  if (!PREVIEWED.includes(extname(path).toLowerCase())) return null;
  try {
    const file = await stat(path);
    if (!file.isFile() || file.size > PREVIEW_LIMIT) return null;
    return (await readFile(path)).toString("base64");
  } catch {
    return null;
  }
}

type Args = Record<string, unknown>;

function text(args: Args, key: string): string {
  const value = args[key];
  if (typeof value !== "string") throw `${key} is not a string`;
  return value;
}

/** Everything the page may ask of this process. */
const commands: Record<string, (args: Args) => unknown> = {
  rpc: async (args) => {
    const method = text(args, "method");
    const result = await daemon.call(method, args.params);
    // Only the window's own messages are known to be the user's: agents send theirs to the daemon.
    if (method === "thread.send") agents?.userWrote((args.params as { thread_id: string }).thread_id);
    return result;
  },
  daemon_state: () => daemon.state,
  files_serve: (args) =>
    fileServers.serve(text(args, "thread"), text(args, "path"), typeof args.port === "number" ? args.port : undefined),
  media_link: (args) => media.link(text(args, "thread"), text(args, "path")),
  files_keep: (args) => fileServers.keep(strings(args, "origins"), strings(args, "seen")),
  attachment_preview: (args) => attachmentPreview(text(args, "path")),
  show_notification: (args) =>
    showNotification(text(args, "title"), text(args, "body"), typeof args.thread === "string" ? args.thread : null),
  open_in_editor: (args) =>
    openInEditor(text(args, "path"), typeof args.command === "string" ? args.command : null),
  detect_editor: () => detectEditor(),
  directory_exists: (args) =>
    stat(text(args, "path")).then(
      (found) => found.isDirectory(),
      () => false,
    ),
  open_with_default_app: async (args) => {
    const path = text(args, "path");
    if (!isAbsolute(path)) throw `${path} is not an absolute path`;
    await openWithDefaultApp(path);
  },
  open_url: async (args) => {
    const url = text(args, "url");
    if (!isExternalUrl(url)) throw `not an address to open: ${url}`;
    await openWithDefaultApp(url);
  },
  open_dialog: async (args) => {
    const options = (args.options ?? {}) as Args;
    const properties: ("openDirectory" | "openFile" | "multiSelections")[] = [
      options.directory ? "openDirectory" : "openFile",
    ];
    if (options.multiple) properties.push("multiSelections");
    const picked = await dialog.showOpenDialog(window!, {
      title: typeof options.title === "string" ? options.title : undefined,
      defaultPath: typeof options.defaultPath === "string" ? options.defaultPath : undefined,
      properties,
    });
    if (picked.canceled) return null;
    return options.multiple ? picked.filePaths : (picked.filePaths[0] ?? null);
  },
  version: () => app.getVersion(),
  latest_release: () => latestRelease(app.getVersion(), (url, options) => outside().fetch(String(url), options)),
  // For a menu of the page's own: the page itself may not read the clipboard.
  paste: () => window?.webContents.paste(),
  set_zoom: (args) => {
    const factor = args.factor;
    if (typeof factor !== "number" || !(factor >= 0.25 && factor <= 5)) throw "no such zoom";
    window?.webContents.setZoomFactor(factor);
  },
};

function strings(args: Args, key: string): string[] {
  const value = args[key];
  if (!Array.isArray(value) || !value.every((each) => typeof each === "string")) throw `${key} is not a list of strings`;
  return value;
}

function fromAppPage(frame: WebFrameMain | null): boolean {
  return frame !== null && frame === window?.webContents.mainFrame && isAppUrl(frame.url);
}

async function invoke(event: IpcMainInvokeEvent, command: unknown, args: unknown): Promise<Reply> {
  if (!fromAppPage(event.senderFrame)) {
    return { ok: false, error: "only the app's page may ask" };
  }
  if (typeof command !== "string" || !Object.hasOwn(commands, command)) {
    return { ok: false, error: `this window cannot do ${String(command)}` };
  }
  try {
    return { ok: true, value: await commands[command]!((args ?? {}) as Args) };
  } catch (error) {
    if (typeof error === "string") return { ok: false, error };
    const { code, message, data } = error as { code?: number; message?: string; data?: unknown };
    return { ok: false, error: { code: typeof code === "number" ? code : 0, message: String(message), data } };
  }
}

async function serveBundle(request: Request): Promise<Response> {
  if (DEV_URL) return serveDev(request, DEV_URL);
  const file = bundleFile(BUNDLE, request.url);
  if (!file) return new Response("not found", { status: 404 });
  try {
    return new Response(new Uint8Array(await readFile(file)), {
      headers: {
        "content-type": CONTENT_TYPES[extname(file)] ?? "application/octet-stream",
        "content-security-policy": APP_CSP,
      },
    });
  } catch {
    return new Response("not found", { status: 404 });
  }
}

/** Through the app's own scheme, so that the page has the same origin and storage as a built one. */
async function serveDev(request: Request, devUrl: string): Promise<Response> {
  const { pathname, search } = new URL(request.url);
  try {
    // Vite answers by this header; Chromium refuses others the page sends, such as its referrer.
    const accept = request.headers.get("accept") ?? "*/*";
    const served = await outside().fetch(new URL(pathname + search, devUrl).href, { headers: { accept } });
    const headers = new Headers(served.headers);
    headers.set("content-security-policy", devCsp(devUrl));
    return new Response(served.body, { status: served.status, headers });
  } catch (error) {
    return new Response(`Vite does not answer at ${devUrl}: ${String(error)}`, { status: 502 });
  }
}

/** `qcc-plugin://<plugin>/<path>`: every plugin is an origin of its own. */
async function servePlugin(request: Request): Promise<Response> {
  const { host, pathname } = new URL(request.url);
  const plain = (status: number, message: string) =>
    new Response(message, { status, headers: { "content-type": "text/plain; charset=utf-8" } });
  try {
    const asset = (await daemon.call("ui.asset", { plugin: host, path: pathname.replace(/^\/+/, "") })) as {
      data: string;
      content_type: string;
    };
    return new Response(new Uint8Array(Buffer.from(asset.data, "base64")), {
      headers: {
        "content-type": asset.content_type,
        "content-security-policy": BUNDLE_CSP,
        "cache-control": "no-store",
      },
    });
  } catch (error) {
    return plain(404, (error as { message?: string }).message ?? String(error));
  }
}

/** `qcc-mockup://<frame>/`: a host for each frame, so that each has a process of its own. */
async function serveMockup(): Promise<Response> {
  const headers = {
    "content-type": CONTENT_TYPES[".html"]!,
    "content-security-policy": MOCKUP_CSP,
    "cache-control": "no-store",
  };
  try {
    const shell = DEV_URL
      ? await (await outside().fetch(new URL("/mockup.html", DEV_URL).href)).text()
      : await readFile(join(BUNDLE, "mockup.html"), "utf8");
    return new Response(shell, { headers });
  } catch {
    return new Response("not found", { status: 404 });
  }
}

/** The microphone for voice input, writing to the clipboard and a video's full screen, for the app's own page only. */
function restrictPermissions(): void {
  const allowed = (permission: string, url: string, mainFrame: boolean, media: readonly string[]) => {
    if (!mainFrame || !isAppUrl(url)) return false;
    if (permission === "clipboard-sanitized-write" || permission === "fullscreen") return true;
    return permission === "media" && media.every((type) => type === "audio");
  };
  session.defaultSession.setPermissionRequestHandler((_, permission, grant, details) => {
    const media = "mediaTypes" in details ? (details.mediaTypes ?? []) : [];
    if (!allowed(permission, details.requestingUrl, details.isMainFrame, media)) return grant(false);
    // macOS asks the user once, on behalf of the app; elsewhere the microphone is just there.
    if (permission !== "media" || process.platform !== "darwin") return grant(true);
    void systemPreferences.askForMediaAccess("microphone").then(grant, () => grant(false));
  });
  session.defaultSession.setPermissionCheckHandler((_, permission, origin, details) => {
    const media = details.mediaType ? [details.mediaType] : [];
    return allowed(permission, `${origin.replace(/\/$/, "")}/`, details.isMainFrame, media);
  });
}

function openWindow(): void {
  window = new BrowserWindow({
    title: "qcc",
    width: 1280,
    height: 820,
    minWidth: 760,
    minHeight: 480,
    show: false,
    icon: ICON,
    webPreferences: {
      preload: join(__dirname, "preload.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      // Chromium's checker downloads its dictionaries from the network.
      spellcheck: false,
      devTools: !app.isPackaged,
      // The pages of the in-app browser; `guests` decides which may come in.
      webviewTag: true,
    },
  });
  const contents = window.webContents;
  contents.setWebRTCIPHandlingPolicy(WEBRTC_POLICY);
  contents.setWindowOpenHandler(() => ({ action: "deny" }));
  contents.on("will-navigate", (event) => event.preventDefault());
  contents.on("will-redirect", (event) => event.preventDefault());
  guests.watch(contents);
  contents.on("will-frame-navigate", (event) => {
    if (!event.isMainFrame && !mayFrameNavigate(event.url, event.frame?.url)) event.preventDefault();
  });
  // Chromium remembers a zoom by origin; the app only sets one that differs from 100%.
  contents.on("did-navigate", () => contents.setZoomFactor(1));
  contents.on("context-menu", (_, clicked) => window && showTextMenu(window, clicked));
  let reloadedAt = -Infinity;
  contents.on("render-process-gone", (_, { reason }) => {
    console.error(`the page's process is gone: ${reason}`);
    if (reason === "clean-exit" || performance.now() - reloadedAt < RELOAD_EVERY_MS) return;
    reloadedAt = performance.now();
    contents.reload();
  });
  if (!app.isPackaged) {
    contents.on("before-input-event", (event, input) => {
      if (input.type !== "keyDown" || input.key !== "F12" || !input.control) return;
      event.preventDefault();
      contents.toggleDevTools();
    });
  }
  window.once("ready-to-show", () => window?.show());
  window.on("close", (event) => {
    // On macOS an app stays when its window is closed; it goes on notifying, and the Dock's
    // icon brings the window back.
    if (process.platform !== "darwin" || quitting || !window) return;
    event.preventDefault();
    hideWindow(window);
  });
  window.on("closed", () => {
    window = null;
  });
  void window.loadURL(APP_URL);
}

function hideWindow(shown: BrowserWindow): void {
  if (!shown.isFullScreen()) return shown.hide();
  // Hidden in full screen, it would leave a black screen behind.
  shown.once("leave-full-screen", () => shown.hide());
  shown.setFullScreen(false);
}

protocol.registerSchemesAsPrivileged([
  { scheme: APP_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, codeCache: true } },
  { scheme: PLUGIN_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true } },
  { scheme: MOCKUP_SCHEME, privileges: { standard: true, secure: true } },
  { scheme: MEDIA_SCHEME, privileges: { standard: true, secure: true, stream: true } },
]);
// `<link rel="dns-prefetch">` asks for any name past every policy and proxy.
app.commandLine.appendSwitch("blink-settings", "dnsPrefetchingEnabled=false");

// The profile, which is also what a second start is recognized by. The development app has one
// of its own, so that it opens beside the installed one.
app.setPath("userData", process.env.QCC_PROFILE_DIR || join(app.getPath("appData"), "dev.qcc.desktop"));
app.setDesktopName(`${WINDOW_ID}.desktop`);

if (!app.requestSingleInstanceLock()) {
  app.quit();
} else {
  leaveLaunchersCgroup(WINDOW_ID);
  app.on("second-instance", showWindow);
  app.on("activate", showWindow);
  app.on("before-quit", () => {
    quitting = true;
  });
  app.on("window-all-closed", () => app.quit());
  app.on("will-quit", () => {
    fileServers.close();
    daemon.stop();
  });
  void app.whenReady().then(async () => {
    protocol.handle(APP_SCHEME, serveBundle);
    protocol.handle(PLUGIN_SCHEME, servePlugin);
    protocol.handle(MOCKUP_SCHEME, serveMockup);
    await session.defaultSession.setProxy(noNetwork(DEV_URL));
    protocol.handle(MEDIA_SCHEME, (request) => media.serve(request));
    restrictPermissions();
    ipcMain.handle("qcc:invoke", invoke);
    ipcMain.on("qcc:tauri-storage", (event) => {
      event.returnValue = app.isPackaged && fromAppPage(event.senderFrame) ? tauriStorage() : {};
    });
    Menu.setApplicationMenu(applicationMenu(process.platform));
    agents = makeAgents();
    daemon.start();
    openWindow();
  });
}
