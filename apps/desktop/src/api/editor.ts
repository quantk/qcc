// Done by the backend: the webview cannot start programs.

import { invoke } from "./invoke";

/** An empty `command` uses a found editor. Resolves to what opened it. */
export function openInEditor(path: string, command: string): Promise<string> {
  return invoke("open_in_editor", { path, command: command.trim() || null });
}

/** Full path. */
export function detectEditor(): Promise<string | null> {
  return invoke("detect_editor");
}

/** `path` is absolute; a folder opens in the file manager. */
export function openWithDefaultApp(path: string): Promise<void> {
  return invoke("open_with_default_app", { path });
}

export function directoryExists(path: string): Promise<boolean> {
  return invoke("directory_exists", { path });
}
