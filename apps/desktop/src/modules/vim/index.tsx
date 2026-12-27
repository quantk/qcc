// A Vim mode for the whole window, off until chosen in the settings. Any module adds keys to it
// with `ui.modeKey`; this one listens, shows the mode and has the keys that are nobody else's.

import { KeyboardIcon } from "lucide-react";

import { keyMode } from "../../state/keyMode";
import { NARROW } from "../../state/layout";
import { store } from "../../state/store";
import type { UiModule } from "../../ui/registry";
import { overlayOpen, toNormal } from "./dom";
import { registerKeys } from "./keys";
import { KeyboardSettings } from "./KeyboardSettings";
import { showKeys } from "./KeyList";
import { listenToKeys } from "./listener";
import { ModeChip } from "./ModeChip";

export const vimModule: UiModule = {
  id: "core.vim",
  activate(ui) {
    registerKeys(ui);
    ui.command({
      id: "vim.toggle",
      title: "Turn the Vim mode on or off",
      run: () => store().setDesktop({ vim_mode: store().getState().desktop.vim_mode ? null : true }),
    });

    const turnOn = (): (() => void) => {
      keyMode.turn(true);
      const undo = [
        listenToKeys(ui),
        keyMode.subscribe(showZone),
        ui.block({
          id: "key-mode",
          title: "Keyboard mode",
          scope: "thread",
          // First, as a chip that does not fit is not drawn.
          placement: { slot: "thread.composer", order: -100 },
          icon: KeyboardIcon,
          chip: ModeChip,
          render: ModeChip,
        }),
        // Escape does not leave a page of the browser, which has it for itself; this does.
        ui.command({ id: "vim.normal", title: "Go to NORMAL from anywhere", shortcut: "Ctrl+[", run: () => !overlayOpen() && toNormal() }),
        ui.command({ id: "vim.keys", title: "Show the keys of the Vim mode", run: () => showKeys(ui) }),
      ];
      return () => {
        undo.forEach((stop) => stop());
        keyMode.turn(false);
        showZone();
      };
    };

    let stop: (() => void) | null = null;
    // A phone has no keys to press; its list, thread and panel are screens of their own.
    const narrow = globalThis.matchMedia?.(NARROW);
    let removeSettings: (() => void) | null = null;
    const sync = () => {
      const fits = !(narrow?.matches ?? false);
      if (fits && !removeSettings) {
        removeSettings = ui.settingsSection({ id: "keyboard", order: 5, title: "Keyboard", hint: "Working the window without the mouse.", render: KeyboardSettings });
      } else if (!fits && removeSettings) {
        removeSettings();
        removeSettings = null;
      }
      const wanted = fits && store().getState().desktop.vim_mode === true;
      if (wanted === (stop !== null)) return;
      if (stop) {
        stop();
        stop = null;
      } else stop = turnOn();
    };
    sync();
    const unsubscribe = store().subscribe(sync);
    narrow?.addEventListener("change", sync);
    return () => {
      unsubscribe();
      narrow?.removeEventListener("change", sync);
      stop?.();
      removeSettings?.();
    };
  },
};

function showZone(): void {
  const { on, mode, zone } = keyMode.get();
  const root = document.documentElement;
  if (on && mode === "normal") root.dataset.keyZone = zone;
  else delete root.dataset.keyZone;
}
