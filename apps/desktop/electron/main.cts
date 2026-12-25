// The prototype Electron shell of the desktop app: the same frontend as the Tauri window,
// in Chromium. What it does is what src-tauri/src/main.rs does.

import {
  app,
  BrowserWindow,
  dialog,
  ipcMain,
  Menu,
  Notification,
  protocol,
  session,
  shell,
  type IpcMainInvokeEvent,
} from "electron";
import { readFileSync } from "node:fs";
import { readFile, stat } from "node:fs/promises";
import { extname, isAbsolute, join } from "node:path";

import type { Reply } from "./bridge.cjs";
import { Daemon, defaultSocket } from "./daemon.cjs";
import { detectEditor, openInEditor } from "./editor.cjs";
import {
  APP_SCHEME,
  APP_URL,
  appCsp,
  BUNDLE_CSP,
  bundleFile,
  isAppUrl,
  isExternalUrl,
  mayFrameNavigate,
  PLUGIN_SCHEME,
} from "./policy.cjs";

const DESKTOP = join(__dirname, "../..");
const BUNDLE = join(DESKTOP, "dist");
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

let window: BrowserWindow | null = null;

function send(event: string, payload: unknown): void {
  if (window && !window.isDestroyed()) window.webContents.send(event, payload);
}

const daemon = new Daemon(defaultSocket(process.env), {
  state: (state) => send("daemon-state", state),
  notification: (notification) => send("daemon-notification", notification),
});

/** Kept until they go away, or their clicks are lost with them. */
const notifications = new Set<Notification>();

function showNotification(title: string, body: string, thread: string | null): void {
  if (!Notification.isSupported()) throw "this system shows no notifications";
  // The body is markup to most Linux servers: what the agent wrote must stay text.
  const text = body.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
  const notification = new Notification({ title, body: text });
  notifications.add(notification);
  if (notifications.size > 16) notifications.delete(notifications.values().next().value!);
  notification.on("click", () => {
    window?.restore();
    window?.show();
    window?.focus();
    if (thread) send("notification-clicked", thread);
  });
  notification.on("close", () => notifications.delete(notification));
  notification.show();
}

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

/** Everything the page may ask of this process. The names are those of the Tauri commands. */
const commands: Record<string, (args: Args) => unknown> = {
  rpc: (args) => daemon.call(text(args, "method"), args.params),
  daemon_state: () => daemon.state,
  attachment_preview: (args) => attachmentPreview(text(args, "path")),
  show_notification: (args) =>
    showNotification(text(args, "title"), text(args, "body"), typeof args.thread === "string" ? args.thread : null),
  open_in_editor: (args) =>
    openInEditor(text(args, "path"), typeof args.command === "string" ? args.command : null, (path) =>
      shell.openPath(path),
    ),
  detect_editor: () => detectEditor(),
  directory_exists: (args) =>
    stat(text(args, "path")).then(
      (found) => found.isDirectory(),
      () => false,
    ),
  open_with_default_app: async (args) => {
    const path = text(args, "path");
    if (!isAbsolute(path)) throw `${path} is not an absolute path`;
    const error = await shell.openPath(path);
    if (error) throw error;
  },
  open_url: async (args) => {
    const url = text(args, "url");
    if (!isExternalUrl(url)) throw `not an address to open: ${url}`;
    await shell.openExternal(url);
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
  set_zoom: (args) => {
    const factor = args.factor;
    if (typeof factor !== "number" || !(factor >= 0.25 && factor <= 5)) throw "no such zoom";
    window?.webContents.setZoomFactor(factor);
  },
};

async function invoke(event: IpcMainInvokeEvent, command: unknown, args: unknown): Promise<Reply> {
  const frame = event.senderFrame;
  if (!window || frame !== window.webContents.mainFrame || !isAppUrl(frame.url)) {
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

async function serveBundle(request: Request, csp: string): Promise<Response> {
  const file = bundleFile(BUNDLE, request.url);
  if (!file) return new Response("not found", { status: 404 });
  try {
    return new Response(new Uint8Array(await readFile(file)), {
      headers: {
        "content-type": CONTENT_TYPES[extname(file)] ?? "application/octet-stream",
        "content-security-policy": csp,
      },
    });
  } catch {
    return new Response("not found", { status: 404 });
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

/** The microphone for voice input and writing to the clipboard, for the app's own page only. */
function restrictPermissions(): void {
  const allowed = (permission: string, url: string, mainFrame: boolean, media: readonly string[]) => {
    if (!mainFrame || !isAppUrl(url)) return false;
    if (permission === "clipboard-sanitized-write") return true;
    return permission === "media" && media.every((type) => type === "audio");
  };
  session.defaultSession.setPermissionRequestHandler((_, permission, grant, details) => {
    const media = "mediaTypes" in details ? (details.mediaTypes ?? []) : [];
    grant(allowed(permission, details.requestingUrl, details.isMainFrame, media));
  });
  session.defaultSession.setPermissionCheckHandler((_, permission, origin, details) => {
    const media = details.mediaType ? [details.mediaType] : [];
    return allowed(permission, `${origin.replace(/\/$/, "")}/`, details.isMainFrame, media);
  });
}

/** Chromium's own HUD, through the devtools protocol, so that it can be turned on while running. */
async function showFps(show: boolean): Promise<void> {
  const tools = window?.webContents.debugger;
  if (!tools) return;
  if (!tools.isAttached()) tools.attach("1.3");
  await tools.sendCommand("DOM.enable");
  await tools.sendCommand("Overlay.enable");
  await tools.sendCommand("Overlay.setShowFPSCounter", { show });
}

/** Hidden until Alt is pressed; its shortcuts work either way. */
function menu(fps: boolean): Menu {
  return Menu.buildFromTemplate([
    {
      label: "View",
      submenu: [
        {
          label: "FPS counter",
          type: "checkbox",
          checked: fps,
          accelerator: "Ctrl+Alt+F",
          click: (item) => void showFps(item.checked).catch((error) => console.error("no FPS counter:", error)),
        },
        { label: "Developer tools", accelerator: "F12", click: () => window?.webContents.toggleDevTools() },
        { type: "separator" },
        { role: "quit" },
      ],
    },
  ]);
}

function openWindow(): void {
  window = new BrowserWindow({
    title: "qcc",
    width: 1280,
    height: 820,
    minWidth: 760,
    minHeight: 480,
    show: false,
    autoHideMenuBar: true,
    icon: join(DESKTOP, "src-tauri/icons/128x128.png"),
    webPreferences: {
      preload: join(__dirname, "preload.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      // Chromium's checker downloads its dictionaries from the network.
      spellcheck: false,
    },
  });
  const contents = window.webContents;
  contents.setWindowOpenHandler(() => ({ action: "deny" }));
  contents.on("will-navigate", (event) => event.preventDefault());
  contents.on("will-redirect", (event) => event.preventDefault());
  contents.on("will-attach-webview", (event) => event.preventDefault());
  contents.on("will-frame-navigate", (event) => {
    if (!event.isMainFrame && !mayFrameNavigate(event.url)) event.preventDefault();
  });
  // Chromium remembers a zoom by origin; the app only sets one that differs from 100%.
  contents.on("did-navigate", () => contents.setZoomFactor(1));
  window.once("ready-to-show", () => {
    window?.show();
    if (process.env.QCC_ELECTRON_FPS === "1") void showFps(true).catch((error) => console.error("no FPS counter:", error));
  });
  window.on("closed", () => {
    window = null;
  });
  void window.loadURL(APP_URL);
}

protocol.registerSchemesAsPrivileged([
  { scheme: APP_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, codeCache: true } },
  { scheme: PLUGIN_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true } },
]);

if (!app.requestSingleInstanceLock()) {
  app.quit();
} else {
  app.on("second-instance", () => {
    window?.restore();
    window?.focus();
  });
  app.on("window-all-closed", () => app.quit());
  app.on("will-quit", () => daemon.stop());
  void app.whenReady().then(() => {
    const tauri = JSON.parse(readFileSync(join(DESKTOP, "src-tauri/tauri.conf.json"), "utf8")) as {
      app: { security: { csp: string } };
    };
    const csp = appCsp(tauri.app.security.csp);
    protocol.handle(APP_SCHEME, (request) => serveBundle(request, csp));
    protocol.handle(PLUGIN_SCHEME, servePlugin);
    restrictPermissions();
    ipcMain.handle("qcc:invoke", invoke);
    Menu.setApplicationMenu(menu(process.env.QCC_ELECTRON_FPS === "1"));
    daemon.start();
    openWindow();
    // So that a report of how it runs can say what drew it.
    app.once("gpu-info-update", () => {
      const { gpu_compositing, rasterization } = app.getGPUFeatureStatus();
      console.log(`electron ${process.versions.electron}: gpu_compositing=${gpu_compositing} rasterization=${rasterization}`);
    });
  });
}
