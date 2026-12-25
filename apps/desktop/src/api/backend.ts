// The one door to the app's backend: whichever shell the window runs in, the rest of the
// app asks it through this. Null in a browser, which has only the daemon's API.

import { electronBackend } from "./backend.electron";
import { tauriBackend } from "./backend.tauri";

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
  /** What not every shell has; the modules leave out what is missing. */
  features: { updates: boolean; qrCodes: boolean };
}

export const backend: Backend | null = tauriBackend() ?? electronBackend();
