// The one door to the app's own process (`electron/main.cts`), over the bridge its preload
// script puts on `window`. Null in a browser, which has only the daemon's API.

import type { DesktopBridge, EventName } from "../../electron/bridge.cjs";

export type DialogOptions = {
  title?: string;
  directory?: boolean;
  multiple?: boolean;
  defaultPath?: string;
};

/** Files dragged over the window from outside the app; `paths` is filled on `drop`. */
export type FileDrop = { type: "enter" | "over" | "leave" | "drop"; paths: string[] };

export interface Backend {
  /** Rejects with what the command failed with: a string, or a `{code, message}`. */
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
  /** After the returned stop function is called, nothing reaches the handler. */
  listen<T>(event: string, handler: (payload: T) => void): () => void;
  openUrl(url: string): Promise<void>;
  openDialog(options: DialogOptions): Promise<string | string[] | null>;
  setZoom(factor: number): Promise<void>;
  onFileDrop(handler: (drop: FileDrop) => void): () => void;
  version(): Promise<string>;
}

declare global {
  interface Window {
    qccDesktop?: DesktopBridge;
  }
}

export function backendOver(bridge = globalThis.window?.qccDesktop): Backend | null {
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
    version() {
      return this.invoke("version");
    },
  };
}

export const backend: Backend | null = backendOver();
