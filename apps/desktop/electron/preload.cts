import { contextBridge, ipcRenderer, webUtils } from "electron";

import type { DesktopBridge, EventName, Reply } from "./bridge.cjs";

const EVENTS: readonly EventName[] = ["daemon-state", "daemon-notification", "notification-clicked"];

const bridge: DesktopBridge = {
  invoke: (command, args) => ipcRenderer.invoke("qcc:invoke", command, args) as Promise<Reply>,
  on(event, handler) {
    if (!EVENTS.includes(event)) throw new Error(`no such event: ${event}`);
    const listener = (_: unknown, payload: unknown) => handler(payload);
    ipcRenderer.on(event, listener);
    return () => void ipcRenderer.removeListener(event, listener);
  },
  pathForFile: (file) => webUtils.getPathForFile(file),
};

contextBridge.exposeInMainWorld("qccDesktop", bridge);

// The app's page reads its storage as it loads, so this is done before it, and waited for.
if (location.protocol === "qcc-app:" && localStorage.length === 0) {
  const kept = ipcRenderer.sendSync("qcc:tauri-storage") as Record<string, string>;
  for (const [key, value] of Object.entries(kept)) localStorage.setItem(key, value);
}
