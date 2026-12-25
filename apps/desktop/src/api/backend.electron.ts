// The Electron shell's side of the backend, over the bridge its preload script puts on
// `window`; see `electron/preload.cts`.

import type { ElectronBridge, EventName } from "../../electron/bridge.cjs";
import type { Backend } from "./backend";

declare global {
  interface Window {
    qccElectron?: ElectronBridge;
  }
}

export function electronBackend(bridge = globalThis.window?.qccElectron): Backend | null {
  if (!bridge) return null;
  return {
    async invoke<T>(command: string, args?: Record<string, unknown>) {
      const reply = await bridge.invoke(command, args ?? {});
      if (!reply.ok) throw reply.error;
      return reply.value as T;
    },
    listen: <T>(event: string, handler: (payload: T) => void) => bridge.on(event as EventName, (payload) => handler(payload as T)),
    async openUrl(url) {
      await this.invoke("open_url", { url });
    },
    openDialog(options) {
      return this.invoke("open_dialog", { options });
    },
    async setZoom(factor) {
      await this.invoke("set_zoom", { factor });
    },
    onFileDrop(handler) {
      // Chromium opens a dropped file in place of the page unless both are cancelled.
      const over = (event: DragEvent) => {
        if (!event.dataTransfer?.types.includes("Files")) return;
        event.preventDefault();
        handler({ type: "over", paths: [] });
      };
      const leave = (event: DragEvent) => {
        if (event.relatedTarget === null) handler({ type: "leave", paths: [] });
      };
      const drop = (event: DragEvent) => {
        if (!event.dataTransfer?.types.includes("Files")) return;
        event.preventDefault();
        const paths = Array.from(event.dataTransfer.files, (file) => bridge.pathForFile(file)).filter(Boolean);
        handler({ type: "drop", paths });
      };
      window.addEventListener("dragover", over);
      window.addEventListener("dragleave", leave);
      window.addEventListener("drop", drop);
      return () => {
        window.removeEventListener("dragover", over);
        window.removeEventListener("dragleave", leave);
        window.removeEventListener("drop", drop);
      };
    },
    // Only the update check asks, which this shell does not have.
    version: () => Promise.reject(new Error("this window has no version of its own")),
    features: { updates: false, qrCodes: false },
  };
}
