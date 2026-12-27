// Listens to the window's keys while the mode is on. It is the last to hear Escape and leaves
// alone whatever is typed, a dialog's keys and a key somebody has taken.

import { type Zone, keyMode } from "../../state/keyMode";
import { type KeyContext, NOTHING_PENDING, type Pending, bindingsIn, pendingText, press, pressedToken } from "../../state/modeKeys";
import { timelineControls } from "../../state/timelineCursor";
import type { UiRegistry } from "../../ui/registry";
import { currentZone, inOverlay, isControl, isTyping, overlayOpen, toNormal, zoneOf } from "./dom";

const contextOf = (zone: Zone): KeyContext => (zone !== "main" ? zone : timelineControls() ? "timeline" : "screen");

export function listenToKeys(ui: UiRegistry): () => void {
  let pending: Pending = NOTHING_PENDING;
  let overlaid = false;
  let beforeOverlay: EventTarget | null = null;
  const wait = (next: Pending) => {
    pending = next;
    keyMode.pending(pendingText(next));
  };

  /** Whether the key was the mode's. */
  const take = (event: KeyboardEvent): boolean => {
    const token = pressedToken(event);
    if (token === null) return false;
    // A change of mode or zone forgets it.
    if (keyMode.get().pending === "") pending = NOTHING_PENDING;
    const bindings = bindingsIn(ui.getSnapshot().modeKeys, contextOf(currentZone()));
    const native = (token === "<Enter>" || token === "<Space>") && isControl(event.target);
    const result = press(pending, token, native ? bindings.filter((binding) => binding.onControls) : bindings);
    wait(result.type === "pending" ? result.pending : NOTHING_PENDING);
    if (result.type === "none") return false;
    return result.type !== "run" || result.binding.run(result.count) !== false;
  };

  const onCapture = (event: KeyboardEvent) => {
    keyMode.keyPressed();
    overlaid = overlayOpen();
    if (!overlaid) beforeOverlay = null;
    // A closed select would choose by the letter before the window hears it, be it a command or not.
    const select = event.target instanceof Element && event.target.closest("button[role=combobox]");
    if (!select || overlaid || [...(pressedToken(event) ?? "")].length !== 1) return;
    take(event);
    event.preventDefault();
    event.stopPropagation();
  };

  const onKey = (event: KeyboardEvent) => {
    if (event.defaultPrevented || overlaid || event.isComposing) return;
    const typing = isTyping(event.target);
    if (event.key === "Escape") {
      if (pending !== NOTHING_PENDING && !typing) {
        wait(NOTHING_PENDING);
        event.preventDefault();
        return;
      }
      // Others on the window (a panel over the thread) hear it after this listener and go first.
      setTimeout(() => {
        if (event.defaultPrevented) return;
        if (typing || currentZone() !== "main" || !timelineControls()?.leaveSentence()) toNormal();
      });
      return;
    }
    if (typing) return;
    keyMode.follow("normal");
    keyMode.keyPressed();
    // What the agent asks to be allowed is confirmed by one press of Enter on a button, by nothing else.
    const approval = event.target instanceof Element && event.target.closest("[data-approval] button");
    if ((approval && (event.key === " " || (event.key === "Enter" && event.repeat))) || take(event)) event.preventDefault();
  };

  const onFocus = (event: FocusEvent) => {
    if (!(event.target instanceof Element)) return;
    if (inOverlay(event.target)) {
      if (!inOverlay(event.relatedTarget)) beforeOverlay = event.relatedTarget;
      // Written in the timeline, though in a popover over it.
      if (event.target.closest("[data-note-editor]")) keyMode.follow("insert");
      return;
    }
    const before = beforeOverlay;
    // What closes gives the focus to the first button inside of what had it, when that is not to be
    // reached by Tab: on a card that waits, Enter would then give a permission nobody chose.
    if (before instanceof HTMLElement && before !== event.target && before.contains(event.target) && !isTyping(event.target)) {
      before.focus({ preventScroll: true });
      return;
    }
    keyMode.follow(isTyping(event.target) ? "insert" : "normal");
    const zone = zoneOf(event.target);
    if (zone) keyMode.zone(zone);
  };
  const onBlur = (event: FocusEvent) => {
    if (event.relatedTarget !== null) return;
    setTimeout(() => {
      if (document.activeElement !== document.body || !document.hasFocus() || overlayOpen()) return;
      keyMode.follow("normal");
      // The field is gone; the arrows and Page Down are to scroll again.
      if (currentZone() === "main") timelineControls()?.focus();
    });
  };
  const onPointer = (event: PointerEvent) => {
    if (!overlayOpen()) beforeOverlay = null;
    keyMode.mousePressed();
    const zone = inOverlay(event.target) ? null : zoneOf(event.target);
    if (zone) keyMode.zone(zone);
  };

  window.addEventListener("keydown", onCapture, true);
  window.addEventListener("keydown", onKey);
  // Not `focusin`: a page of the browser announces only the event that does not bubble.
  window.addEventListener("focus", onFocus, true);
  window.addEventListener("focusout", onBlur);
  window.addEventListener("pointerdown", onPointer, true);
  return () => {
    window.removeEventListener("keydown", onCapture, true);
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("focus", onFocus, true);
    window.removeEventListener("focusout", onBlur);
    window.removeEventListener("pointerdown", onPointer, true);
  };
}
