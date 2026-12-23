// The backend starts the program; see `open_with_default_app` in src-tauri/src/main.rs.

import { AppWindowIcon } from "lucide-react";

import { native } from "../../api/platform";
import type { Thread } from "../../api/protocol.gen";
import { openWithDefaultApp } from "../../api/editor";
import { isOutsideThread } from "../../state/filePaths";
import { store } from "../../state/store";
import { errorMessage } from "../../util/format";
import { Button } from "@/components/ui/button";

/** Only the app's backend can start a program; in a browser the frontend offers nothing. */
export const canOpenWithApp: boolean = native;

/**
 * The absolute path of a file the viewer shows: `path` is relative to the thread's
 * directory, or absolute already; an empty one is the directory itself.
 */
export function threadFilePath(thread: Thread, path: string): string {
  if (isOutsideThread(path)) return path;
  const dir = thread.cwd.replace(/\/+$/, "");
  return path ? `${dir}/${path}` : dir;
}

/** Shows on screen why it did not open. */
export function openWithApp(thread: Thread, path: string): void {
  const file = threadFilePath(thread, path);
  openWithDefaultApp(file).catch((error: unknown) =>
    store().showError(`Cannot open ${file}: ${errorMessage(error)}`),
  );
}

export function OpenWithAppButton({ thread, path, disabled }: { thread: Thread; path: string; disabled?: boolean }) {
  if (!canOpenWithApp) return null;
  return (
    <Button
      variant="ghost"
      size="icon-xs"
      className="text-muted-foreground"
      disabled={disabled}
      title={disabled ? "The file is deleted" : "Open in the default app"}
      aria-label="Open in the default app"
      onClick={() => openWithApp(thread, path)}
    >
      <AppWindowIcon />
    </Button>
  );
}
