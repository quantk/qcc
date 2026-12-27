// In a terminal nearly every key is the program's: Ctrl+W, Ctrl+K and Escape too. The window keeps
// those a terminal has no code for, and one to leave it by.

import { matchesShortcut, ui, windowShortcuts } from "../../ui/registry";

/** To the terminal and back to the message box. */
export const TERMINAL_KEY = "Ctrl+`";
/** Ctrl+Shift+` as it is typed. */
export const NEW_KEY = "Ctrl+Shift+~";
export const COPY_KEY = "Ctrl+Shift+C";
export const PASTE_KEY = "Ctrl+Shift+V";
export const FIND_KEY = "Ctrl+Shift+F";

const WINDOW_KEYS = [TERMINAL_KEY, "Ctrl+Plus", "Ctrl+Minus", "Ctrl+,"];

const staysWindows = (shortcut: string) => WINDOW_KEYS.includes(shortcut) || shortcut.includes("Shift+");

export function isWindowKey(event: KeyboardEvent): boolean {
  // Cmd, which no terminal sends.
  if (event.metaKey) return true;
  return windowShortcuts(ui.getSnapshot()).some((shortcut) => staysWindows(shortcut) && matchesShortcut(event, shortcut));
}
