import type { RefObject } from "react";

/** How Base UI says a popup was opened; `""` when it cannot tell (opened from code). */
export type OpenType = "mouse" | "touch" | "pen" | "keyboard" | "";

/** What a dialog may be asked to focus first, as Base UI's `initialFocus` takes it. */
export type InitialFocus =
  | boolean
  | RefObject<HTMLElement | null>
  | ((openType: OpenType) => boolean | HTMLElement | null | void)
  | undefined;

/** A finger is the main pointer: a phone or a tablet, where a focused text field brings up the keyboard. */
export const TOUCH_SCREEN = "(pointer: coarse)";

export function onTouchScreen(): boolean {
  return globalThis.matchMedia?.(TOUCH_SCREEN).matches ?? false;
}

/**
 * Picks what a dialog focuses when it opens. On a touch screen that is the dialog itself, never a
 * field: a focused field brings up the keyboard, which hides half of the dialog, and when a tap on
 * a select then closes it the page jumps under the finger while the select opens. Base UI does the
 * same for a dialog it saw opened by a tap, but our dialogs are mostly opened from code, and some
 * ask for a field explicitly; elsewhere the dialog's own choice stands.
 */
export function initialDialogFocus(
  requested: InitialFocus,
  popup: HTMLElement | null,
  openType: OpenType,
  touchScreen: boolean,
): boolean | HTMLElement | null | void {
  if (openType === "touch" || touchScreen) return popup;
  if (requested === undefined) return true;
  if (typeof requested === "function") return requested(openType);
  if (typeof requested === "boolean") return requested;
  return requested.current;
}
