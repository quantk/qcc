// The Vim mode's way into a terminal: one gone to by `L` or `gt` leaves the keys to NORMAL, or going
// through the tabs would end in it.

import type { UiRegistry } from "../../ui/registry";
import { TERMINAL_KEY } from "./keys";
import { focusTyping, typing } from "./live";

export function registerTerminalKeys(ui: UiRegistry): void {
  ui.modeKey({
    id: "terminal.type",
    keys: ["i", "a", "<Enter>"],
    title: `Type in the terminal that is open; ${TERMINAL_KEY} leaves it`,
    hint: "type in the terminal",
    context: "panel",
    order: -1,
    when: typing,
    run: focusTyping,
  });
}
