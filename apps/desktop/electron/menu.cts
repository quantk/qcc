// The menus the system expects of an app: the bar of macOS, without which copying, pasting
// and quitting have no keys there, and the menu of a right click on text.

import { Menu, type BrowserWindow, type ContextMenuParams, type MenuItemConstructorOptions } from "electron";

/** Elsewhere there is no bar: Chromium knows the keys of editing by itself. */
export function applicationMenu(platform: NodeJS.Platform): Menu | null {
  if (platform !== "darwin") return null;
  return Menu.buildFromTemplate([
    { role: "appMenu" },
    // Cmd+W closes a tab, which the page does.
    { label: "File", submenu: [{ role: "close", accelerator: "Shift+Cmd+W" }] },
    { role: "editMenu" },
    // No zoom here: the app has its own, which it remembers.
    { label: "View", submenu: [{ role: "togglefullscreen" }] },
    { role: "windowMenu" },
  ]);
}

type Clicked = Pick<ContextMenuParams, "isEditable" | "selectionText" | "editFlags" | "mediaType">;

/** Empty where there is nothing to offer. Pages that draw a menu of their own never ask. */
export function textMenu({ isEditable, selectionText, editFlags, mediaType }: Clicked): MenuItemConstructorOptions[] {
  if (isEditable) {
    return [
      { role: "undo", enabled: editFlags.canUndo },
      { role: "redo", enabled: editFlags.canRedo },
      { type: "separator" },
      { role: "cut", enabled: editFlags.canCut },
      { role: "copy", enabled: editFlags.canCopy },
      { role: "paste", enabled: editFlags.canPaste },
      { type: "separator" },
      { role: "selectAll", enabled: editFlags.canSelectAll },
    ];
  }
  if (selectionText.trim()) return [{ role: "copy", enabled: editFlags.canCopy }];
  if (mediaType === "image") return [{ id: "copy-image", label: "Copy Image" }];
  return [];
}

export function showTextMenu(window: BrowserWindow, clicked: ContextMenuParams): void {
  const items = textMenu(clicked).map((item) =>
    item.id === "copy-image" ? { ...item, click: () => window.webContents.copyImageAt(clicked.x, clicked.y) } : item,
  );
  if (items.length > 0) Menu.buildFromTemplate(items).popup({ window });
}
