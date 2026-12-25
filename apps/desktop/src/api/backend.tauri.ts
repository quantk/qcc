import { getVersion } from "@tauri-apps/api/app";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";

import type { Backend } from "./backend";

export function tauriBackend(): Backend | null {
  if (!isTauri()) return null;
  return {
    invoke: (command, args) => invoke(command, args),
    listen<T>(event: string, handler: (payload: T) => void) {
      let stopped = false;
      // An event already on its way when the listening stops must not arrive either.
      const unlisten = listen<T>(event, ({ payload }) => {
        if (!stopped) handler(payload);
      });
      return () => {
        stopped = true;
        void unlisten.then((stop) => stop());
      };
    },
    openUrl: (url) => openUrl(url),
    openDialog: (options) => open(options),
    setZoom: (factor) => getCurrentWebview().setZoom(factor),
    onFileDrop(handler) {
      let stop: (() => void) | undefined;
      let live = true;
      try {
        void getCurrentWebview()
          .onDragDropEvent(({ payload }) => {
            handler({ type: payload.type, paths: payload.type === "drop" ? payload.paths : [] });
          })
          .then((unlisten) => {
            if (live) stop = unlisten;
            else unlisten();
          })
          .catch(() => {});
      } catch {
        // Outside the app's window there is nothing to drop on.
      }
      return () => {
        live = false;
        stop?.();
      };
    },
    version: () => getVersion(),
    features: { updates: true, qrCodes: true },
  };
}
