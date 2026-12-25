import { contextBridge, ipcRenderer, webUtils } from "electron";

import type { ElectronBridge, EventName, Reply } from "./bridge.cjs";

const EVENTS: readonly EventName[] = ["daemon-state", "daemon-notification", "notification-clicked"];

const bridge: ElectronBridge = {
  invoke: (command, args) => ipcRenderer.invoke("qcc:invoke", command, args) as Promise<Reply>,
  on(event, handler) {
    if (!EVENTS.includes(event)) throw new Error(`no such event: ${event}`);
    const listener = (_: unknown, payload: unknown) => handler(payload);
    ipcRenderer.on(event, listener);
    return () => void ipcRenderer.removeListener(event, listener);
  },
  pathForFile: (file) => webUtils.getPathForFile(file),
};

contextBridge.exposeInMainWorld("qccElectron", bridge);
